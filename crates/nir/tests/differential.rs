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

/// `fastc build --debug`'s instrumentation: sanitizers, and the runtime's
/// leak tracker (`fc_rt_init(true)`), which exits 70 on any leak. Where
/// the C compiler can't link the sanitizers (a Clang without its runtime
/// libraries), the leak tracker alone.
fn debug_flags() -> &'static [&'static str] {
    static FLAGS: OnceLock<Vec<&'static str>> = OnceLock::new();
    FLAGS.get_or_init(|| {
        let sanitizers = ["-fsanitize=address,undefined", "-fno-sanitize-recover=all", "-fno-omit-frame-pointer"];
        let probe = scratch().join("probe.c");
        std::fs::write(&probe, "int main(void) { return 0; }\n").unwrap();
        let linked = Command::new(cc()).args(sanitizers).arg(&probe).arg("-o").arg(scratch().join("probe"))
            .output().is_ok_and(|o| o.status.success());
        if !linked {
            eprintln!("note: {} can't link the sanitizers; debug runs use the leak tracker alone", cc());
        }
        let mut f = vec!["-std=gnu11", "-ffp-contract=off", "-O0", "-w", "-DFC_DEBUG"];
        if linked {
            f.extend(sanitizers);
        }
        f
    })
}

/// The runtime's objects, compiled once per test process.
fn runtime() -> &'static [PathBuf] {
    static OBJS: OnceLock<Vec<PathBuf>> = OnceLock::new();
    OBJS.get_or_init(|| runtime_with(FLAGS, "rt"))
}

fn debug_runtime() -> &'static [PathBuf] {
    static OBJS: OnceLock<Vec<PathBuf>> = OnceLock::new();
    OBJS.get_or_init(|| runtime_with(debug_flags(), "rt-debug"))
}

fn runtime_with(flags: &[&str], dir: &str) -> Vec<PathBuf> {
    {
        let out = scratch().join(dir);
        std::fs::create_dir_all(&out).unwrap();
        let src = Path::new(ROOT).join("runtime/src");
        let mut objs = vec![];
        for entry in std::fs::read_dir(&src).unwrap() {
            let p = entry.unwrap().path();
            if p.extension().is_some_and(|e| e == "c") {
                let o = out.join(p.file_stem().unwrap()).with_extension("o");
                let st = Command::new(cc()).args(flags).arg("-I").arg(Path::new(ROOT).join("runtime/include"))
                    .arg("-c").arg(&p).arg("-o").arg(&o).status().unwrap();
                assert!(st.success(), "runtime {} failed to compile", p.display());
                objs.push(o);
            }
        }
        objs
    }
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
    build_and_run_with(c, tag, FLAGS, runtime())
}

