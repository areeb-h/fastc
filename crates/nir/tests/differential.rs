//! NB0 prototype checks (ADR 0096): every function NIR can lower is
//! lowered, verified and turned back into C, spliced into the C backend's
//! output in place of that backend's own definition, and the program is
//! compiled and run both ways. Stdout, stderr and the exit status must be
//! identical, panics included.

use fastc_check::hir::HProgram;
use fastc_nir::{lower, to_c, verify, BinOp, Check, NFn, Op, Rule};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

fn cc() -> String {
    std::env::var("CC").unwrap_or_else(|_| "cc".into())
}

fn scratch() -> PathBuf {
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("nir-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

const FLAGS: &[&str] = &["-std=gnu11", "-ffp-contract=off", "-O1", "-w"];

/// The runtime's objects, compiled once per test process.
fn runtime() -> &'static [PathBuf] {
    static OBJS: OnceLock<Vec<PathBuf>> = OnceLock::new();
    OBJS.get_or_init(|| {
        let out = scratch().join("rt");
        std::fs::create_dir_all(&out).unwrap();
        let src = Path::new(ROOT).join("runtime/src");
        let mut objs = vec![];
        for entry in std::fs::read_dir(&src).unwrap() {
            let p = entry.unwrap().path();
            if p.extension().is_some_and(|e| e == "c") {
                let o = out.join(p.file_stem().unwrap()).with_extension("o");
                let st = Command::new(cc()).args(FLAGS).arg("-I").arg(Path::new(ROOT).join("runtime/include"))
                    .arg("-c").arg(&p).arg("-o").arg(&o).status().unwrap();
                assert!(st.success(), "runtime {} failed to compile", p.display());
                objs.push(o);
            }
        }
        objs
    })
}

fn front(source: &str, name: &str) -> HProgram {
    let (ast, errors) = fastc_syntax::parse(source);
    assert!(errors.is_empty(), "{name}: {errors:?}");
    fastc_check::check(&ast, &fastc_syntax::SourceFile::new(name, source.to_owned()))
        .unwrap_or_else(|e| panic!("{name}: {e:?}"))
}

/// Replace the C backend's definition of `c_name` with `def`. None if the
/// backend didn't emit one (a generic template, say).
fn splice(c: &str, c_name: &str, def: &str) -> Option<String> {
    let mut at = 0;
    for line in c.split_inclusive('\n') {
        let start = at;
        at += line.len();
        let l = line.trim_end();
        if !line.starts_with(' ') && l.ends_with(" {") && l.contains(&format!(" {c_name}(")) && !l.starts_with("static") {
            let end = start + c[start..].find("\n}\n")? + 3;
            return Some(format!("{}{def}{}", &c[..start], &c[end..]));
        }
    }
    None
}

struct Lowered {
    c: String,
    fns: Vec<NFn>,
    refused: Vec<(String, String)>,
}

/// The C backend's program with every lowerable function replaced by its
/// NIR lowering. `edit` may change each function before it is verified.
fn mixed(prog: &HProgram, base: &str, edit: &mut dyn FnMut(&mut NFn)) -> Lowered {
    let mut c = base.to_owned();
    let mut fns = vec![];
    let mut refused = vec![];
    for i in 0..prog.fns.len() {
        match lower(prog, i) {
            Ok(mut f) => {
                edit(&mut f);
                verify(&f, prog).unwrap_or_else(|e| panic!("{}: {}\n{f}", f.name, e.0));
                let name = fastc_nir::lower::c_name(&prog.fns[i]);
                if let Some(next) = splice(&c, &name, &to_c(&f, prog)) {
                    c = next;
                    fns.push(f);
                }
            }
            Err(why) => refused.push((prog.fns[i].name.clone(), why.0)),
        }
    }
    Lowered { c, fns, refused }
}

#[derive(Debug, PartialEq)]
struct Run {
    stdout: String,
    stderr: String,
    code: Option<i32>,
}

fn build_and_run(c: &str, tag: &str) -> Run {
    let dir = scratch();
    let src = dir.join(format!("{tag}.c"));
    let bin = dir.join(tag);
    std::fs::write(&src, c).unwrap();
    let out = Command::new(cc()).args(FLAGS).arg("-I").arg(Path::new(ROOT).join("runtime/include"))
        .arg(&src).args(runtime()).arg("-lm").arg("-o").arg(&bin).output().unwrap();
    assert!(out.status.success(), "{tag}: C compile failed:\n{}", String::from_utf8_lossy(&out.stderr));
    let out = Command::new(&bin).output().unwrap();
    Run {
        stdout: String::from_utf8_lossy(&out.stdout).into(),
        stderr: String::from_utf8_lossy(&out.stderr).into(),
        code: out.status.code(),
    }
}

fn programs() -> Vec<(String, String)> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs");
    let mut v: Vec<_> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "fc"))
        .map(|p| (p.file_stem().unwrap().to_string_lossy().into_owned(), std::fs::read_to_string(&p).unwrap()))
        .collect();
    v.sort();
    v
}

