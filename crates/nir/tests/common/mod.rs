//! Helpers shared by the NIR test programs: the front end, the C
//! compiler and runtime, splicing NIR functions into the C backend's output.
#![allow(dead_code, unused_imports)]

pub use fastc_check::hir::HProgram;
pub use fastc_nir::{lower, to_c, verify, BinOp, Check, NFn, Op, Rule};
pub use std::path::{Path, PathBuf};
pub use std::process::Command;
pub use std::sync::OnceLock;

pub const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

pub fn cc() -> String {
    std::env::var("CC").unwrap_or_else(|_| "cc".into())
}

pub fn scratch() -> PathBuf {
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("nir-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

pub const FLAGS: &[&str] = &["-std=gnu11", "-ffp-contract=off", "-O1", "-w"];

/// `fastc build --debug`'s instrumentation: sanitizers, and the runtime's
/// leak tracker (`fc_rt_init(true)`), which exits 70 on any leak. Where
/// the C compiler can't link the sanitizers (a Clang without its runtime
/// libraries), the leak tracker alone.
pub fn debug_flags() -> &'static [&'static str] {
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
pub fn runtime() -> &'static [PathBuf] {
    static OBJS: OnceLock<Vec<PathBuf>> = OnceLock::new();
    OBJS.get_or_init(|| runtime_with(FLAGS, "rt"))
}

pub fn debug_runtime() -> &'static [PathBuf] {
    static OBJS: OnceLock<Vec<PathBuf>> = OnceLock::new();
    OBJS.get_or_init(|| runtime_with(debug_flags(), "rt-debug"))
}

pub fn runtime_with(flags: &[&str], dir: &str) -> Vec<PathBuf> {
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

pub fn front(source: &str, name: &str) -> HProgram {
    let (ast, errors) = fastc_syntax::parse(source);
    assert!(errors.is_empty(), "{name}: {errors:?}");
    fastc_check::check(&ast, &fastc_syntax::SourceFile::new(name, source.to_owned()))
        .unwrap_or_else(|e| panic!("{name}: {e:?}"))
}

/// Replace the C backend's definition of `c_name` with `def`. None if the
/// backend didn't emit one (a generic template, say).
pub fn splice(c: &str, c_name: &str, def: &str) -> Option<String> {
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

pub struct Lowered {
    pub c: String,
    pub fns: Vec<NFn>,
    pub refused: Vec<(String, String)>,
}

/// The C backend's program with every lowerable function replaced by its
/// NIR lowering. `edit` may change each function before it is verified.
pub fn mixed(prog: &HProgram, base: &str, edit: &mut dyn FnMut(&mut NFn)) -> Lowered {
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
pub struct Run {
    pub stdout: String,
    pub stderr: String,
    pub code: Option<i32>,
}

pub fn build_and_run(c: &str, tag: &str) -> Run {
    build_and_run_with(c, tag, FLAGS, runtime())
}

pub fn build_and_run_with(c: &str, tag: &str, flags: &[&str], rt: &[PathBuf]) -> Run {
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

pub fn programs() -> Vec<(String, String)> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs");
    let mut v: Vec<_> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "fc"))
        .map(|p| (p.file_stem().unwrap().to_string_lossy().into_owned(), std::fs::read_to_string(&p).unwrap()))
        .collect();
    v.sort();
    v
}

pub fn fresh(g: &mut NFn, t: fastc_nir::NTy) -> fastc_nir::Reg {
    g.regs.push(t);
    fastc_nir::Reg(g.regs.len() as u32 - 1)
}

pub fn inst(dst: fastc_nir::Reg, op: Op) -> fastc_nir::Inst {
    fastc_nir::Inst { dst: Some(dst), op, line: 0 }
}

/// Positions of the instructions matching `p`.
pub fn find(f: &NFn, p: impl Fn(&Op) -> bool) -> Vec<(usize, usize)> {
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
