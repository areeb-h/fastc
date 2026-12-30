//! The website's editor: the compiler's own parser, checker and formatter,
//! and a small runner, behind one function taking source and giving JSON.
use fastc_check::hir::LocalKind;
use fastc_syntax::{diag::{json_str, Diagnostic}, module_loader::{self, LoadError, LoadLimits}, testing};
use std::path::Path;
pub mod generate;
pub mod run;
use run::{short, Flow, Run, MESSAGE};

const LIMITS: LoadLimits = LoadLimits { graph: fastc_syntax::module_graph::GraphLimits { nodes: 64, edges: 512, depth: 32 }, source_bytes: 8 << 20 };

/// The page's inputs are the same at every visit: `fastc test --seed 27`.
const SEED: u64 = 27;

fn diags(ds: &[&Diagnostic]) -> String {
    let all: Vec<_> = ds.iter().map(|d| format!("{{\"from\":{},\"to\":{},\"message\":{},\"help\":{}}}", d.span.start, d.span.end, json_str(&d.message),
        d.help.as_deref().map_or("null".into(), json_str))).collect();
    format!("{{\"ok\":false,\"errors\":[{}]}}", all.join(","))
}
fn note(message: &str) -> String { format!("{{\"ok\":false,\"errors\":[{{\"from\":0,\"to\":0,\"message\":{},\"help\":null}}]}}", json_str(message)) }

/// Checks `source`; with `execute`, also runs `main` and the tests.
pub fn play(source: &str, execute: bool) -> String {
    let (mut program, declarations, errors) = fastc_syntax::parser::parse_module(source);
    if !errors.is_empty() { return diags(&errors.iter().collect::<Vec<_>>()); }
    let names: Vec<_> = testing::runs(&program.tests).iter().map(|(i, _)| program.tests[*i].name.clone()).collect();
    testing::include(&mut program);
    let graph = match module_loader::load_parsed(Path::new("/"), Path::new("/main.fc"), LIMITS, source.into(), program, declarations) {
        Ok(g) => g,
        Err(LoadError::Import { span, cause, .. }) => return match *cause {
            LoadError::Std { message, help } => diags(&[&Diagnostic::new(span, message).help(help)]),
            _ => diags(&[&Diagnostic::new(span, "this editor holds one file, so it can only import from std")]),
        },
        Err(_) => return note("this program is too large for the page"),
    };
    let p = match fastc_check::check_modules(&graph) {
        Ok(p) => p,
        Err(ds) => return diags(&ds.iter().filter(|d| d.module == 0).map(|d| &d.diagnostic).collect::<Vec<_>>()),
    };
    let (homes, _) = fastc_check::declared_modules(&graph);
    // What each name is, for the page's hints.
    let mut hints = Vec::new();
    for (i, f) in p.fns.iter().enumerate().take(p.declared) {
        if homes.get(i) != Some(&0) || f.instance != 0 { continue; }
        let Some(decl) = graph.modules[0].program.fns.get(i) else { continue };
        if testing::is_property_function(&decl.name) { continue; }
        let locals: Vec<_> = f.locals.iter().filter(|l| !l.name.is_empty() && l.name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')).map(|l| format!("[{},{},{}]", json_str(&l.name), json_str(&l.ty.name()),
            json_str(match l.kind { LocalKind::Param => "parameter", LocalKind::Var if l.mutable => "can change", LocalKind::Var => "doesn’t change", LocalKind::LoopVar => "each one in turn", LocalKind::Pattern => "from the pattern", LocalKind::Caught => "the error" }))).collect();
        let ret = match &f.errs { Some(e) => format!("{} fails {}", f.ret.name(), e.iter().map(|t| t.name()).collect::<Vec<_>>().join(" | ")), None => f.ret.name() };
        hints.push(format!("{{\"name\":{},\"line\":{},\"gives\":{},\"locals\":[{}]}}", json_str(&decl.name), f.line, json_str(&ret), locals.join(",")));
    }
    let mut ran = String::new();
    if execute {
        let mut r = Run::new(&p);
        let end = |r: &Run, e: Flow, name: &str| match e { Flow::Panic(m) => format!("\"panic\":{},\"line\":{}", json_str(&short(m, MESSAGE)), r.line), Flow::Stop(m) => format!("\"stop\":{}", json_str(&m)),
            Flow::Raise(v) => { let mut t = String::new(); r.show(&v, None, false, &mut t);
                if let Some(n) = hidden(&p, name, &v) { t = format!("a value of type {n}, which can't be shown"); } format!("\"panic\":{},\"line\":{}", json_str(&short(t, MESSAGE)), r.line) } _ => "\"stop\":\"this program\"".into() };
        let main = r.call(p.main, Vec::new());
        let text = std::mem::take(&mut r.out);
        let how = match main { Ok(_) => "\"done\":true".to_string(), Err(e) => end(&r, e, &p.fns[p.main].name) };
        let mut tests = Vec::new();
        for (i, f) in p.fns.iter().enumerate() {
            let Some(n) = testing::test_index(&f.name) else { continue };
            // A property prints its input when one is replayed, as `fastc test` does.
            let once = |only: Option<i64>| { let mut t = Run::new(&p); t.gen_.seed = SEED; t.gen_.only = only; let e = t.call(i, Vec::new()); (t, e) };
            let (t, e) = once(None);
            let mut input = String::new();
            if let (Err(Flow::Panic(_) | Flow::Raise(_)), Some(at)) = (&e, t.gen_.started) {
                let (again, e) = once(Some(at));
                if let (Err(Flow::Panic(_) | Flow::Raise(_)), Some(a)) = (e, again.err.lines().find_map(|l| l.strip_prefix("input: "))) { input = format!(",\"input\":{},\"after\":{}", json_str(&short(a.to_string(), MESSAGE)), at + 1); }
            }
            let how = match e { Ok(_) if t.gen_.started.is_some() => format!("\"done\":true,\"inputs\":{}", generate::INPUTS), Ok(_) => "\"done\":true".to_string(), Err(e) => end(&t, e, &f.name) + &input };
            tests.push((n, format!("{{\"name\":{},{how}}}", json_str(names.get(n).map_or("", |s| s)))));
        }
        tests.sort();
        ran = format!(",\"run\":{{\"out\":{},{how}}},\"tests\":[{}]", json_str(&text), tests.into_iter().map(|t| t.1).collect::<Vec<_>>().join(","));
    }
    format!("{{\"ok\":true,\"hints\":[{}],\"tidy\":{}{ran}}}", hints.join(","), json_str(&fastc_syntax::fmt::format(source)))
}

