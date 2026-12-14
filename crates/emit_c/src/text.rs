//! String methods (ADR 0010). Each call's C shape follows from its result
//! type: an optional fills out-parameters and returns whether it did, an
//! owned value is a new string or array, and the rest are plain values.

use super::*;

impl Gen<'_> {
    pub(crate) fn text(&mut self, op: TextOp, args: &[HExpr], ty: &Ty) -> V {
        let vals: Vec<String> = args.iter().map(|a| self.expr(a).c).collect();
        let (f, takes_loc) = op.c();
        let loc = if takes_loc { ", FC_LOC" } else { "" };
        let a = vals.join(", ");
        match ty {
            Ty::Fail(_, errs) => {
                let x = &vals[0];
                let (res, err) = (self.ctype(ty), self.ctype(&errs[0]));
                let bad = self.tmp();
                self.line(format!("int64_t {bad} = {f}((const unsigned char *)({x})->data, ({x})->len);"));
                let c = format!(
                    "{bad} < 0 ? ({res}){{ .tag = 0u, .u.ok = fc_str_new((const char *)({x})->data, ({x})->len) }} : ({res}){{ .tag = 1u, .u.err = ({err}){{ .{} = {bad} }} }}",
                    field_c("at")
                );
                self.materialize(ty, c, true)
            }
            Ty::Opt(inner) => {
                let t = self.tmp();
                self.line(format!("{} {t} = {};", self.ctype(ty), self.zero(ty)));
                let outs = match &**inner {
                    Ty::Tuple(ts) => (0..ts.len()).map(|i| format!("&{t}.v.f{i}")).collect::<Vec<_>>().join(", "),
                    _ => format!("&{t}.v"),
                };
                let fill = self.opt_fill(ty, &t, &format!("{f}({a}, {outs}{loc})"));
                self.line(fill);
                if ty.needs_drop() {
                    self.pend(&t, ty);
                }
                V { c: t, owned: ty.needs_drop() }
            }
            _ if ty.needs_drop() => self.materialize(ty, format!("{f}({a}{loc})"), true),
            _ => V::plain(format!("{f}({a}{loc})")),
        }
    }

    /// `for x in s.split(sep)` and the other piece methods: walks the
    /// string piece by piece instead of building the array. The string is
    /// held for the loop, so changing the variable inside doesn't change
    /// what the loop sees, as with arrays.
    pub(crate) fn for_pieces(&mut self, var: Option<LocalId>, op: TextOp, args: &[HExpr], body: &HBlock) {
        let next = op.next_piece().expect("a piece method");
        self.begin_frame();
        let mut held = Vec::new();
        for a in args {
            let v = self.expr(a);
            let o = self.take(v, &a.ty);
            let t = self.tmp();
            self.line(format!("FcStr *{t} = {o};"));
            held.push(t);
        }
        self.end_frame();
        let (at, piece) = (self.tmp(), self.tmp());
        self.line(format!("usize {at} = 0;"));
        self.line(format!("FcStr *{piece} = NULL;"));
        let mut scope: Vec<(String, Ty)> = held.iter().map(|t| (t.clone(), Ty::Str)).collect();
        scope.push((piece.clone(), Ty::Str));
        self.scopes.push(scope);
        let loc = if op.c().1 { ", FC_LOC" } else { "" };
        self.line(format!("while ({next}({}, &{at}, &{piece}{loc})) {{", held.join(", ")));
        if let Some(id) = var {
            let n = self.names[id].clone();
            self.line(format!("    FcStr *{n} = {piece};"));
        }
        self.block(body, true);
        self.line("}");
        let depth = self.scopes.len() - 1;
        self.release_scopes_from(depth);
        self.scopes.pop();
    }
}
