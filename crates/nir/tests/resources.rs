//! Resource checks for NIR (ADR 0096 section 17, ADR 0109 RA8's start):
//! the runtime's counters against the C backend's, narrowed arrays, lent
//! registers and in-place field stores.

mod common;
use common::*;

/// ADR 0109 section 7 (proposed), resource parity: with the runtime's
/// counters, no program's NIR functions allocate more, allocate more
/// bytes, hold more at once, or retain or release more than the C
/// backend's. Output alone missed this: before `map` was sized to its
/// source, `[int]` locals stored narrowed and lambda loops read locals in
/// place, NIR allocated up to 4× the bytes.
#[test]
fn nir_uses_no_more_resources_than_the_c_backend() {
    const KEYS: [&str; 6] = ["allocations", "frees", "bytes_allocated", "peak_live_bytes", "retains", "releases"];
    let flags: &[&str] = &["-std=gnu11", "-ffp-contract=off", "-O1", "-w", "-DFC_RESOURCE_METRICS"];
    let rt = runtime_with(flags, "rt-metrics");
    // None for a program that ends in a panic, which reports nothing.
    let counters = |run: &Run| -> Option<Vec<u64>> {
        let line = run.stderr.lines().find_map(|l| l.strip_prefix("fastc_resources "))?.to_owned();
        Some(KEYS.iter().map(|k| {
            let at = line.find(&format!("\"{k}\":")).unwrap() + k.len() + 3;
            line[at..].split([',', '}']).next().unwrap().parse().unwrap()
        }).collect())
    };
    let (mut report, mut over) = (vec![], vec![]);
    for (name, source) in programs().into_iter().filter(|(n, _)| !n.starts_with("panic_")) {
        let file = format!("{name}.fc");
        let prog = front(&source, &file);
        let base = fastc_emit_c::emit(&prog, &file);
        let lowered = mixed(&prog, &base, &mut |_| {});
        let (c, n) = (build_and_run_with(&base, &format!("{name}-c-m"), flags, &rt), build_and_run_with(&lowered.c, &format!("{name}-nir-m"), flags, &rt));
        assert_eq!(n.stdout, c.stdout, "{name}");
        let (Some(c), Some(n)) = (counters(&c), counters(&n)) else {
            assert_eq!((c.code, n.code), (Some(101), Some(101)), "{name}: counters missing");
            continue;
        };
        for (k, (a, b)) in KEYS.iter().zip(c.iter().zip(&n)) {
            if b > a {
                over.push(format!("{name}: NIR's {k} is {b}, the C backend's {a}"));
            }
        }
        report.push(format!("{name}: C {c:?}, NIR {n:?}"));
    }
    eprintln!("{}\n({})", report.join("\n"), KEYS.join(", "));
    assert!(over.is_empty(), "{}", over.join("\n"));
}

/// The narrowing engages: every `[int]` local the C backend narrows in
/// `narrow.fc` is narrowed in NIR, and a push the verifier can't prove in
/// range is refused.
#[test]
fn narrowed_arrays_are_checked() {
    use fastc_nir::{NTy, Narrow};
    let (_, source) = programs().into_iter().find(|(n, _)| n == "narrow").unwrap();
    let prog = front(&source, "narrow.fc");
    let lowered = |name: &str| {
        let index = prog.fns.iter().position(|f| f.name == name).unwrap();
        let f = lower(&prog, index).unwrap();
        verify(&f, &prog).unwrap();
        f
    };
    for (name, want) in [("pairs", Narrow::U16), ("small", Narrow::I8), ("bytes", Narrow::U8), ("wide", Narrow::U32)] {
        let f = lowered(name);
        assert!(f.regs.contains(&NTy::ArrNarrow(want)), "{name}: no {want:?} array in\n{f}");
    }
    let refuse = |g: NFn, what: &str, says: &str| {
        let e = verify(&g, &prog).expect_err(what);
        assert!(e.0.contains(says), "{what}: {}", e.0);
    };
    let f = lowered("bytes");
    let (b, i) = find(&f, |op| matches!(op, Op::ArrPush(..)))[0];
    let Op::ArrPush(a, _) = f.blocks[b].insts[i].op else { unreachable!() };
    // A pushed value one past the range: `% 257` into bytes.
    let mut g = f.clone();
    let Op::ArrPush(_, v) = g.blocks[b].insts[i].op else { unreachable!() };
    let k = find(&g, |op| matches!(op, Op::Bin(BinOp::Mod, ..))).into_iter().find_map(|(bb, ii)| match g.blocks[bb].insts[ii] {
        fastc_nir::Inst { dst: Some(d), op: Op::Bin(_, _, k, _), .. } if d == v => Some(k),
        _ => None,
    }).unwrap();
    for inst in g.blocks.iter_mut().flat_map(|b| &mut b.insts) {
        if inst.dst == Some(k) {
            inst.op = Op::Const(257);
        }
    }
    refuse(g, "a remainder out of range", "isn't proven in its range");
    // A value that isn't a constant or a remainder: the loop counter.
    let mut g = f.clone();
    let counter = find(&g, |op| matches!(op, Op::Bin(BinOp::Mod, ..))).into_iter().find_map(|(bb, ii)| match g.blocks[bb].insts[ii].op {
        Op::Bin(_, x, _, _) => Some(x),
        _ => None,
    }).unwrap();
    g.blocks[b].insts[i].op = Op::ArrPush(a, counter);
    refuse(g, "an unproven value", "isn't proven in its range");
    // The narrowed array read as 64-bit, by `sum`.
    let mut g = f.clone();
    let r = fresh(&mut g, NTy::I64);
    g.blocks[b].insts.insert(i + 1, inst(r, Op::ArrSum(a)));
    refuse(g, "a narrowed array summed", "the narrowed array");
}

