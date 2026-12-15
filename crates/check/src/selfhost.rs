//! Canonical text of the checker's state, for the self-hosted checker's
//! parity dumps (ADR 0097). Not a public API: the self-hosting examples
//! are its only callers, and its output changes with each sub-slice.

use super::*;

/// A type as the dumps print it: structural, by type number, so that a
/// port storing types differently prints the same text for the same type.
fn ty(t: &Ty) -> String {
    let list = |ts: &[Ty]| ts.iter().map(ty).collect::<Vec<_>>().join(",");
    match t {
        Ty::Int => "int".into(),
        Ty::Fixed(f) => f.name().into(),
        Ty::Float => "float".into(),
        Ty::Bool => "bool".into(),
        Ty::Str => "str".into(),
        Ty::Unit => "unit".into(),
        Ty::Array(t) => format!("[{}]", ty(t)),
        Ty::Map(k, v) => format!("{{{}:{}}}", ty(k), ty(v)),
        Ty::Record(r) => format!("R{}{}<{}>", r.id, if r.drop { "d" } else { "" }, list(&r.args)),
        Ty::Sum(r) => format!("S{}{}<{}>", r.id, if r.drop { "d" } else { "" }, list(&r.args)),
        Ty::Opt(t) => format!("{}?", ty(t)),
        Ty::Tuple(ts) => format!("({})", list(ts)),
        Ty::Errs(ts) => format!("errs({})", list(ts)),
        Ty::Fail(ok, es) => format!("fail({};{})", ty(ok), list(es)),
        Ty::Handle(r) => format!("H{}", r.id),
        Ty::Block(t) => format!("block[{}]", ty(t)),
        Ty::Fn(ps, r) => format!("fn({})->{}", list(ps), ty(r)),
        Ty::Param(p) => param(p),
        Ty::Error => "!".into(),
    }
}

fn param(p: &TyParam) -> String {
    let ifaces = p.ifaces.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(",");
    format!("${}{}:{}:{}", p.index, p.name, p.bounds, ifaces)
}

fn esc(s: &str) -> String {
    s.replace('\\', "\\\\").replace('\n', "\\n")
}

/// SH4a: the type table, each signature, the overload groups and the
/// diagnostics of collecting one file's declarations, in the order the
/// checker reports them (sorted by start, stably).
pub fn declarations(prog: &ast::Program, file: &SourceFile) -> String {
    let files = [file];
    let c = collected(prog, &files);
    let mut out = String::new();
    for (id, t) in c.types.iter().enumerate() {
        let kind = if c.type_iface.get(id).copied().unwrap_or(false) { "interface" } else if t.sum { "sum" } else { "record" };
        let generics = c.type_generics.get(id).map(|g| g.iter().map(param).collect::<Vec<_>>().join(" ")).unwrap_or_default();
        out.push_str(&format!("type {id} {} {kind} drop={} template={} [{generics}]\n", t.name, t.drop, t.template));
        for v in &t.variants {
            out.push_str(&format!("  variant {}\n", v.name));
            for (n, f) in &v.fields {
                out.push_str(&format!("    field {n} {}\n", ty(f)));
            }
        }
    }
    for (i, s) in c.sigs.iter().enumerate() {
        let params = s.params.iter().zip(&s.muts)
            .map(|((n, t), &m)| format!("{}{n}:{}", if m { "mut " } else { "" }, ty(t))).collect::<Vec<_>>().join(", ");
        let errs = match &s.errs {
            None => "-".to_string(),
            Some(es) => format!("[{}]", es.iter().map(ty).collect::<Vec<_>>().join(",")),
        };
        let generics = s.generics.iter().map(param).collect::<Vec<_>>().join(" ");
        out.push_str(&format!("fn {i} {} ({params}) -> {} fails {errs}{} [{generics}]\n",
            prog.fns[i].name, ty(&s.ret), if s.infer { " inferred" } else { "" }));
    }
    let mut groups: Vec<&Vec<usize>> = c.overloads.values().collect();
    groups.sort();
    for g in groups {
        out.push_str(&format!("overload {}\n", g.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(",")));
    }
    let mut diags = c.diags.clone();
    diags.sort_by_key(|d| d.span.start);
    for d in &diags {
        out.push_str(&format!("diag {} {} {} | {}\n", d.span.start, d.span.end, esc(&d.message), esc(d.help.as_deref().unwrap_or(""))));
    }
    out
}