fn build_and_run_with(c: &str, tag: &str, flags: &[&str], rt: &[PathBuf]) -> Run {
    let dir = scratch();
    let src = dir.join(format!("{tag}.c"));
    let bin = dir.join(tag);
    std::fs::write(&src, c).unwrap();
    let out = Command::new(cc()).args(flags).arg("-I").arg(Path::new(ROOT).join("runtime/include"))
        .arg(&src).args(rt).arg("-lm").arg("-o").arg(&bin).output().unwrap();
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
    let full = std::env::var_os("NIR_FULL").is_some();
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
            // NIR_FULL=1 shows each reason whole, not its first words.
            let key: String = if full { why.chars().take(90).collect() } else { why.split(['`', '(']).next().unwrap_or(why).trim().to_owned() };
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
    for (why, n) in top.iter().take(if full { 40 } else { 12 }) {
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

/// Slice 3's releases are right: in a debug build (sanitizers and the
/// runtime's leak tracker) every program not named for a panic runs the
/// same with its NIR functions, without a sanitizer report or a leak
/// (exit 70), so no array leaks, is released twice or is used after its
/// release. (`bits` panics on purpose, before its program ends.)
#[test]
fn nir_functions_free_every_array_once() {
    for (name, source) in programs().into_iter().filter(|(n, _)| !n.starts_with("panic_")) {
        let file = format!("{name}.fc");
        let prog = front(&source, &file);
        let base = fastc_emit_c::emit(&prog, &file);
        let lowered = mixed(&prog, &base, &mut |_| {});
        let want = build_and_run_with(&base, &format!("{name}-c-debug"), debug_flags(), debug_runtime());
        let got = build_and_run_with(&lowered.c, &format!("{name}-nir-debug"), debug_flags(), debug_runtime());
        assert_eq!(got, want, "{name}: NIR functions changed the debug build's behaviour");
        assert!(matches!(want.code, Some(0 | 101)) && !want.stderr.contains("Sanitizer"), "{name}: {want:?}");
        if name == "owned" {
            assert_eq!(got.code, Some(0), "{got:?}");
        }
    }
}

fn owned_fn(name: &str) -> (HProgram, NFn) {
    let (_, source) = programs().into_iter().find(|(n, _)| n == "owned").unwrap();
    let prog = front(&source, "owned.fc");
    let index = prog.fns.iter().position(|f| f.name == name).unwrap();
    let f = lower(&prog, index).unwrap();
    verify(&f, &prog).unwrap();
    (prog, f)
}

/// Positions of the instructions matching `p`.
fn find(f: &NFn, p: impl Fn(&Op) -> bool) -> Vec<(usize, usize)> {
    let mut out = vec![];
    for (b, blk) in f.blocks.iter().enumerate() {
        for (i, x) in blk.insts.iter().enumerate() {
            if p(&x.op) {
                out.push((b, i));
            }
        }
    }
    out
}

/// The debug build's leak check can fail: the same function with one
/// release left out, not verified, leaks and exits 70.
#[test]
fn a_leak_is_caught() {
    let (_, source) = programs().into_iter().find(|(n, _)| n == "owned").unwrap();
    let prog = front(&source, "owned.fc");
    let base = fastc_emit_c::emit(&prog, "owned.fc");
    let index = prog.fns.iter().position(|f| f.name == "early").unwrap();
    let mut f = lower(&prog, index).unwrap();
    let (b, i) = find(&f, |op| matches!(op, Op::Release(_)))[0];
    f.blocks[b].insts.remove(i);
    let c = splice(&base, &fastc_nir::lower::c_name(&prog.fns[index]), &to_c(&f, &prog)).unwrap();
    let run = build_and_run_with(&c, "leak-nir-debug", debug_flags(), debug_runtime());
    assert_eq!(run.code, Some(70), "a leak wasn't reported: {run:?}");
}

/// The ownership check is the verifier's, not the lowering's: each
/// corruption below would leak, release twice or use a released array.
#[test]
fn the_verifier_refuses_ownership_errors() {
    let refuse = |prog: &HProgram, g: NFn, what: &str, says: &str| {
        let e = verify(&g, prog).expect_err(what);
        assert!(e.0.contains(says), "{what}: {}", e.0);
    };
    let (prog, f) = owned_fn("early");
    let releases = find(&f, |op| matches!(op, Op::Release(_)));
    assert!(releases.len() >= 4, "{f}");

    // Each release left out: a leak at a return or a join that disagrees.
    for &(b, i) in &releases {
        let mut g = f.clone();
        g.blocks[b].insts.remove(i);
        let e = verify(&g, &prog).expect_err("a release left out");
        assert!(e.0.contains("leak") || e.0.contains("entered holding"), "{}", e.0);
    }

    // A release done twice.
    let mut g = f.clone();
    let (b, i) = releases[0];
    let again = g.blocks[b].insts[i].clone();
    g.blocks[b].insts.insert(i, again);
    refuse(&prog, g, "a second release", "holds no array");

    // A read after the release.
    let (prog, f) = owned_fn("cow");
    let mut g = f.clone();
    let (b, i) = find(&f, |op| matches!(op, Op::Release(_)))[0];
    let Op::Release(a) = g.blocks[b].insts[i].op else { unreachable!() };
    let n = fresh(&mut g, fastc_nir::NTy::I64);
    g.blocks[b].insts.insert(i + 1, inst(n, Op::ArrLen(a)));
    refuse(&prog, g, "a use after release", "holds no array");

    // An owned array overwritten while it still holds one.
    let mut g = f.clone();
    let (b, i) = find(&f, |op| matches!(op, Op::ArrNew))[0];
    let dst = g.blocks[b].insts[i].dst.unwrap();
    g.blocks[b].insts.insert(i + 1, inst(dst, Op::ArrNew));
    refuse(&prog, g, "an overwrite", "would leak");

    // A borrowed parameter pushed to, released or returned.
    let (prog, f) = owned_fn("same");
    let xs = f.params[0];
    for (op, says) in [(Op::Release(xs), "borrowed parameter"), (Op::ArrPush(xs, xs), "")] {
        let mut g = f.clone();
        g.blocks[0].insts.insert(0, fastc_nir::Inst { dst: None, op, line: 0 });
        let e = verify(&g, &prog).expect_err("a change to a parameter");
        assert!(e.0.contains(says), "{}", e.0);
    }
    let mut g = f.clone();
    let shares = find(&g, |op| matches!(op, Op::ArrShare(_)));
    let (b, i) = shares[0];
    g.blocks[b].insts.remove(i);
    for blk in &mut g.blocks {
        if let fastc_nir::Term::Ret(Some(r)) = &mut blk.term {
            *r = xs;
        }
    }
    refuse(&prog, g, "a parameter returned without sharing", "doesn't own");
}

/// A proven store rests on the same rule as a read: a new array put in
/// the register inside the loop, after its count was taken, is refused.
#[test]
fn the_verifier_refuses_unproven_stores() {
    let (prog, f) = owned_fn("doubled");
    let stores = find(&f, |op| matches!(op, Op::ArrSet(_, _, _, _, Check::Proven(_))));
    assert_eq!(stores.len(), 2, "{f}");
    let (b, i) = stores[0];
    let Op::ArrSet(arr, ..) = f.blocks[b].insts[i].op else { unreachable!() };
    let mut g = f.clone();
    let t = fresh(&mut g, fastc_nir::NTy::ArrI64);
    g.blocks[b].insts.splice(i..i, [
        inst(t, Op::ArrNew),
        fastc_nir::Inst { dst: None, op: Op::Release(arr), line: 0 },
        inst(arr, Op::Move(t)),
    ]);
    let e = verify(&g, &prog).expect_err("a new array before the store");
    assert!(e.0.contains("fact not proven") && e.0.contains("without taking its count"), "{}", e.0);
}

/// Element types are checked: a float pushed into a `[bool]`, an int
/// stored into a `[float]` and an int printed through the float printer
/// are refused.
#[test]
fn the_verifier_refuses_mixed_element_types() {
    let (_, source) = programs().into_iter().find(|(n, _)| n == "floats").unwrap();
    let prog = front(&source, "floats.fc");
    let lowered = |name: &str| {
        let index = prog.fns.iter().position(|f| f.name == name).unwrap();
        let f = lower(&prog, index).unwrap();
        verify(&f, &prog).unwrap();
        f
    };
    let refuse = |g: NFn, what: &str| {
        let e = verify(&g, &prog).expect_err(what);
        assert!(e.0.contains("expected") || e.0.contains("print of"), "{what}: {}", e.0);
    };

    let f = lowered("sieve");
    let mut g = f.clone();
    let (b, i) = find(&g, |op| matches!(op, Op::ArrPush(..)))[0];
    let Op::ArrPush(a, _) = g.blocks[b].insts[i].op else { unreachable!() };
    let x = fresh(&mut g, fastc_nir::NTy::F64);
    g.blocks[b].insts.splice(i..=i, [inst(x, Op::Float(1.0)), fastc_nir::Inst { dst: None, op: Op::ArrPush(a, x), line: 0 }]);
    refuse(g, "a float pushed into a [bool]");

    let f = lowered("scale");
    let mut g = f.clone();
    let (b, i) = find(&g, |op| matches!(op, Op::ArrSet(..)))[0];
    let Op::ArrSet(a, ix, _, fe, c) = g.blocks[b].insts[i].op else { unreachable!() };
    let n = fresh(&mut g, fastc_nir::NTy::I64);
    g.blocks[b].insts.splice(i..=i, [inst(n, Op::Const(3)), fastc_nir::Inst { dst: None, op: Op::ArrSet(a, ix, n, fe, c), line: 0 }]);
    refuse(g, "an int stored into a [float]");

    let mut g = f.clone();
    let n = fresh(&mut g, fastc_nir::NTy::I64);
    g.blocks[0].insts.insert(0, inst(n, Op::Const(3)));
    g.blocks[0].insts.insert(1, fastc_nir::Inst { dst: None, op: Op::Print(1, n), line: 0 });
    refuse(g, "an int through the float printer");
}

/// Strings follow the arrays' ownership: a string pushed into an array is
/// moved, so using it afterwards, or pushing a borrowed parameter without
/// a share, is refused; a method's argument types are checked.
#[test]
fn the_verifier_refuses_string_errors() {
    let (_, source) = programs().into_iter().find(|(n, _)| n == "strings").unwrap();
    let prog = front(&source, "strings.fc");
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

    // The pushed string read after the push.
    let f = lowered("shout");
    let (b, i) = find(&f, |op| matches!(op, Op::ArrPush(..)))[0];
    let Op::ArrPush(_, v) = f.blocks[b].insts[i].op else { unreachable!() };
    let mut g = f.clone();
    let n = fresh(&mut g, fastc_nir::NTy::I64);
    g.blocks[b].insts.insert(i + 1, inst(n, Op::Text(fastc_nir::TextOp::Count, vec![v])));
    refuse(g, "a string used after it was pushed", "holds no array");

    // A borrowed parameter pushed without a share.
    let f = lowered("count");
    let w = f.params[1];
    let mut g = f.clone();
    let t = fresh(&mut g, fastc_nir::NTy::ArrStr);
    g.blocks[0].insts.splice(0..0, [inst(t, Op::ArrNew), fastc_nir::Inst { dst: None, op: Op::ArrPush(t, w), line: 0 }]);
    refuse(g, "a parameter pushed", "borrowed parameter");

    // A method given an int where it takes a string.
    let f = lowered("methods");
    let mut g = f.clone();
    let (b, i) = find(&g, |op| matches!(op, Op::Text(fastc_nir::TextOp::Contains, _)))[0];
    let n = fresh(&mut g, fastc_nir::NTy::I64);
    if let Op::Text(_, args) = &mut g.blocks[b].insts[i].op {
        args[1] = n;
    }
    g.blocks[b].insts.insert(i, inst(n, Op::Const(1)));
    refuse(g, "an int for a string argument", "takes");
}

/// Records follow the same ownership: a value moved into a record can't be
/// used after, a borrowed record can't be changed, a field read of a
/// string or array must be released, and the types of fields are checked
/// against the program's record.
#[test]
fn the_verifier_refuses_record_errors() {
    let (_, source) = programs().into_iter().find(|(n, _)| n == "records").unwrap();
    let prog = front(&source, "records.fc");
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
    let point = prog.types.iter().position(|t| t.name == "Point").unwrap() as u32;

    // The string set into a field read after the set.
    let f = lowered("renamed");
    let (b, i) = find(&f, |op| matches!(op, Op::SetField(_, _, v) if f.ty(*v) == fastc_nir::NTy::Str))[0];
    let Op::SetField(_, _, v) = f.blocks[b].insts[i].op else { unreachable!() };
    let mut g = f.clone();
    let n = fresh(&mut g, fastc_nir::NTy::I64);
    g.blocks[b].insts.insert(i + 1, inst(n, Op::Text(fastc_nir::TextOp::Count, vec![v])));
    refuse(g, "a string used after it was set into a field", "holds no array");

    // A field of the borrowed parameter changed in place.
    let f = lowered("moved");
    let p = f.params[0];
    let mut g = f.clone();
    let (b, i) = find(&g, |op| matches!(op, Op::SetField(..)))[0];
    if let Op::SetField(a, ..) = &mut g.blocks[b].insts[i].op {
        *a = p;
    }
    refuse(g, "a borrowed record changed", "borrowed parameter");

    // A new record given its fields out of order.
    let f = lowered("item");
    let mut g = f.clone();
    let (b, i) = find(&g, |op| matches!(op, Op::RecNew(vals) if vals.len() == 5))[0];
    if let Op::RecNew(vals) = &mut g.blocks[b].insts[i].op {
        vals.swap(1, 2);
    }
    refuse(g, "fields out of order", "the record's fields are");

    // An array read from a field and never released.
    let f = lowered("tag_count");
    let (fb, fi) = find(&f, |op| matches!(op, Op::Field(..)))[0];
    let tags = f.blocks[fb].insts[fi].dst.unwrap();
    assert!(f.ty(tags).is_arr());
    let mut g = f.clone();
    let (b, i) = find(&g, |op| *op == Op::Release(tags))[0];
    g.blocks[b].insts.remove(i);
    refuse(g, "a field's array never released", "holding");

    // A field the record doesn't have.
    let mut g = f.clone();
    if let Op::Field(_, k) = &mut g.blocks[fb].insts[fi].op {
        *k = 99;
    }
    refuse(g, "a field out of range", "no field");

    // A register of a type that isn't a record NIR has.
    let mut g = f.clone();
    fresh(&mut g, fastc_nir::NTy::Rec(9999));
    refuse(g, "a made-up record type", "isn't a record NIR has");

    // Records compared with `==`, which the C backend does by field.
    let f = lowered("origin");
    let mut g = f.clone();
    let (b, i) = find(&g, |op| matches!(op, Op::RecNew(_)))[0];
    let r = g.blocks[b].insts[i].dst.unwrap();
    assert_eq!(g.ty(r), fastc_nir::NTy::Rec(point));
    let c = fresh(&mut g, fastc_nir::NTy::Bool);
    g.blocks[b].insts.insert(i + 1, inst(c, Op::Cmp(fastc_nir::CmpOp::Eq, r, r)));
    refuse(g, "records compared", "comparing");
}

/// Failure is checked like the rest: a result's value is taken only on
/// the edge that tested it, an error is released or passed on exactly
/// once, a failing call's result is always split, and nothing owned is
/// left behind when a function fails.
#[test]
fn the_verifier_refuses_failure_errors() {
    let (_, source) = programs().into_iter().find(|(n, _)| n == "failures").unwrap();
    let prog = front(&source, "failures.fc");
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
    let f = lowered("sum_all");

    // The ok value taken after another instruction.
    let (b, i) = find(&f, |op| matches!(op, Op::TakeOk(_)))[0];
    assert_eq!(i, 0);
    let mut g = f.clone();
    let n = fresh(&mut g, fastc_nir::NTy::I64);
    g.blocks[b].insts.insert(0, inst(n, Op::Const(0)));
    refuse(g, "a take after another instruction", "takes from");

    // The error taken on the ok edge.
    let mut g = f.clone();
    let Op::TakeOk(x) = g.blocks[b].insts[0].op else { unreachable!() };
    let err = g.err.unwrap();
    let e = fresh(&mut g, err);
    g.blocks[b].insts[0] = inst(e, Op::TakeErr(x));
    refuse(g, "an error taken on the ok edge", "takes from");

    // Failing while the array the loop keeps is still held.
    let mut g = f.clone();
    let (fb, _) = (0..g.blocks.len()).map(|b| (b, 0)).find(|&(b, _)| matches!(g.blocks[b].term, fastc_nir::Term::Fail(..))).unwrap();
    let r = g.blocks[fb].insts.iter().rposition(|i| matches!(i.op, Op::Release(_))).expect("a release before failing");
    g.blocks[fb].insts.remove(r);
    refuse(g, "an array leaked by `?`", "leak");

    // Failing with something other than the error type.
    let mut g = f.clone();
    let n = fresh(&mut g, fastc_nir::NTy::I64);
    g.blocks[fb].insts.push(inst(n, Op::Const(1)));
    if let fastc_nir::Term::Fail(r, ..) = &mut g.blocks[fb].term {
        *r = n;
    }
    refuse(g, "failing with an int", "fails with");

    // A failing call's result kept in an int.
    let mut g = f.clone();
    let (cb, ci) = find(&g, |op| matches!(op, Op::Call(..)))[0];
    let n = fresh(&mut g, fastc_nir::NTy::I64);
    g.blocks[cb].insts[ci].dst = Some(n);
    refuse(g, "a result not split", "isn't kept for a split");

    // A result released instead of split.
    let mut g = f.clone();
    let x = g.blocks[cb].insts[ci].dst.unwrap();
    g.blocks[cb].insts.insert(ci + 1, fastc_nir::Inst { dst: None, op: Op::Release(x), line: 0 });
    refuse(g, "a result released", "expected an array");

    // A caught error never released.
    let f = lowered("first_bad");
    let (b, _) = find(&f, |op| matches!(op, Op::TakeErr(_)))[0];
    let Some(e) = f.blocks[b].insts[0].dst else { unreachable!() };
    let mut g = f.clone();
    let (rb, ri) = find(&g, |op| *op == Op::Release(e))[0];
    g.blocks[rb].insts.remove(ri);
    refuse(g, "a caught error leaked", "leak");
}

/// `any` and `all` leave their loop early: the element they hold is
/// released on that path too, or the verifier refuses the function.
#[test]
fn the_verifier_refuses_an_early_exit_that_leaks() {
    let (_, source) = programs().into_iter().find(|(n, _)| n == "each").unwrap();
    let prog = front(&source, "each.fc");
    let index = prog.fns.iter().position(|f| f.name == "has").unwrap();
    let f = lower(&prog, index).unwrap();
    verify(&f, &prog).unwrap();
    // The decided path: sets the result to true, releases the element,
    // leaves the loop.
    let (b, i) = find(&f, |op| *op == Op::Bool(true))[0];
    let r = f.blocks[b].insts[i + 2..].iter().position(|i| matches!(i.op, Op::Release(_))).expect("a release before leaving") + i + 2;
    let mut g = f.clone();
    g.blocks[b].insts.remove(r);
    let e = verify(&g, &prog).expect_err("an element leaked by `any`");
    assert!(e.0.contains("holding"), "{}", e.0);
}

/// The builtins' types and ownership are checked: each corruption below
/// is refused.
#[test]
fn the_verifier_refuses_builtin_errors() {
    use fastc_nir::NTy;
    let (_, source) = programs().into_iter().find(|(n, _)| n == "builtins").unwrap();
    let prog = front(&source, "builtins.fc");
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

    // A repeated array never released.
    let f = lowered("grow");
    let mut g = f.clone();
    let r = fresh(&mut g, NTy::ArrI64);
    let (b, i) = find(&g, |op| matches!(op, Op::ArrRepeat(..)))[0];
    let Op::ArrRepeat(a, n) = g.blocks[b].insts[i].op else { unreachable!() };
    g.blocks[b].insts.insert(i, inst(r, Op::ArrRepeat(a, n)));
    refuse(g, "a repeated array leaked", "leak");

    // A slice whose result type isn't its array's.
    let f = lowered("middle");
    let mut g = f.clone();
    let (b, i) = find(&g, |op| matches!(op, Op::ArrSlice(..)))[0];
    let r = fresh(&mut g, NTy::ArrF64);
    g.blocks[b].insts[i].dst = Some(r);
    refuse(g, "a slice of another type", "result");

    let f = lowered("has");
    let (xs, ss, name) = (f.params[0], f.params[3], f.params[4]);
    // The sum of strings; contains with a value of another type; the
    // min of two strings.
    for (op, dst, what, says) in [
        (Op::ArrSum(ss), NTy::I64, "a sum of strings", "the sum of an array of Str"),
        (Op::ArrHas(ss, xs), NTy::Bool, "contains given an array", "expected Str"),
        (Op::MinMax(false, name, name), NTy::Str, "the min of strings", "min or max of Str"),
    ] {
        let mut g = f.clone();
        let r = fresh(&mut g, dst);
        g.blocks[0].insts.insert(0, inst(r, op));
        refuse(g, what, says);
    }
}