/// Lent registers and in-place field stores are re-proved: a register the
/// IR moves out can't be read in place, and a field store names a field
/// of the element type with a value of the field's type.
#[test]
fn the_verifier_refuses_lent_and_field_store_errors() {
    let (_, source) = programs().into_iter().find(|(n, _)| n == "records").unwrap();
    let prog = front(&source, "records.fc");
    let refuse = |g: NFn, what: &str, says: &str| {
        let e = verify(&g, &prog).expect_err(what);
        assert!(e.0.contains(says), "{what}: {}", e.0);
    };
    let fns: Vec<NFn> = (0..prog.fns.len()).filter_map(|i| lower(&prog, i).ok()).collect();
    for f in &fns {
        verify(f, &prog).unwrap();
    }
    // An element read whose value is moved out (stored or returned): not
    // lent, and naming it lent is refused.
    let (f, x) = fns.iter().find_map(|f| {
        let x = f.blocks.iter().flat_map(|b| &b.insts).find_map(|i| match (i.dst, &i.op) {
            (Some(d), Op::ArrGet(..) | Op::Field(..)) if f.ty(d).is_ref() && !f.lent.contains(&d) => Some(d),
            _ => None,
        })?;
        Some((f, x))
    }).expect("a read that isn't lent");
    let mut g = f.clone();
    g.lent.push(x);
    refuse(g, "a register named lent that isn't", "lent");
    // `items[0].qty = 10` stored in place: a field past the record's, and
    // a value of another type.
    let f = fns.iter().find(|f| !find(f, |op| matches!(op, Op::ArrSetField(..))).is_empty()).expect("an in-place field store");
    let (b, i) = find(f, |op| matches!(op, Op::ArrSetField(..)))[0];
    let Op::ArrSetField(a, x, k, v, from_end, c) = f.blocks[b].insts[i].op.clone() else { unreachable!() };
    let mut g = f.clone();
    g.blocks[b].insts[i].op = Op::ArrSetField(a, x, 99, v, from_end, c);
    refuse(g, "a field that isn't there", "no field");
    let mut g = f.clone();
    g.blocks[b].insts[i].op = Op::ArrSetField(a, x, k, a, from_end, c);
    refuse(g, "a value of the wrong type", "expected");
}

