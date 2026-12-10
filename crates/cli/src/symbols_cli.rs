//! Read-only semantic projection from checked HIR, not source heuristics.
use fastc_check::hir::{HProgram, Ty};

fn quote(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if c.is_control() => {
                use std::fmt::Write;
                write!(out, "\\u{:04x}", c as u32).unwrap();
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn fields<'a>(items: impl Iterator<Item = (&'a str, &'a Ty)>) -> String {
    items.map(|(name, ty)| format!("{{\"name\":{},\"type\":{}}}", quote(name), quote(&ty.name())))
        .collect::<Vec<_>>().join(",")
}

fn projection(p: &HProgram) -> String {
    let functions = p.fns.iter().filter(|f| f.instance == 0).map(|f| {
        let params = fields(f.params.iter().map(|&i| (f.locals[i].name.as_str(), &f.locals[i].ty)));
        let errors = f.errs.as_ref().map_or_else(|| "null".into(), |es| format!("[{}]", es.iter().map(|e| quote(&e.name())).collect::<Vec<_>>().join(",")));
        format!("{{\"name\":{},\"line\":{},\"parameters\":[{}],\"return\":{},\"errors\":{}}}", quote(&f.name), f.line, params, quote(&f.ret.name()), errors)
    }).collect::<Vec<_>>().join(",");
    let types = p.types.iter().map(|t| {
        let variants = t.variants.iter().map(|v| format!("{{\"name\":{},\"fields\":[{}]}}", quote(&v.name), fields(v.fields.iter().map(|(n,t)| (n.as_str(),t))))).collect::<Vec<_>>().join(",");
        format!("{{\"name\":{},\"sum\":{},\"variants\":[{}]}}", quote(&t.name), t.sum, variants)
    }).collect::<Vec<_>>().join(",");
    format!("{{\"schema\":\"fastc.symbols.v1\",\"functions\":[{functions}],\"types\":[{types}]}}")
}

pub fn run(args: &[String]) -> i32 {
    let [file, flag] = args else { eprintln!("usage: fastc symbols <file> --json"); return 2; };
    if flag != "--json" || file.starts_with('-') { eprintln!("usage: fastc symbols <file> --json"); return 2; }
    let (path, src) = match super::read_source(file) { Ok(x) => x, Err(_) => return 3 };
    let parsed = fastc_syntax::parser::parse_module(&src);
    if super::has_modules(&parsed) { eprintln!("error: symbols currently supports standalone files only"); return 2; }
    let sf = fastc_syntax::SourceFile::new(path, src);
    match super::check_parsed(&sf, parsed) {
        Ok(p) => { println!("{}", projection(&p)); 0 }
        Err(d) => { super::report(&sf, &d); 1 }
    }
}

#[test]
fn symbols_project_checked_types() {
    let src = "type Expense(amount: int)\nfn twice(x: int) -> int = x * 2\nfn main() { print(twice(2)) }\n";
    let sf = fastc_syntax::SourceFile::new("test.fc", src);
    let p = super::check_parsed(&sf, fastc_syntax::parser::parse_module(src)).unwrap_or_else(|_| panic!("fixture must check"));
    let out = projection(&p);
    assert!(out.contains("\"name\":\"twice\""));
    assert!(out.contains("\"parameters\":[{\"name\":\"x\",\"type\":\"int\"}]"));
    assert!(out.contains("\"name\":\"Expense\""));
    assert!(out.contains("\"name\":\"amount\",\"type\":\"int\""));
}
