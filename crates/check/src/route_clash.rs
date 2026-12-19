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

/// What a table's locals are bound to where it's followed, and the work
/// following it may still do.
struct Scope<'a> {
    lets: &'a HashMap<LocalId, HExpr>,
    params: &'a HashMap<LocalId, Vec<Entry>>,
    budget: &'a Budget,
}

/// The most work following one table may do, counted in routes and path
/// segments made or copied: a table that names a local twice, mounts a
/// long prefix or is built by doubling is followed until then, not
/// without end.
const TABLE_WORK: usize = 1 << 20;
/// The most routes one table may hold to be checked for clashes, which
/// compares every pair.
const TABLE_ROUTES: usize = 4096;

/// Work done following a table, and the first route found, to say where
/// one that is too large is.
#[derive(Default)]
pub(crate) struct Budget {
    work: std::cell::Cell<usize>,
    over: std::cell::Cell<bool>,
    first: std::cell::Cell<Option<FnSite>>,
}

impl Budget {
    /// Counts the routes and segments of `entries`; None once over.
    fn charge(&self, entries: &[Entry]) -> Option<()> {
        let segments: usize = entries.iter().map(|e| e.segments.len() + e.security.len()).sum();
        let work = self.work.get().saturating_add(entries.len()).saturating_add(segments);
        self.work.set(work);
        if work > TABLE_WORK || entries.len() > TABLE_ROUTES {
            self.over.set(true);
            return None;
        }
        Some(())
    }
}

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
                let budget = Budget::default();
                if let Some(entries) = self.table_with(fns, &lets, &t, &mut known, &budget) {
                    self.report_clashes(&entries, &mut reported);
                } else if let (true, Some(site)) = (budget.over.get(), budget.first.get()) {
                    if reported.insert((site.module, site.span.start, usize::MAX, 0)) {
                        let module = std::mem::replace(&mut self.current_module, site.module);
                        self.err(site.span, format!("the route table holding this route is too large to check for clashes (more than {TABLE_ROUTES} routes, or routes copied too many times)"),
                            "build it from fewer routes, mounting each table fewer times");
                        self.current_module = module;
                    }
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
        self.table_with(fns, lets, e, known, &Budget::default())
    }

    /// `table_of`, counting its work in `budget`: None once it is spent.
    fn table_with(&self, fns: &[HFn], lets: &HashMap<LocalId, HExpr>, e: &HExpr, known: &mut Tables, budget: &Budget) -> Option<Vec<Entry>> {
        self.table_in(fns, &Scope { lets, params: &HashMap::new(), budget }, e, known, &mut Vec::new())
    }

    /// `table_of` where `scope` binds the locals: a `let`'s expression, or a
    /// table parameter's entries, from what the call passed; `calls` are
    /// the functions being followed with their table arguments, so a
    /// recursive one is given up on.
    fn table_in(&self, fns: &[HFn], scope: &Scope, e: &HExpr, known: &mut Tables, calls: &mut Vec<usize>) -> Option<Vec<Entry>> {
        if scope.budget.over.get() {
            return None;
        }
        let entries = self.table_step(fns, scope, e, known, calls)?;
        if let (None, Some(entry)) = (scope.budget.first.get(), entries.first()) {
            scope.budget.first.set(Some(entry.site));
        }
        scope.budget.charge(&entries)?;
        Some(entries)
    }

    /// One step of `table_in`, whose result it counts.
    fn table_step(&self, fns: &[HFn], scope: &Scope, e: &HExpr, known: &mut Tables, calls: &mut Vec<usize>) -> Option<Vec<Entry>> {
        match &e.kind {
            HExprKind::Array(items) => {
                let mut all = Vec::new();
                for item in items {
                    all.extend(self.table_in(fns, scope, item, known, calls)?);
                }
                Some(all)
            }
            HExprKind::Local(id) => match scope.params.get(id) {
                Some(entries) => Some(entries.clone()),
                None => self.table_in(fns, scope, scope.lets.get(id)?, known, calls),
            },
            HExprKind::Inline { body, .. } => self.table_in(fns, scope, body, known, calls),
            HExprKind::Call(idx, args) => {
                let target = self.callee(*idx);
                if self.is_known(target, Known::RouteValue) || self.is_known(target, Known::RouteUnit) {
                    let (HExprKind::MakeFn(_, site), HExprKind::Str(method), HExprKind::Str(pattern)) =
                        (&args.first()?.kind, &args.get(1)?.kind, &args.get(2)?.kind) else { return None };
                    return Some(vec![Entry { method: method.to_string(), segments: segments(pattern), site: *site, security: Vec::new() }]);
                }
                if self.is_known(target, Known::Mount) {
                    let HExprKind::Str(prefix) = &args.get(1)?.kind else { return None };
                    let mut entries = self.table_in(fns, scope, args.first()?, known, calls)?;
                    // Counted before the prefix is copied into each route.
                    let prefix_segments = segments(prefix);
                    let copies = prefix_segments.len().saturating_mul(entries.len());
                    let work = scope.budget.work.get().saturating_add(copies);
                    scope.budget.work.set(work);
                    if work > TABLE_WORK {
                        scope.budget.over.set(true);
                        return None;
                    }
                    for entry in &mut entries {
                        let mut segs = prefix_segments.clone();
                        segs.append(&mut entry.segments);
                        entry.segments = segs;
                    }
                    return Some(entries);
                }
                // A guard checked where it's used: the schemes it reads are
                // its fifth argument, written by the compiler.
                if self.is_known(target, Known::RouteThrough) {
                    let HExprKind::Str(security) = &args.get(4)?.kind else { return None };
                    let mut entries = self.table_in(fns, scope, args.first()?, known, calls)?;
                    for entry in &mut entries {
                        let mut both: Vec<String> = security.split(',').filter(|s| !s.is_empty()).map(str::to_string).collect();
                        both.append(&mut entry.security);
                        entry.security = both;
                    }
                    return Some(entries);
                }
                // These keep the routes, methods and paths as they are:
                // `same_origin` and `cors` change only how they're answered.
                if [Known::Through, Known::Flatten, Known::SameOrigin, Known::Cors].iter().any(|&k| self.is_known(target, k)) {
                    return self.table_in(fns, scope, args.first()?, known, calls);
                }
                self.function_table(fns, scope, target, args, known, calls)
            }
            _ => None,
        }
    }

    /// Function `g`'s body as a table: one returning a table expression.
    /// The tables a call passes it are followed into its parameters, so a
    /// function wrapping the routes it's given is followed too.
    fn function_table(&self, fns: &[HFn], scope: &Scope, g: usize, args: &[HExpr], known: &mut Tables, calls: &mut Vec<usize>) -> Option<Vec<Entry>> {
        let body = fns.get(g)?;
        let mut params = HashMap::new();
        for (i, a) in args.iter().enumerate() {
            if self.is_table(&a.ty) {
                params.insert(*body.params.get(i)?, self.table_in(fns, scope, a, known, calls)?);
            }
        }
        if params.is_empty() {
            if let Some(found) = known.get(&g) {
                return found.clone();
            }
            known.insert(g, None);
        } else if calls.contains(&g) {
            return None;
        }
        calls.push(g);
        let found = match body.body.stmts.as_slice() {
            [.., HStmt { kind: HStmtKind::Return(Some(e)) | HStmtKind::Expr(e), .. }] if self.is_table(&e.ty) =>
                self.table_in(fns, &Scope { lets: &lets_of(&body.body), params: &params, budget: scope.budget }, e, known, calls),
            _ => None,
        };
        calls.pop();
        if params.is_empty() {
            known.insert(g, found.clone());
        }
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