/// The maps slice's rules are re-proved: a key or value of the wrong
/// type, a map changed after its release, a map left unreleased, an
/// optional string and a map with float keys are each refused.
#[test]
fn the_verifier_refuses_map_errors() {
    use fastc_nir::{NTy, Scalar};
    let (_, source) = programs().into_iter().find(|(n, _)| n == "maps").unwrap();
    let prog = front(&source, "maps.fc");
    let index = prog.fns.iter().position(|f| f.name == "main").unwrap();
    let f = lower(&prog, index).unwrap();
    verify(&f, &prog).unwrap();
    let refuse = |g: NFn, what: &str, says: &str| {
        let e = verify(&g, &prog).expect_err(what);
        assert!(e.0.contains(says), "{what}: {}", e.0);
    };
    // `copy["pen"] = 1`: a str key and an int value, into a local.
    let (b, i) = find(&f, |op| matches!(op, Op::MapSet(..)))
        .into_iter()
        .rfind(|&(b, i)| matches!(f.blocks[b].insts[i].op, Op::MapSet(m, k, _) if f.ty(m) == NTy::Map(Scalar::Str, Scalar::I64) && f.ty(k) == NTy::Str))
        .expect("a store into a map local");
    let Op::MapSet(m, k, v) = f.blocks[b].insts[i].op.clone() else { unreachable!() };
    let mut g = f.clone();
    g.blocks[b].insts[i].op = Op::MapSet(m, k, k);
    refuse(g, "a value of the wrong type", "the map's values");
    let mut g = f.clone();
    g.blocks[b].insts[i].op = Op::MapSet(m, v, v);
    refuse(g, "a key of the wrong type", "the map's keys");
    let mut g = f.clone();
    g.blocks[b].insts.insert(i, fastc_nir::Inst { dst: None, op: Op::Release(m), line: 0 });
    refuse(g, "a map changed after its release", "changes");
    let mut g = f.clone();
    let releases = find(&g, |op| matches!(op, Op::Release(r) if *r == m));
    let (rb, ri) = *releases.last().expect("the map is released");
    g.blocks[rb].insts.remove(ri);
    assert!(verify(&g, &prog).is_err(), "a map never released");
    let mut g = f.clone();
    fresh(&mut g, NTy::Opt(Scalar::Str));
    refuse(g, "an optional string", "optional string");
    let mut g = f.clone();
    fresh(&mut g, NTy::Map(Scalar::F64, Scalar::I64));
    refuse(g, "a map with float keys", "F64 keys");
}

/// The tuples slice's rules are re-proved: a tuple built from values of
/// the wrong types, one taken apart only in part, a field taken twice, a
/// tuple used after it is taken apart and a tuple type naming a function
/// that returns none are each refused.
#[test]
fn the_verifier_refuses_tuple_errors() {
    use fastc_nir::NTy;
    let (_, source) = programs().into_iter().find(|(n, _)| n == "tuples").unwrap();
    let prog = front(&source, "tuples.fc");
    let lowered = |name: &str| {
        let index = prog.fns.iter().position(|f| f.name == name).unwrap();
        let f = lower(&prog, index).unwrap();
        verify(&f, &prog).unwrap();
        (index, f)
    };
    let refuse = |g: NFn, what: &str, says: &str| {
        let e = verify(&g, &prog).expect_err(what);
        assert!(e.0.contains(says), "{what}: {}", e.0);
    };
    // `split` returns `(s[..n // 2], s[n // 2..], n)`.
    let (_, f) = lowered("split");
    let (b, i) = find(&f, |op| matches!(op, Op::TupNew(_)))[0];
    let Op::TupNew(vals) = f.blocks[b].insts[i].op.clone() else { unreachable!() };
    let mut g = f.clone();
    g.blocks[b].insts[i].op = Op::TupNew(vec![vals[2], vals[1], vals[0]]);
    refuse(g, "fields of the wrong types", "the tuple's fields");
    // `(left, right, n) = split("abcdef")` in `main`: three takes in a row.
    let (_, f) = lowered("main");
    let (b, last) = find(&f, |op| matches!(op, Op::TupGet(_, 2)))[0];
    let i = last - 2;
    let Op::TupGet(t, 0) = f.blocks[b].insts[i].op else { unreachable!() };
    // The last field, `n`, an int, set some other way.
    let mut g = f.clone();
    g.blocks[b].insts[i + 2].op = Op::Const(0);
    refuse(g, "a tuple taken apart in part", "one run of every field");
    let mut g = f.clone();
    let mut again = g.blocks[b].insts[i + 1].clone();
    again.dst = Some(fresh(&mut g, NTy::Str));
    g.blocks[b].insts.insert(i + 2, again);
    refuse(g, "a field taken twice", "one run of every field");
    let mut g = f.clone();
    g.blocks[b].insts.insert(i + 3, fastc_nir::Inst { dst: None, op: Op::Release(t), line: 0 });
    refuse(g, "a tuple released after it is taken apart", "holds no array");
    let mut g = f.clone();
    fresh(&mut g, NTy::Tup(u32::MAX));
    refuse(g, "a tuple type never met", "isn't a tuple NIR has");
}

