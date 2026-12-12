//! Defaults for parameters and fields (ADR 0055). Each default becomes a
//! function of no arguments, in the module that declares it, so it is
//! resolved and checked there and can't read other parameters. Callers
//! that leave the argument out call it.

use crate::ast::{FnBody, FnDecl, Param, TypeBody, TypeDecl, TypeParam};

const PREFIX: &str = "__default_";

/// The hidden function for the default of parameter or field `index` of
/// `owner`: a function, a record, or a variant.
pub fn default_function(owner: &str, index: usize) -> String {
    format!("{PREFIX}{owner}__{index}")
}

pub fn is_default_function(name: &str) -> bool {
    name.starts_with(PREFIX)
}

pub(crate) fn functions(fns: &[FnDecl], types: &[TypeDecl]) -> Vec<FnDecl> {
    let mut out = Vec::new();
    for f in fns {
        add(&mut out, &f.name, &f.params, &[]);
    }
    for t in types {
        // A generic type's defaults take its type parameters (ADR 0058).
        match &t.body {
            TypeBody::Record(fields) => add(&mut out, &t.name, fields, &t.generics),
            TypeBody::Sum(variants) => variants.iter().for_each(|v| add(&mut out, &v.name, &v.fields, &t.generics)),
        }
    }
    out
}

fn add(out: &mut Vec<FnDecl>, owner: &str, params: &[Param], generics: &[TypeParam]) {
    for (i, p) in params.iter().enumerate() {
        let Some(value) = &p.default else { continue };
        out.push(FnDecl {
            generics: generics.to_vec(),
            synchronous: false,
            asynchronous: false,
            name: default_function(owner, i),
            name_span: p.span,
            params: Vec::new(),
            ret: Some(p.ty.clone()),
            fails: None,
            body: FnBody::Expr(value.clone()),
            span: value.span,
        });
    }
}
