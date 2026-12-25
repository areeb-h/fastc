//! Regions (ADR 0067 O5): entering one installs its allocator, and every
//! path out of its scope leaves it after the scope's values are released.
//! `.copy()` allocates where the value it makes will live.
use super::*;
use fastc_check::visit::by_ref::{walk_block, Node};

pub(crate) struct ActiveRegion {
    /// The scope depth whose release leaves the region.
    pub depth: usize,
    pub var: String,
    /// Locals the region's body declares; any other it writes is older.
    pub inner: HashSet<LocalId>,
}

impl Gen<'_> {
    pub(crate) fn region(&mut self, name: &str, body: &HBlock) {
        let var = format!("region_{name}_{}", self.regions_entered);
        self.regions_entered += 1;
        let mut inner = HashSet::new();
        walk_block(body, &mut |n| match n {
            Node::Stmt(s) => match &s.kind {
                HStmtKind::Let { local, .. } | HStmtKind::IfLet { local, .. } => {
                    inner.insert(*local);
                }
                HStmtKind::ForRange { var: Some(v), .. } | HStmtKind::ForArray { var: Some(v), .. } => {
                    inner.insert(*v);
                }
                _ => {}
            },
            Node::Expr(_) => {}
        });
        self.line("{");
        self.indent += 1;
        self.line(format!("FcRegion {var};"));
        self.line(format!("fc_region_enter(&{var});"));
        self.indent -= 1;
        self.scopes.push(Vec::new());
        self.regions.push(ActiveRegion { depth: self.scopes.len() - 1, var, inner });
        self.indent += 1;
        for s in &body.stmts {
            self.stmt(s);
        }
        let depth = self.scopes.len() - 1;
        self.release_scopes_from(depth);
        self.indent -= 1;
        self.regions.pop();
        self.scopes.pop();
        self.line("}");
    }

    /// Leaving each region whose scope is `depth`.
    pub(crate) fn leaves(&self, depth: usize) -> Vec<String> {
        self.regions.iter().rev().filter(|r| r.depth == depth).map(|r| format!("fc_region_leave(&{});", r.var)).collect()
    }

    /// The allocator for a copy stored in `local`, or returned (None): the
    /// one outside the outermost region the binding is older than.
    pub(crate) fn copy_allocator(&self, local: Option<LocalId>) -> String {
        self.regions.iter().find(|r| local.is_none_or(|l| !r.inner.contains(&l)))
            .map_or_else(|| "fc_rt_al".to_string(), |r| format!("{}.parent", r.var))
    }

    pub(crate) fn copy_value(&mut self, value: &HExpr, ty: &Ty) -> V {
        let allocator = self.copy_into.take().unwrap_or_else(|| "fc_rt_al".to_string());
        let x = self.expr(value);
        if !ty.needs_drop() {
            return x;
        }
        let src = self.tmp();
        self.line(format!("{} {src} = {};", self.ctype(ty), x.c));
        let desc = self.desc(ty);
        let n = self.tmp();
        self.line(format!("{} {n};", self.ctype(ty)));
        self.line(format!("fc_val_copy({desc}, &{n}, &{src}, {allocator});"));
        if self.is_secret(ty) {
            self.line(format!("fc_wipe(&{src}, sizeof({src}));"));
        }
        self.pend(&n, ty);
        V { c: n, owned: true }
    }
}
