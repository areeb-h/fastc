//! Ownership: per-statement temporaries, per-scope locals, and moving
//! or retaining a value when it is stored.

use super::*;

impl Gen<'_> {
    pub(crate) fn begin_frame(&mut self) {
        self.frames.push(Vec::new());
    }

    pub(crate) fn end_frame(&mut self) {
        let frame = self.frames.pop().unwrap();
        for (c, t) in frame.iter().rev() {
            let r = self.release(t, c);
            self.line(r);
        }
    }

    pub(crate) fn pend(&mut self, c: &str, t: &Ty) {
        self.frames.last_mut().unwrap().push((c.to_string(), t.clone()));
    }

    /// An owned C value for `v`: moves an owned temporary, retains a borrowed one.
    /// For a loop over `arr` that may read it without a snapshot (ADR 0067,
    /// O2), the name of the binding it reads from.
    pub(crate) fn borrows_array(&self, s: &HStmt, arr: &HExpr) -> Option<String> {
        let root = fastc_check::ownership::root_binding(arr)?;
        let allowed = match self.ownership_borrow {
            Borrowing::Off => false,
            Borrowing::Proven => self.borrowable.contains(&(s as *const HStmt as usize)),
            Borrowing::Unproven => true,
        };
        // C names are `name_id` (`local_name`).
        allowed.then(|| self.names[root].rsplit_once('_').map_or(self.names[root].as_str(), |(n, _)| n).to_string())
    }

    pub(crate) fn take(&mut self, v: V, t: &Ty) -> String {
        if !t.needs_drop() {
            return v.c;
        }
        if v.owned {
            for frame in self.frames.iter_mut().rev() {
                if let Some(i) = frame.iter().position(|(c, _)| *c == v.c) {
                    frame.remove(i);
                    return v.c;
                }
            }
            unreachable!("owned temporary {} not found in any frame", v.c);
        }
        self.retain(t, &v.c)
    }

    pub(crate) fn release_scopes_from(&mut self, depth: usize) {
        let mut lines = Vec::new();
        for (i, scope) in self.scopes.iter().enumerate().skip(depth).rev() {
            for (c, t) in scope.iter().rev() {
                lines.push(self.release(t, c));
            }
            for (_, b) in self.borrows.iter().rev().filter(|(d, _)| *d == i) {
                lines.extend(["#ifdef FC_DEBUG".to_string(), format!("fc_borrow_end(&{b});"), "#endif".to_string()]);
            }
        }
        for l in lines {
            self.line(l);
        }
    }

    pub(crate) fn release_all_frames(&mut self) {
        self.release_frames_from(0);
    }

    pub(crate) fn release_frames_from(&mut self, depth: usize) {
        let mut lines = Vec::new();
        for frame in self.frames[depth..].iter().rev() {
            for (c, t) in frame.iter().rev() {
                lines.push(self.release(t, c));
            }
        }
        for l in lines {
            self.line(l);
        }
    }

    /// Run `f` with output captured; returns the code it emitted.
    pub(crate) fn capture<R>(&mut self, f: impl FnOnce(&mut Self) -> R) -> (String, R) {
        let saved = std::mem::take(&mut self.out);
        let r = f(self);
        let code = std::mem::replace(&mut self.out, saved);
        (code, r)
    }

    // ------------------------------------------------------------ functions

    pub(crate) fn materialize(&mut self, t: &Ty, c: String, owned: bool) -> V {
        let n = self.tmp();
        self.line(format!("{} {n} = {c};", self.ctype(t)));
        if owned && t.needs_drop() {
            self.pend(&n, t);
        }
        V { c: n, owned: owned && t.needs_drop() }
    }
}
