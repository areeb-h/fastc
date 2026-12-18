//! Defaults for parameters and fields (ADR 0055). Each default becomes a
//! function of no arguments, in the module that declares it, so it is
//! resolved and checked there and can't read other parameters. Callers
//! that leave the argument out call it.

use crate::ast::{FnBody, FnDecl, Param, TypeBody, TypeDecl, TypeParam};

const PREFIX: &str = "__default_";

/// The hidden function for the default of parameter or field `index` of
/// `owner`: a function, a record, or a variant. `nth` tells apart the
/// functions of one module that share a name (ADR 0058), in the order
/// they're declared.
pub fn default_function(owner: &str, nth: usize, index: usize) -> String {
    if nth == 0 { format!("{PREFIX}{owner}__{index}") } else { format!("{PREFIX}{owner}__{nth}__{index}") }
}

/// For each function, how many before it in `names` share its name.
pub fn nth_of_name<'a>(names: impl Iterator<Item = &'a str>) -> Vec<usize> {
    let mut seen: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
    names.map(|n| {
        let k = seen.entry(n).or_insert(0);
        *k += 1;
        *k - 1
    }).collect()
}

pub fn is_default_function(name: &str) -> bool {
    name.starts_with(PREFIX)
}

pub(crate) fn functions(fns: &[FnDecl], types: &[TypeDecl]) -> Vec<FnDecl> {
    let mut out = Vec::new();
    for (f, nth) in fns.iter().zip(nth_of_name(fns.iter().map(|f| f.name.as_str()))) {
        // A generic function's defaults take its type parameters: a
        // call that leaves one out runs the default's copy for its own.
        add(&mut out, &f.name, nth, &f.params, &f.generics);
    }
    for t in types {
        // A generic type's defaults take its type parameters (ADR 0058).
        match &t.body {
            TypeBody::Record(fields) => add(&mut out, &t.name, 0, fields, &t.generics),
            TypeBody::Sum(variants) => variants.iter().for_each(|v| add(&mut out, &v.name, 0, &v.fields, &t.generics)),
            TypeBody::Interface(_) => {}
        }
    }
    out
}

fn add(out: &mut Vec<FnDecl>, owner: &str, nth: usize, params: &[Param], generics: &[TypeParam]) {
    for (i, p) in params.iter().enumerate() {
        let Some(value) = &p.default else { continue };
        out.push(FnDecl {
            generics: generics.to_vec(),
            synchronous: false,
            asynchronous: false,
            name: default_function(owner, nth, i),
            name_span: p.span,
            params: Vec::new(),
            ret: Some(p.ty.clone()),
            fails: None,
            body: FnBody::Expr(value.clone()),
            builtin: None,
            span: value.span,
        });
    }
}