/// Arrays of tuples: `m.pairs()` gives pairs of the map's key and value
/// types, `sort_by` sorts an array by keys of a type the C backend
/// compares, and a tuple's field is one it has. A key array shorter than
/// what it sorts would have the runtime read past it: the C checks the
/// counts, so a lowering that pushed one key too few panics.
#[test]
fn the_verifier_refuses_pair_and_sort_errors() {
    use fastc_nir::NTy;
    let (_, source) = programs().into_iter().find(|(n, _)| n == "pairs").unwrap();
    let prog = front(&source, "pairs.fc");
    let lowered = |name: &str| {
        let index = prog.fns.iter().position(|f| f.name == name).unwrap();
        let f = lower(&prog, index).unwrap();
        verify(&f, &prog).unwrap();
        f
    };
    let refuse = |g: NFn, what: &str, says: &str| {
        let e = verify(&g, &prog).expect_err(what);
        assert!(e.0.contains(says), "{what}: {}", e.0);
    };
    // `m.pairs().sort_by(p => (-p.1, p.0))`.
    let f = lowered("ranked");
    let (b, i) = find(&f, |op| matches!(op, Op::MapPairs(_)))[0];
    let (sb, si) = find(&f, |op| matches!(op, Op::ArrSortBy(..)))[0];
    let Op::ArrSortBy(src, keys) = f.blocks[sb].insts[si].op else { unreachable!() };
    let mut g = f.clone();
    g.blocks[b].insts[i].dst = Some(keys);
    refuse(g, "pairs of other types", "pairs of");
    let mut g = f.clone();
    let m = fresh(&mut g, NTy::Map(fastc_nir::Scalar::Str, fastc_nir::Scalar::I64));
    g.blocks[sb].insts[si].op = Op::ArrSortBy(src, m);
    refuse(g, "keys that aren't an array", "sort_by keys");
    let mut g = f.clone();
    g.blocks[sb].insts[si].dst = Some(keys);
    refuse(g, "a sorted array of the keys' type", "expected");
    let (fb, fi) = find(&f, |op| matches!(op, Op::Field(..)))[0];
    let Op::Field(p, _) = f.blocks[fb].insts[fi].op else { unreachable!() };
    let mut g = f.clone();
    g.blocks[fb].insts[fi].op = Op::Field(p, 5);
    refuse(g, "a field past the tuple's", "no field 5");
    // `words.sort_by(w => w.count())` with the key push left out: the
    // verifier doesn't count keys, the C does.
    let index = prog.fns.iter().position(|f| f.name == "by_length").unwrap();
    let mut g = lowered("by_length");
    let (pb, pi) = find(&g, |op| matches!(op, Op::ArrPush(..)))[0];
    g.blocks[pb].insts.remove(pi);
    verify(&g, &prog).unwrap();
    let base = fastc_emit_c::emit(&prog, "pairs.fc");
    let c = splice(&base, &fastc_nir::lower::c_name(&prog.fns[index]), &to_c(&g, &prog)).unwrap();
    let run = build_and_run(&c, "pairs-short-keys");
    assert_eq!(run.code, Some(101), "{run:?}");
    assert!(run.stderr.contains("sort_by: 0 keys for 7 values"), "{}", run.stderr);
}