#[test]
fn every_program_runs_the_same_with_nir_functions() {
    let mut report = vec![];
    for (name, source) in programs() {
        let file = format!("{name}.fc");
        let prog = front(&source, &file);
        let base = fastc_emit_c::emit(&prog, &file);
        let lowered = mixed(&prog, &base, &mut |_| {});
        assert!(!lowered.fns.is_empty(), "{name}: nothing lowered: {:?}", lowered.refused);
        let want = build_and_run(&base, &format!("{name}-c"));
        let got = build_and_run(&lowered.c, &format!("{name}-nir"));
        assert_eq!(got, want, "{name}: NIR functions changed the program's behaviour");
        if name.starts_with("panic_") {
            assert_ne!(want.code, Some(0), "{name} was meant to panic: {want:?}");
            assert!(want.stderr.contains(&file), "{name}: panic names no source line: {}", want.stderr);
        }
        let (checked, proven) = lowered.fns.iter().map(NFn::check_counts).fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
        report.push(format!("{name}: {} of {} functions in NIR, checks {checked} kept, {proven} proven", lowered.fns.len(), prog.fns.len()));
    }
    eprintln!("{}", report.join("\n"));
}

/// The comparison can fail: a deliberate miscompile (the first checked
/// add becomes a subtract) changes the output and is caught.
#[test]
fn a_miscompile_is_caught() {
    let (_, source) = programs().into_iter().find(|(n, _)| n == "collatz").unwrap();
    let prog = front(&source, "collatz.fc");
    let base = fastc_emit_c::emit(&prog, "collatz.fc");
    let mut done = false;
    let bad = mixed(&prog, &base, &mut |f| {
        for i in f.blocks.iter_mut().flat_map(|b| &mut b.insts) {
            if let Op::Bin(op @ BinOp::Add, _, _, Check::Checked) = &mut i.op {
                if !done {
                    *op = BinOp::Sub;
                    done = true;
                }
            }
        }
    });
    assert!(done);
    assert_ne!(build_and_run(&bad.c, "mutant-nir"), build_and_run(&base, "mutant-c"));
}

fn collatz_main() -> (HProgram, NFn) {
    let (_, source) = programs().into_iter().find(|(n, _)| n == "collatz").unwrap();
    let prog = front(&source, "collatz.fc");
    let main = prog.main;
    let f = lower(&prog, main).unwrap();
    verify(&f, &prog).unwrap();
    (prog, f)
}

fn proven_step(f: &NFn) -> (usize, usize, Rule) {
    for (b, blk) in f.blocks.iter().enumerate() {
        for (i, inst) in blk.insts.iter().enumerate() {
            if let Op::Bin(_, _, _, Check::Proven(r @ Rule::RangeStep { .. })) = inst.op {
                return (b, i, r);
            }
        }
    }
    panic!("no proven step in\n{f}")
}

/// The verifier re-proves facts rather than trusting them.
#[test]
fn the_verifier_refuses_unproven_facts() {
    let (prog, f) = collatz_main();
    let (b, i, rule) = proven_step(&f);
    let Rule::RangeStep { bound, guard, body } = rule else { unreachable!() };
    let refuse = |g: NFn, what: &str| {
        let e = verify(&g, &prog).expect_err(what);
        assert!(e.0.contains("fact not proven"), "{what}: {}", e.0);
    };

    // A checked add elsewhere marked proven by the same rule.
    let mut g = f.clone();
    let (cb, ci) = g.blocks.iter().enumerate().flat_map(|(b, blk)| blk.insts.iter().enumerate().map(move |(i, x)| (b, i, x)))
        .find(|(_, _, x)| matches!(x.op, Op::Bin(BinOp::Add, _, _, Check::Checked))).map(|(b, i, _)| (b, i)).unwrap();
    if let Op::Bin(_, _, _, c) = &mut g.blocks[cb].insts[ci].op {
        *c = Check::Proven(rule);
    }
    refuse(g, "a checked add marked proven");

    // The guard compares with <= instead of <.
    let mut g = f.clone();
    for inst in &mut g.blocks[guard.0 as usize].insts {
        if let Op::Cmp(op, ..) = &mut inst.op {
            *op = fastc_nir::CmpOp::Le;
        }
    }
    refuse(g, "a <= guard");

    // The counter is assigned again inside the body.
    let mut g = f.clone();
    let Op::Bin(_, v, ..) = g.blocks[b].insts[i].op else { unreachable!() };
    let zero = fastc_nir::Reg(g.regs.len() as u32);
    g.regs.push(fastc_nir::NTy::I64);
    g.blocks[body.0 as usize].insts.insert(0, fastc_nir::Inst { dst: Some(zero), op: Op::Const(0), line: 0 });
    g.blocks[body.0 as usize].insts.insert(1, fastc_nir::Inst { dst: Some(v), op: Op::Copy(zero), line: 0 });
    refuse(g, "a counter changed in the body");

    // The bound is assigned again inside the body.
    let mut g = f.clone();
    let k = fastc_nir::Reg(g.regs.len() as u32);
    g.regs.push(fastc_nir::NTy::I64);
    g.blocks[body.0 as usize].insts.insert(0, fastc_nir::Inst { dst: Some(k), op: Op::Const(5), line: 0 });
    g.blocks[body.0 as usize].insts.insert(1, fastc_nir::Inst { dst: Some(bound), op: Op::Copy(k), line: 0 });
    refuse(g, "a bound changed in the body");

    // The step adds 2.
    let mut g = f.clone();
    let Op::Bin(_, _, one, _) = g.blocks[b].insts[i].op else { unreachable!() };
    for inst in g.blocks.iter_mut().flat_map(|b| &mut b.insts) {
        if inst.dst == Some(one) {
            inst.op = Op::Const(2);
        }
    }
    refuse(g, "a step of 2");
}

