//! Route tables are static (ADR 0057, section 4): every route in a table
//! is known when compiled, so the same method and path routed twice, or
//! two patterns matching the same paths, are errors where the table is
//! made, even across modules.

use std::collections::{HashMap, HashSet};

use super::*;
use crate::builtins::{Known, KnownType};

/// A route as a table holds it: its method and segments, the call that
/// made it, and the security schemes guards in front of it ask for.
#[derive(Clone)]
pub(crate) struct Entry {
    pub method: String,
    pub segments: Vec<String>,
    pub site: FnSite,
    pub security: Vec<String>,
}

/// Each function's body as a table, when it is one.
pub(crate) type Tables = HashMap<usize, Option<Vec<Entry>>>;

impl Checker<'_> {
    /// Checks every table the program makes, each clash reported once
    /// however many tables hold it.
    pub(crate) fn check_route_tables(&mut self, fns: &[HFn]) {
        if self.known_type(KnownType::Route).is_none() {
            return;
        }
        let mut known = Tables::new();
        let mut reported = HashSet::new();
        for f in fns {
            let lets = lets_of(&f.body);
            let mut tables = Vec::new();
            crate::visit::by_ref::walk_block(&f.body, &mut |node| {
                if let crate::visit::by_ref::Node::Expr(e) = node {
                    if self.is_table(&e.ty) {
                        tables.push(e.clone());
                    }
                }
            });
            for t in tables {
                if let Some(entries) = self.table_of(fns, &lets, &t, &mut known) {
                    self.report_clashes(&entries, &mut reported);
                }
            }
        }
    }

    pub(crate) fn is_table(&self, t: &Ty) -> bool {
        matches!(t, Ty::Array(e) if self.route_ty(e))
    }

    fn route_ty(&self, t: &Ty) -> bool {
        self.is_known_type(t, KnownType::Route)
    }

    /// The function a call runs: a generic function's copy is its template.
    pub(crate) fn callee(&self, idx: usize) -> usize {
        match self.instances.keys.get(idx.wrapping_sub(self.sigs.len())) {
            Some((generic::Target::Fn(t), _)) => *t,
            _ => idx,
        }
    }

    /// The routes table expression `e` holds, its locals bound by `lets`. None when
    /// it isn't one.
    pub(crate) fn table_of(&self, fns: &[HFn], lets: &HashMap<LocalId, HExpr>, e: &HExpr, known: &mut Tables) -> Option<Vec<Entry>> {
        match &e.kind {
            HExprKind::Array(items) => {
                let mut all = Vec::new();
                for item in items {
                    all.extend(self.table_of(fns, lets, item, known)?);
                }
                Some(all)
            }
            HExprKind::Local(id) => self.table_of(fns, lets, lets.get(id)?, known),
            HExprKind::Inline { body, .. } => self.table_of(fns, lets, body, known),
            HExprKind::Call(idx, args) => {
                let target = self.callee(*idx);
                if self.is_known(target, Known::RouteValue) || self.is_known(target, Known::RouteUnit) {
                    let (HExprKind::MakeFn(_, site), HExprKind::Str(method), HExprKind::Str(pattern)) =
                        (&args.first()?.kind, &args.get(1)?.kind, &args.get(2)?.kind) else { return None };
                    return Some(vec![Entry { method: method.clone(), segments: segments(pattern), site: *site, security: Vec::new() }]);
                }
                if self.is_known(target, Known::Mount) {
                    let HExprKind::Str(prefix) = &args.get(1)?.kind else { return None };
                    let mut entries = self.table_of(fns, lets, args.first()?, known)?;
                    for entry in &mut entries {
                        let mut segs = segments(prefix);
                        segs.append(&mut entry.segments);
                        entry.segments = segs;
                    }
                    return Some(entries);
                }
                // A guard checked where it's used: the schemes it reads are
                // its fifth argument, written by the compiler.
                if self.is_known(target, Known::RouteThrough) {
                    let HExprKind::Str(security) = &args.get(4)?.kind else { return None };
                    let mut entries = self.table_of(fns, lets, args.first()?, known)?;
                    for entry in &mut entries {
                        let mut both: Vec<String> = security.split(',').filter(|s| !s.is_empty()).map(str::to_string).collect();
                        both.append(&mut entry.security);
                        entry.security = both;
                    }
                    return Some(entries);
                }
                if self.is_known(target, Known::Through) || self.is_known(target, Known::Flatten) {
                    return self.table_of(fns, lets, args.first()?, known);
                }
                self.function_table(fns, target, known)
            }
            _ => None,
        }
    }

    /// Function `g`'s body as a table: one returning a table expression.
    fn function_table(&self, fns: &[HFn], g: usize, known: &mut Tables) -> Option<Vec<Entry>> {
        if let Some(found) = known.get(&g) {
            return found.clone();
        }
        known.insert(g, None);
        let body = fns.get(g)?;
        let found = match body.body.stmts.as_slice() {
            [.., HStmt { kind: HStmtKind::Return(Some(e)) | HStmtKind::Expr(e), .. }] if self.is_table(&e.ty) =>
                self.table_of(fns, &lets_of(&body.body), e, known),
            _ => None,
        };
        known.insert(g, found.clone());
        found
    }

    /// The same method and path twice, or two patterns matching the same
    /// paths, in one table.
    fn report_clashes(&mut self, entries: &[Entry], reported: &mut HashSet<(usize, u32, usize, u32)>) {
        for (j, b) in entries.iter().enumerate() {
            for a in &entries[..j] {
                let key = (a.site.module, a.site.span.start, b.site.module, b.site.span.start);
                if a.method != b.method || !same_paths(&a.segments, &b.segments) || !reported.insert(key) {
                    continue;
                }
                let first = self.site_text(a.site);
                let (pa, pb) = (path_text(&a.segments), path_text(&b.segments));
                let msg = if pa == pb { format!("`{} {pb}` is routed twice", b.method) } else { format!("`{} {pa}` and `{} {pb}` match the same paths", a.method, b.method) };
                let module = std::mem::replace(&mut self.current_module, b.site.module);
                let files = [a, b].iter().any(|e| e.segments.last().is_some_and(|x| x == "*"));
                let fix = if files { "move the files or the route to another prefix" } else { "keep one, or tell them apart with a literal segment" };
                self.err(b.site.span, msg, format!("the first is at {first}: {fix}"));
                self.current_module = module;
            }
        }
    }

    /// `api.fc:4`: where a route was made.
    /// The file is named from the entry module's folder.
    pub(crate) fn site_text(&self, site: FnSite) -> String {
        let file = &self.files[site.module];
        let path = std::path::Path::new(&file.path);
        let shown = std::path::Path::new(&self.files[0].path).parent()
            .and_then(|dir| path.strip_prefix(dir).ok()).unwrap_or(path);
        format!("{}:{}", shown.display(), file.line_of(site.span.start))
    }
}