/// Loops over a string's pieces: a piece is read only on the true edge
/// of its `StrNext`, so never as none, and set by nothing but `StrNone`
/// and `StrNext`. A wrong position is safe: the C clamps the one the
/// runtime would read past the string with, so a lowering that started
/// the words far past the end gives no words, under the sanitizers too.
#[test]
fn the_verifier_refuses_piece_errors() {
    use fastc_nir::{NTy, Term};
    let (_, source) = programs().into_iter().find(|(n, _)| n == "pieces").unwrap();
    let prog = front(&source, "pieces.fc");
    let index = prog.fns.iter().position(|f| f.name == "longest").unwrap();
    let f = lower(&prog, index).unwrap();
    verify(&f, &prog).unwrap();
    let refuse = |g: NFn, what: &str, says: &str| {
        let e = verify(&g, &prog).expect_err(what);
        assert!(e.0.contains(says), "{what}: {}", e.0);
    };
    let (nb, ni) = find(&f, |op| matches!(op, Op::StrNext(..)))[0];
    let (pb, pi) = find(&f, |op| matches!(op, Op::StrPiece(_)))[0];
    let Op::StrNext(_, ref args, at, piece) = f.blocks[nb].insts[ni].op else { unreachable!() };
    let text = args[0];
    // The read moved before the first `StrNext`, to where the piece is none.
    let mut g = f.clone();
    let read = g.blocks[pb].insts.remove(pi);
    g.blocks[nb].insts.insert(ni, read);
    refuse(g, "a piece read before it is given", "piece");
    // The read in a block entered other than from the true edge.
    let mut g = f.clone();
    let Term::Branch(c, yes, no) = g.blocks[nb].term else { unreachable!() };
    g.blocks[nb].term = Term::Branch(c, no, yes);
    refuse(g, "a piece read on the false edge", "true edge");
    // The loop's back edge sent to the read, past the `StrNext`.
    let mut g = f.clone();
    let back = (0..g.blocks.len()).find(|&b| b != nb && g.blocks[b].term == Term::Jump(fastc_nir::Block(nb as u32)) && b >= pb).unwrap();
    g.blocks[back].term = Term::Jump(fastc_nir::Block(pb as u32));
    refuse(g, "a piece read from a block with two ways in", "other ways in");
    // The piece set some other way.
    let mut g = f.clone();
    let def = find(&g, |op| matches!(op, Op::StrNone))[0];
    g.blocks[def.0].insts[def.1].op = Op::Str("x".into());
    refuse(g, "a piece set by a literal", "StrNone");
    let mut g = f.clone();
    let wrong = fresh(&mut g, NTy::F64);
    g.blocks[nb].insts[ni].op = Op::StrNext(fastc_check::hir::TextOp::Words, vec![text], wrong, piece);
    refuse(g, "a float position", "position");
    let mut g = f.clone();
    g.blocks[nb].insts[ni].op = Op::StrNext(fastc_check::hir::TextOp::Upper, vec![text], at, piece);
    refuse(g, "a method that gives no pieces", "gives no pieces");
    // The words started far past the end: accepted, and safe.
    let mut g = f.clone();
    let big = fresh(&mut g, NTy::I64);
    g.blocks[nb].insts.insert(ni, inst(big, Op::Const(1 << 40)));
    g.blocks[nb].insts.insert(ni + 1, inst(at, Op::Copy(big)));
    verify(&g, &prog).unwrap();
    let base = fastc_emit_c::emit(&prog, "pieces.fc");
    let c = splice(&base, &fastc_nir::lower::c_name(&prog.fns[index]), &to_c(&g, &prog)).unwrap();
    let run = build_and_run_with(&c, "pieces-far", debug_flags(), debug_runtime());
    assert_eq!(run.code, Some(0), "{run:?}");
    assert!(run.stdout.starts_with("9  quick none"), "{}", run.stdout);
}

/// Printing an array: written with the C backend's descriptor, so never
/// a narrowed `[int]` (whose elements aren't `int`s).
#[test]
fn the_verifier_refuses_array_print_errors() {
    use fastc_nir::{NTy, Narrow, Piece};
    let (_, source) = programs().into_iter().find(|(n, _)| n == "print_arrays").unwrap();
    let prog = front(&source, "print_arrays.fc");
    let index = prog.fns.iter().position(|f| f.name == "main").unwrap();
    let f = lower(&prog, index).unwrap();
    verify(&f, &prog).unwrap();
    let refuse = |g: NFn, what: &str| {
        let e = verify(&g, &prog).expect_err(what);
        assert!(e.0.contains("interpolating"), "{what}: {}", e.0);
    };
    let is_arr_val = |p: &Piece| matches!(p, Piece::Val(r, _) if f.ty(*r).is_arr());
    let (b, i) = find(&f, |op| matches!(op, Op::PrintLine(_, ps) if ps.iter().any(is_arr_val)))[0];
    let Op::PrintLine(fd, ps) = f.blocks[b].insts[i].op.clone() else { unreachable!() };
    let k = ps.iter().position(is_arr_val).unwrap();
    let mut g = f.clone();
    let narrow = fresh(&mut g, NTy::ArrNarrow(Narrow::I8));
    let mut small = ps.clone();
    small[k] = Piece::Val(narrow, None);
    g.blocks[b].insts[i].op = Op::PrintLine(fd, small);
    refuse(g, "a narrowed [int]");
}