#[test]
fn the_verifier_refuses_reads_before_assignment_and_bad_types() {
    let (prog, f) = collatz_main();
    let mut g = f.clone();
    let r = fastc_nir::Reg(g.regs.len() as u32);
    g.regs.push(fastc_nir::NTy::I64);
    g.blocks[0].insts.insert(0, fastc_nir::Inst { dst: None, op: Op::PrintInt(1, r), line: 0 });
    assert!(verify(&g, &prog).unwrap_err().0.contains("read before"));

    let mut g = f.clone();
    let b = fastc_nir::Reg(g.regs.len() as u32);
    g.regs.push(fastc_nir::NTy::Bool);
    g.blocks[0].insts.insert(0, fastc_nir::Inst { dst: Some(b), op: Op::Const(1), line: 0 });
    assert!(verify(&g, &prog).unwrap_err().0.contains("expected"));
}

/// How much of the repository's single-file programs the subset reaches:
/// every example that checks on its own is lowered and verified, and the
/// mixed C is compiled (not run: examples may serve or read input).
#[test]
fn reach_over_the_examples() {
    let mut files = vec![];
    for dir in ["examples", "tests/programs", "bench"] {
        collect(&Path::new(ROOT).join(dir), &mut files);
    }
    files.sort();
    let (mut programs, mut total, mut lowered, mut compiled) = (0, 0, 0, 0);
    let mut reasons: std::collections::BTreeMap<String, usize> = Default::default();
    for path in &files {
        let Ok(source) = std::fs::read_to_string(path) else { continue };
        let (ast, errors) = fastc_syntax::parse(&source);
        if !errors.is_empty() || source.contains("\nimport ") || source.starts_with("import ") {
            continue;
        }
        let name = path.display().to_string();
        let Ok(prog) = fastc_check::check(&ast, &fastc_syntax::SourceFile::new(&name, source.clone())) else { continue };
        programs += 1;
        total += prog.fns.len();
        let base = fastc_emit_c::emit(&prog, &name);
        let l = mixed(&prog, &base, &mut |_| {});
        lowered += l.fns.len();
        for (_, why) in &l.refused {
            let key: String = why.split(['`', '(']).next().unwrap_or(why).trim().to_owned();
            *reasons.entry(key).or_default() += 1;
        }
        if !l.fns.is_empty() {
            let src = scratch().join("reach.c");
            std::fs::write(&src, &l.c).unwrap();
            let out = Command::new(cc()).args(FLAGS).arg("-fsyntax-only").arg("-I").arg(Path::new(ROOT).join("runtime/include"))
                .arg(&src).output().unwrap();
            assert!(out.status.success(), "{name}: mixed C doesn't compile:\n{}", String::from_utf8_lossy(&out.stderr));
            compiled += 1;
        }
    }
    let mut top: Vec<_> = reasons.into_iter().collect();
    top.sort_by_key(|t| std::cmp::Reverse(t.1));
    eprintln!("{programs} programs, {total} functions, {lowered} lowered and verified, {compiled} mixed programs compiled");
    for (why, n) in top.iter().take(12) {
        eprintln!("  {n:5}  {why}");
    }
    assert!(programs > 0 && lowered > 0);
}

fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            collect(&p, out);
        } else if p.extension().is_some_and(|e| e == "fc") {
            out.push(p);
        }
    }
}

fn arrays_fn(name: &str) -> (HProgram, NFn) {
    let (_, source) = programs().into_iter().find(|(n, _)| n == "arrays").unwrap();
    let prog = front(&source, "arrays.fc");
    let index = prog.fns.iter().position(|f| f.name == name).unwrap();
    let f = lower(&prog, index).unwrap();
    verify(&f, &prog).unwrap();
    (prog, f)
}