fn segments(pattern: &str) -> Vec<String> {
    pattern.split('/').filter(|s| !s.is_empty()).map(str::to_string).collect()
}

fn path_text(segments: &[String]) -> String {
    format!("/{}", segments.iter().map(|x| if x == "*" { "…" } else { x }).collect::<Vec<_>>().join("/"))
}

/// Whether two patterns match the same paths: each segment the same
/// literal, or a parameter in both. `files`' `*` takes one segment or
/// more, so routes under its prefix clash with it.
fn same_paths(a: &[String], b: &[String]) -> bool {
    let fits = |x: &String, y: &String| x == y || (x.starts_with('{') && y.starts_with('{'));
    let rest = |s: &[String]| s.last().is_some_and(|x| x == "*");
    match (rest(a), rest(b)) {
        (false, false) => a.len() == b.len() && a.iter().zip(b).all(|(x, y)| fits(x, y)),
        (true, true) => a.iter().zip(b).take(a.len().min(b.len()) - 1).all(|(x, y)| fits(x, y)),
        (true, false) => b.len() >= a.len() && a[..a.len() - 1].iter().zip(b).all(|(x, y)| fits(x, y)),
        (false, true) => same_paths(b, a),
    }
}

/// Each local's value where a `let` binds it, for following a table
/// through a name.
pub(crate) fn lets_of(body: &HBlock) -> HashMap<LocalId, HExpr> {
    body.stmts.iter().filter_map(|s| match &s.kind {
        HStmtKind::Let { local, value } => Some((*local, value.clone())),
        _ => None,
    }).collect()
}
