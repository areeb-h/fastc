//! `fastc explain layout` (ADR 0069, experimental): each record of a
//! file, in source order, with its fields' offsets and sizes and its
//! padding. Only a record with `layout(c)` or `layout(packed)` promises
//! its bytes; the others show the compiler's present choice.
use crate::symbols_cli::quote;
use fastc_check::hir::{HProgram, HType, RecordLayout, Ty};
use fastc_check::layout::{place_fields, scalar_size};
use fastc_syntax::ast::{Layout, TypeBody};
use std::fmt::Write;

const USAGE: &str = "usage: fastc explain layout <file.fc> [Type] [--json]";

pub(super) fn run(args: &[String]) -> i32 {
    let json = args.iter().any(|a| a == "--json");
    let rest: Vec<&String> = args.iter().filter(|a| *a != "--json").collect();
    let (file, only) = match rest.as_slice() {
        [file] => (file.as_str(), None),
        [file, name] if !name.starts_with('-') => (file.as_str(), Some(name.as_str())),
        _ => {
            eprintln!("{USAGE}");
            return 2;
        }
    };
    let (_, src, prog, _, _) = match super::checked(file) {
        Ok(x) => x,
        Err(code) => return code,
    };
    let (decls, _, _) = fastc_syntax::parser::parse_module(&src);
    let records: Vec<&HType> = decls.types.iter()
        .filter(|t| matches!(t.body, TypeBody::Record(_)) && t.generics.is_empty() && only.is_none_or(|n| n == t.name))
        .filter_map(|t| prog.types.iter().find(|h| h.name == t.name && !h.sum && !h.template))
        .collect();
    if let (Some(name), true) = (only, records.is_empty()) {
        eprintln!("error: `{name}` isn't a record declared in {file}");
        return 1;
    }
    let shown: Vec<Shown> = records.iter().map(|t| shown(&prog, t)).collect();
    print!("{}", if json { to_json(&shown) } else { to_text(&shown) });
    0
}

/// One record as reported.
struct Shown<'a> {
    name: &'a str,
    kind: Option<Layout>,
    /// Its bytes: its layout's, or for a record without one whose fields
    /// all have sizes, the compiler's present choice; none otherwise.
    bytes: Option<RecordLayout>,
    fields: Vec<(&'a str, String)>,
}

fn shown<'a>(prog: &HProgram, t: &'a HType) -> Shown<'a> {
    let fields = t.variants[0].fields.iter().map(|(n, ty)| (n.as_str(), type_name(prog, ty))).collect();
    let kind = t.layout.as_ref().map(|l| l.kind);
    let bytes = t.layout.clone().or_else(|| present(prog, t, 0));
    Shown { name: &t.name, kind, bytes, fields }
}

/// `t` as written: a generic type's copy with its type arguments, which
/// a compiled type's own name leaves out.
fn type_name(prog: &HProgram, t: &Ty) -> String {
    let name = |t: &Ty| type_name(prog, t);
    let names = |ts: &[Ty]| ts.iter().map(name).collect::<Vec<_>>().join(", ");
    match t {
        Ty::Array(x) => format!("[{}]", name(x)),
        Ty::Block(x) => format!("Block[{}]", name(x)),
        Ty::Opt(x) => format!("{}?", name(x)),
        Ty::Map(k, v) => format!("{{{}: {}}}", name(k), name(v)),
        Ty::Tuple(ts) => format!("({})", names(ts)),
        Ty::Record(r) | Ty::Sum(r) => match prog.types.get(r.id) {
            Some(h) if !h.args.is_empty() => format!("{}[{}]", r.name, names(&h.args)),
            _ => t.name(),
        },
        _ => t.name(),
    }
}

/// A record without a layout, as it is emitted today: declaration order
/// with C's padding, when every field has a size.
fn present(prog: &HProgram, t: &HType, depth: usize) -> Option<RecordLayout> {
    if depth > 64 {
        return None;
    }
    let mut sized = Vec::new();
    for (_, ty) in &t.variants.first()?.fields {
        sized.push(match ty {
            Ty::Record(r) => {
                let inner = &prog.types[r.id];
                let l = inner.layout.clone().or_else(|| present(prog, inner, depth + 1))?;
                (l.size, l.align)
            }
            t => {
                let s = scalar_size(t)?;
                (s, s)
            }
        });
    }
    Some(place_fields(Layout::C, &sized))
}

fn kind_text(kind: Option<Layout>) -> &'static str {
    match kind {
        Some(Layout::C) => "layout(c)",
        Some(Layout::Packed) => "layout(packed)",
        None => "compiler's choice (not a contract)",
    }
}

/// The rows of a record with bytes: each field, and each gap of padding,
/// as (name, type, offset, size).
fn rows<'a>(s: &'a Shown<'_>, l: &RecordLayout) -> Vec<(&'a str, &'a str, usize, usize)> {
    let mut out = Vec::new();
    let mut end = 0;
    for ((name, ty), &(offset, size)) in s.fields.iter().zip(&l.fields) {
        if offset > end {
            out.push(("padding", "", end, offset - end));
        }
        out.push((*name, ty.as_str(), offset, size));
        end = offset + size;
    }
    if l.size > end {
        out.push(("padding", "", end, l.size - end));
    }
    out
}

fn to_text(records: &[Shown<'_>]) -> String {
    let mut out = String::new();
    for s in records {
        let Some(l) = &s.bytes else {
            let _ = writeln!(out, "{}  {}", s.name, kind_text(s.kind));
            let w = s.fields.iter().map(|(n, _)| n.len()).max().unwrap_or(0);
            for (name, ty) in &s.fields {
                let _ = writeln!(out, "  {name:<w$}  {ty}");
            }
            continue;
        };
        let _ = writeln!(out, "{}  {}  size {}  align {}", s.name, kind_text(s.kind), l.size, l.align);
        let rows = rows(s, l);
        let wn = rows.iter().map(|r| r.0.len()).max().unwrap_or(0);
        let wt = rows.iter().map(|r| r.1.len()).max().unwrap_or(0);
        let wo = rows.iter().map(|r| r.2.to_string().len()).max().unwrap_or(0);
        for (name, ty, offset, size) in rows {
            let _ = writeln!(out, "  {name:<wn$}  {ty:<wt$}  offset {offset:<wo$}  size {size}");
        }
    }
    out
}

fn to_json(records: &[Shown<'_>]) -> String {
    let types: Vec<String> = records.iter().map(|s| {
        let layout = match s.kind {
            Some(Layout::C) => "\"c\"",
            Some(Layout::Packed) => "\"packed\"",
            None => "null",
        };
        let (size, align, fields) = match &s.bytes {
            Some(l) => {
                let fields: Vec<String> = s.fields.iter().zip(&l.fields)
                    .map(|((n, t), (o, z))| format!("{{\"name\":{},\"type\":{},\"offset\":{o},\"size\":{z}}}", quote(n), quote(t)))
                    .collect();
                (l.size.to_string(), l.align.to_string(), fields)
            }
            None => {
                let fields = s.fields.iter().map(|(n, t)| format!("{{\"name\":{},\"type\":{},\"offset\":null,\"size\":null}}", quote(n), quote(t))).collect();
                ("null".into(), "null".into(), fields)
            }
        };
        format!("{{\"name\":{},\"layout\":{layout},\"size\":{size},\"align\":{align},\"fields\":[{}]}}", quote(s.name), fields.join(","))
    }).collect();
    format!("{{\"schema\":\"fastc.layout.v1\",\"types\":[{}]}}\n", types.join(","))
}