/// The first proven index read: (block, instruction, rule).
fn proven_read(f: &NFn) -> (usize, usize, Rule) {
    for (b, blk) in f.blocks.iter().enumerate() {
        for (i, inst) in blk.insts.iter().enumerate() {
            if let Op::ArrGet(_, _, _, Check::Proven(r)) = inst.op {
                return (b, i, r);
            }
        }
    }
    panic!("no proven read in\n{f}")
}

fn fresh(g: &mut NFn, t: fastc_nir::NTy) -> fastc_nir::Reg {
    g.regs.push(t);
    fastc_nir::Reg(g.regs.len() as u32 - 1)
}

fn inst(dst: fastc_nir::Reg, op: Op) -> fastc_nir::Inst {
    fastc_nir::Inst { dst: Some(dst), op, line: 0 }
}

/// [`Rule::InBounds`] is re-proved, not trusted: each corruption below
/// would let a read go out of bounds, and the verifier refuses it.
#[test]
fn the_verifier_refuses_unproven_bounds() {
    for name in ["sum_range", "sum_each"] {
        let (prog, f) = arrays_fn(name);
        let (b, i, rule) = proven_read(&f);
        let Rule::InBounds { bound, guard, body } = rule else { unreachable!() };
        let Op::ArrGet(arr, v, ..) = f.blocks[b].insts[i].op else { unreachable!() };
        let refuse = |g: NFn, what: &str| {
            let e = verify(&g, &prog).expect_err(what);
            assert!(e.0.contains("fact not proven"), "{name}: {what}: {}", e.0);
        };

        // The guard compares with <=.
        let mut g = f.clone();
        for x in &mut g.blocks[guard.0 as usize].insts {
            if let Op::Cmp(op, ..) = &mut x.op {
                *op = fastc_nir::CmpOp::Le;
            }
        }
        refuse(g, "a <= guard");

        // The bound isn't the count: a constant replaces it.
        let mut g = f.clone();
        for x in g.blocks.iter_mut().flat_map(|b| &mut b.insts) {
            if x.op == Op::ArrLen(arr) {
                x.op = Op::Const(100);
            }
        }
        refuse(g, "a bound other than the count");

        // The index starts at -1.
        let mut g = f.clone();
        let start = g.blocks.iter().flat_map(|b| &b.insts)
            .find_map(|x| match x.op { Op::Copy(s) if x.dst == Some(v) => Some(s), _ => None }).unwrap();
        for x in g.blocks.iter_mut().flat_map(|b| &mut b.insts) {
            if x.dst == Some(start) {
                x.op = Op::Const(-1);
            }
        }
        refuse(g, "a start of -1");

        // The index is changed in the body before the read.
        let mut g = f.clone();
        let k = fresh(&mut g, fastc_nir::NTy::I64);
        g.blocks[body.0 as usize].insts.insert(0, inst(k, Op::Const(1000)));
        g.blocks[body.0 as usize].insts.insert(1, inst(v, Op::Copy(k)));
        refuse(g, "an index changed before the read");

        // The bound is changed in the body before the read.
        let mut g = f.clone();
        let k = fresh(&mut g, fastc_nir::NTy::I64);
        g.blocks[body.0 as usize].insts.insert(0, inst(k, Op::ArrLen(arr)));
        g.blocks[body.0 as usize].insts.insert(1, inst(bound, Op::Copy(k)));
        refuse(g, "a bound defined twice");

        // The same read, with the same fact, before the loop.
        let mut g = f.clone();
        let x = fresh(&mut g, fastc_nir::NTy::I64);
        let early = fastc_nir::Inst { dst: Some(x), op: g.blocks[b].insts[i].op.clone(), line: 0 };
        let at = g.blocks[0].insts.iter().position(|x| x.dst == Some(v)).unwrap() + 1;
        g.blocks[0].insts.insert(at, early);
        refuse(g, "a read before the guard");

        // A different array's read under this array's fact.
        let mut g = f.clone();
        let other = fresh(&mut g, fastc_nir::NTy::ArrI64);
        g.params.push(other);
        g.param_names.push("other".into());
        if let Op::ArrGet(a, ..) = &mut g.blocks[b].insts[i].op {
            *a = other;
        }
        refuse(g, "another array");
    }

    // An array parameter can't be assigned at all.
    let (prog, f) = arrays_fn("pairs");
    let mut g = f.clone();
    let (xs, ys) = (g.params[0], g.params[1]);
    g.blocks[0].insts.insert(0, inst(xs, Op::Copy(ys)));
    assert!(verify(&g, &prog).unwrap_err().0.contains("array register is assigned"));
}
