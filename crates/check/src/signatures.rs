//! The declared signatures of generic functions (ADR 0058), for tools:
//! once compiled, a generic function is its copies, one per set of type
//! arguments, and its own entry is empty.

use super::*;
use crate::hir::HGeneric;

impl Checker<'_> {
    /// Each generic function of `decls` (numbered as the checker numbers
    /// functions, each with its module) as declared: its type parameters,
    /// parameters, result and errors, with the types they name.
    pub(crate) fn hir_generics(&mut self, decls: &[(usize, &ast::FnDecl)]) -> Vec<HGeneric> {
        let saved = self.current_module;
        let mut out = Vec::new();
        for (index, &(module, decl)) in decls.iter().enumerate() {
            let Some(sig) = self.sigs.get(index) else { continue };
            if sig.generics.is_empty() {
                continue;
            }
            let (generics, ret, errs) = (sig.generics.clone(), sig.ret.clone(), sig.errs.clone());
            let params = sig.params.iter().zip(&decl.params)
                .map(|((name, ty), p)| (name.clone(), ty.clone(), p.borrow.is_some(), p.mutable.is_some()))
                .collect();
            self.current_module = module;
            let line = self.line(decl.name_span);
            out.push(HGeneric { index, name: decl.name.clone(), module, line, generics, params, ret, errs });
        }
        self.current_module = saved;
        out
    }
}