/// The type to name instead of an error with parts that must not be shown.
fn hidden(p: &fastc_check::hir::HProgram, function: &str, v: &run::V) -> Option<String> {
    let run::V::R(id, ..) = v else { return Some("the error".into()) };
    let names = p.unshown_errors.get(function)?;
    let own = &p.types[*id].name;
    names.iter().flatten().find(|n| *n == own).cloned()
}

/// The page has no database engine, and no project that could name one.
#[cfg(target_arch = "wasm32")]
mod absent {
    macro_rules! absent { ($($n:ident)*) => { $(#[unsafe(no_mangle)] extern "C" fn $n() -> ! { panic!("no database here") })* } }
    absent!(fastc_schema_arm fastc_schema_close fastc_schema_open fastc_schema_stopped sqlite3_bind_text sqlite3_column_int64
        sqlite3_column_text sqlite3_column_type sqlite3_errmsg sqlite3_exec sqlite3_finalize sqlite3_free sqlite3_prepare_v3 sqlite3_step
        sqlite3_table_column_metadata sqlite3_column_count sqlite3_column_name sqlite3_column_table_name sqlite3_column_origin_name
        sqlite3_column_decltype sqlite3_bind_parameter_count sqlite3_stmt_readonly sqlite3_error_offset sqlite3_extended_errcode
        sqlite3_libversion sqlite3_libversion_number);
}

#[unsafe(no_mangle)]
pub extern "C" fn room(n: usize) -> *mut u8 { let mut v = Vec::<u8>::with_capacity(n); let p = v.as_mut_ptr(); std::mem::forget(v); p }
/// # Safety
/// `p` is `room(n)`, filled with `n` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn answer(p: *mut u8, n: usize, execute: u32) -> u64 {
    let v = unsafe { Vec::from_raw_parts(p, n, n) };
    let t = play(&String::from_utf8_lossy(&v), execute != 0).into_bytes().into_boxed_slice();
    let n = t.len() as u64;
    (Box::into_raw(t) as *mut u8 as u64) << 32 | n
}
/// # Safety
/// `p` and `n` are what `answer` gave.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn done(p: *mut u8, n: usize) { drop(unsafe { Vec::from_raw_parts(p, n, n) }); }

#[cfg(test)]
mod long {
    /// A small program must not make a page too large to show.
    #[test]
    fn doubling_ends_early() {
        for body in ["t = \"{t}{t}\"", "t = t.replace(\"b\", \"bb\")", "t = [t, t].join(\"\")", "t = t.repeat(2)", "l.append(l.copy())"] {
            let r = super::play(&format!("fn main() {{\n    mut t = \"ab\"\n    mut l = [1]\n    for _ in 0..4000 {{\n        {body}\n    }}\n    t = \"{{t}}\"\n    l.push(1)\n    print(l.count(), t.byte_count())\n}}\n"), true);
            assert!(r.contains("\"stop\":") && r.len() < 10_000, "{body}: {}", &r[..r.len().min(400)]);
        }
        for (last, most) in [("print(\"x\".repeat(1_000_000))", 300_000), ("panic(\"x\".repeat(1_000_000))", 10_000)] {
            let r = super::play(&format!("fn main() {{\n    {last}\n}}\n"), true);
            assert!(r.contains("\"ok\":true") && r.len() < most, "{last}: {}", r.len());
        }
    }
}
