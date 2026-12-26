//! Fallible blocks (`HExprKind::Fallible`), what `transaction` blocks are
//! made of (ADR 0083 section 8): statements whose `?` and `fail` end the
//! block instead of the function. The block's result is a `T fails E`
//! result struct, as a call's is, so `?` and `catch` take it unchanged.
use super::*;

pub(crate) struct FailTarget {
    /// The block's own scope: on failure everything from it is released.
    depth: usize,
    /// Frames already open when the block began, which it leaves alone.
    frames: usize,
    errs: Vec<Ty>,
    ty: Ty,
    result: String,
    label: String,
    /// Whether anything jumps to `label`.
    used: bool,
}

impl Gen<'_> {
    pub(crate) fn fallible(&mut self, body: &HBlock, value: Option<&HExpr>, ty: &Ty) -> V {
        let Ty::Fail(ok, errs) = ty else { unreachable!("checker: a fallible block is `T fails E`") };
        let ok = (**ok).clone();
        let result = self.tmp();
        let label = format!("{result}_failed");
        let rt = self.ctype(ty);
        self.line(format!("{rt} {result};"));
        self.line("{");
        self.indent += 1;
        self.scopes.push(Vec::new());
        let depth = self.scopes.len() - 1;
        self.fail_targets.push(FailTarget {
            depth,
            frames: self.frames.len(),
            errs: errs.clone(),
            ty: ty.clone(),
            result: result.clone(),
            label: label.clone(),
            used: false,
        });
        for s in &body.stmts {
            self.stmt(s);
        }
        self.begin_frame();
        let kept = match value {
            Some(v) if ok != Ty::Unit => {
                let x = self.expr(v);
                let o = self.take(x, &ok);
                let t = self.tmp();
                self.line(format!("{} {t} = {o};", self.ctype(&ok)));
                Some(t)
            }
            Some(v) => {
                self.expr(v);
                None
            }
            None => None,
        };
        let top = self.frames.len() - 1;
        self.release_frames_from(top);
        self.frames.pop();
        self.release_scopes_from(depth);
        match kept {
            Some(t) => self.line(format!("{result} = ({rt}){{ .tag = 0u, .u.ok = {t} }};")),
            None => self.line(format!("{result} = ({rt}){{ .tag = 0u }};")),
        }
        self.scopes.pop();
        self.borrows.retain(|(d, _)| *d < depth);
        self.indent -= 1;
        self.line("}");
        let target = self.fail_targets.pop().expect("pushed above");
        if target.used {
            self.line(format!("{label}: ;"));
        }
        V::plain(result)
    }

    /// A `?` or `fail` inside the innermost fallible block: the error,
    /// an owned value of one of `from`, becomes the block's result after
    /// what the block made is released.
    pub(crate) fn fail_to_block(&mut self, err: &str, from: &[Ty], start: bool) {
        let (depth, frames, errs, ty, result, label) = {
            let t = self.fail_targets.last_mut().expect("inside a fallible block");
            t.used = true;
            (t.depth, t.frames, t.errs.clone(), t.ty.clone(), t.result.clone(), t.label.clone())
        };
        let e = self.held_err(err, from, &errs, frames);
        self.release_frames_from(frames);
        self.release_scopes_from(depth);
        self.line(if start { "fc_trace_start(FC_LOC);" } else { "fc_trace_push(FC_LOC);" });
        let rt = self.ctype(&ty);
        self.line(format!("{result} = ({rt}){{ .tag = 1u, .u.err = {e} }};"));
        self.line(format!("goto {label};"));
    }
}
