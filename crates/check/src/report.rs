//! What the report of an error leaving `main` or a test writes for each
//! error it can be (language spec, "Errors"): the value, as `assert …
//! fails` writes it, or the name of a type that can't be shown.

use std::collections::HashMap;

use crate::hir::HFn;
use crate::Checker;

impl Checker<'_> {
    /// For each function in `roots` (index, module) that can fail, each
    /// of its errors' type names where the report names it, `None` where
    /// it writes the value out; by the function's name, which the C
    /// backend looks it up by. Functions whose errors are all written out
    /// are left out.
    pub(crate) fn unshown_errors(&mut self, fns: &[HFn], roots: impl IntoIterator<Item = (usize, usize)>) -> HashMap<String, Vec<Option<String>>> {
        let here = self.current_module;
        let mut found = HashMap::new();
        for (index, module) in roots {
            let Some(errs) = fns.get(index).and_then(|f| f.errs.as_ref()) else { continue };
            self.current_module = module;
            let names: Vec<Option<String>> = errs.iter().map(|t| self.unshown(t).then(|| t.name())).collect();
            if names.iter().any(Option::is_some) {
                found.insert(fns[index].name.clone(), names);
            }
        }
        self.current_module = here;
        found
    }
}
