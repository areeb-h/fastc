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

    /// A formatting buffer being filled: dropped if the statement leaves
    /// early, as when a hole's `?` fails, until `unpend_buf` hands it on.
    /// Its entry is the buffer's name with type `Unit`, which `release`
    /// turns into `fc_buf_drop`.
    pub(crate) fn pend_buf(&mut self, b: &str) {
        self.pend(b, &Ty::Unit);
    }

    pub(crate) fn unpend_buf(&mut self, b: &str) {
        let frame = self.frames.last_mut().unwrap();
        let i = frame.iter().rposition(|(c, t)| c == b && *t == Ty::Unit).expect("the buffer is pending");
        frame.remove(i);
    }

    /// An owned C value for `v`: moves an owned temporary, retains a borrowed one.
    /// For a loop over `arr` that may read it without a snapshot (ADR 0067,
    /// O2), the name of the binding it reads from.
    pub(crate) fn borrows_array(&self, s: &HStmt, arr: &HExpr) -> Option<String> {
        let root = fastc_check::ownership::root_binding(arr)?;
        // A std.par worker changes no array and the caller is blocked in
        // the call, so nothing writes what it reads (ADR 0117 section 4);
        // a snapshot's retain would write a count other threads read.
        let allowed = self.in_worker || match self.ownership_borrow {
            FactUse::Off => false,
            FactUse::Proven => self.proofs.loops.contains(&(s as *const HStmt as usize)),
            FactUse::Unproven => true,
        };
        allowed.then(|| self.source_name(root))
    }

    /// The local's name in the source: C names are `name_id` (`local_name`).
    pub(crate) fn source_name(&self, id: LocalId) -> String {
        self.names[id].rsplit_once('_').map_or(self.names[id].as_str(), |(n, _)| n).to_string()
    }

    /// A read of a local. A local that may be moved is checked first, in
    /// debug builds, so a read after its move panics (ADR 0067, O3).
    pub(crate) fn read_local(&self, id: LocalId) -> String {
        self.read_checked(id, |_| true)
    }

    /// The local, to read its field `i` alone.
    pub(crate) fn read_part(&self, id: LocalId, i: usize) -> String {
        self.read_checked(id, |part| part == i)
    }

    /// The local, checked in a debug build not to be moved, nor any of its
    /// fields that `reads` says are read.
    fn read_checked(&self, id: LocalId, reads: impl Fn(usize) -> bool) -> String {
        let n = &self.names[id];
        let flags: Vec<String> = self.moved.contains(&id).then(|| format!("{n}_mv")).into_iter()
            .chain(self.moved_parts.iter().filter(|&&(l, i)| l == id && reads(i)).map(|&(l, i)| self.part_flag(l, i))).collect();
        if flags.is_empty() {
            return n.clone();
        }
        format!("FC_LIVE({n}, {}, {})", flags.join(" || "), c_str(&self.source_name(id)))
    }

    /// The debug build's flag that field `i` of the local is moved (O8).
    pub(crate) fn part_flag(&self, id: LocalId, i: usize) -> String {
        format!("{}_f{i}_mv", self.names[id])
    }

    pub(crate) fn clear_flags(&mut self, flags: Vec<String>) {
        if flags.is_empty() {
            return;
        }
        self.line("#ifdef FC_DEBUG");
        for flag in flags {
            self.line(format!("{flag} = false;"));
        }
        self.line("#endif");
    }

    /// Notes a read of field `i` of a local that is a move, for `take`.
    pub(crate) fn note_part_move(&mut self, e: &HExpr, id: LocalId, i: usize, c: &str) {
        if self.moved_parts.contains(&(id, i)) && self.proofs.moves.contains(&(e as *const HExpr as usize)) {
            self.pending_moves.insert(c.to_string(), (id, Some(i)));
        }
    }

    /// Notes a read that is a move, for `take` to consume.
    pub(crate) fn note_move(&mut self, e: &HExpr, id: LocalId, c: &str) {
        let proven = match self.ownership_move {
            FactUse::Off => false,
            FactUse::Proven => self.moved.contains(&id) && self.proofs.moves.contains(&(e as *const HExpr as usize)),
            FactUse::Unproven => self.moved.contains(&id),
        };
        if proven {
            self.pending_moves.insert(c.to_string(), (id, None));
        }
    }

    /// Whether `f` owns its `i`th parameter (O7): its callers hand over a
    /// count and it releases it. A resumable function's frame borrows its
    /// parameters, as a task takes its own count when it parks.
    pub(crate) fn owns_param(&self, f: &HFn, i: usize) -> bool {
        let Some(idx) = self.fn_number(f) else { return false };
        self.owns_param_of(idx, i)
    }

    pub(crate) fn owns_param_of(&self, idx: usize, i: usize) -> bool {
        !self.resumable.get(idx).copied().unwrap_or(false)
            && self.proofs.owned.get(idx).is_some_and(|o| o.get(i).copied().unwrap_or(false))
    }

    /// `f`'s number, when it is one of the program's functions as they are.
    fn fn_number(&self, f: &HFn) -> Option<usize> {
        let (first, at) = (self.prog.fns.as_ptr() as usize, f as *const HFn as usize);
        let i = at.checked_sub(first)? / std::mem::size_of::<HFn>();
        self.prog.fns.get(i).filter(|g| std::ptr::eq(*g, f)).map(|_| i)
    }

    /// The local's count, handed over, and the local cleared.
    pub(crate) fn move_local(&self, (id, part): Moved, t: &Ty) -> String {
        let take = match t {
            Ty::Str => "fc_str_moved",
            Ty::Array(_) => "fc_arr_moved",
            Ty::Map(..) => "fc_map_moved",
            _ => "FC_VALUE_MOVED",
        };
        let n = &self.names[id];
        let Some(i) = part else { return format!("FC_MOVE({take}, {n}, {n}_mv, {})", c_str(&self.source_name(id))) };
        let (member, _) = self.member(&self.local_tys[id], 0, i);
        format!("FC_MOVE({take}, {n}.{member}, {}, {})", self.part_flag(id, i), c_str(&self.source_name(id)))
    }

    pub(crate) fn take(&mut self, v: V, t: &Ty) -> String {
        if !t.needs_drop() {
            return v.c;
        }
        if !v.owned {
            if let Some(moved) = self.pending_moves.remove(&v.c) {
                return self.move_local(moved, t);
            }
        }
        if v.owned {
            let secret = self.is_secret(t);
            for frame in self.frames.iter_mut().rev() {
                if let Some(i) = frame.iter().position(|(c, ty)| *c == v.c && *ty != Ty::Error) {
                    let (c, _) = frame.remove(i);
                    if secret {
                        frame.push((c, Ty::Error));
                    }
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
            lines.extend(self.leaves(i));
        }
        if depth == 0 {
            for p in &self.secret_params {
                lines.push(format!("fc_wipe(&({p}), sizeof({p}));"));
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
        } else if self.is_secret(t) {
            self.pend(&n, &Ty::Error);
        }
        V { c: n, owned: owned && t.needs_drop() }
    }
}
