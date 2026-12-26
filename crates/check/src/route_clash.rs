//! Route tables are static (ADR 0057, section 4): every route in a table
//! is known when compiled, so the same method and path routed twice, or
//! two patterns matching the same paths, are errors where the table is
//! made, even across modules.

use std::cell::{Cell, RefCell};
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
    /// Behind an `allow` rule, which answers 403.
    pub ruled: bool,
}

/// Each function's body as a table, when it is one.
pub(crate) type Tables = HashMap<usize, Option<Vec<Entry>>>;

/// What a table's locals are bound to where it's followed, each `let`'s
/// table once followed, and the work following it may still do.
struct Scope<'a> {
    lets: &'a HashMap<LocalId, HExpr>,
    params: &'a HashMap<LocalId, Vec<Entry>>,
    followed: &'a RefCell<HashMap<LocalId, Option<Vec<Entry>>>>,
    budget: &'a Budget<'a>,
}

/// The most work following one table may do, counted in routes and path
/// segments made or copied and routes compared: a table that names a
/// local twice, mounts a long prefix or is built by doubling is followed
/// until then, not without end.
const TABLE_WORK: usize = 1 << 20;
/// The most work following every table of a program may do.
const PROGRAM_WORK: usize = 1 << 24;
/// The most routes one table may hold to be checked for clashes.
const TABLE_ROUTES: usize = 4096;
/// The most clashes reported in one table; the rest are counted.
const CLASHES_SHOWN: usize = 32;

/// Work done following a table, on top of the program's, and the first
/// route found, to say where one that is too large is.
pub(crate) struct Budget<'a> {
    total: &'a Cell<usize>,
    start: usize,
    over: Cell<bool>,
    first: Cell<Option<FnSite>>,
}

impl<'a> Budget<'a> {
    /// A table's budget, its work added to the program's `total`.
    pub(crate) fn new(total: &'a Cell<usize>) -> Self {
        Budget { total, start: total.get(), over: Cell::new(false), first: Cell::new(None) }
    }

    /// Counts `n` steps of work; None once the table's or the program's
    /// is spent.
    fn spend(&self, n: usize) -> Option<()> {
        let total = self.total.get().saturating_add(n);
        self.total.set(total);
        if total - self.start > TABLE_WORK || total > PROGRAM_WORK {
            self.over.set(true);
            return None;
        }
        Some(())
    }

    /// Counts the routes and segments of `entries`; None once over.
    fn charge(&self, entries: &[Entry]) -> Option<()> {
        if entries.len() > TABLE_ROUTES {
            self.over.set(true);
            return None;
        }
        let segments: usize = entries.iter().map(|e| e.segments.len() + e.security.len()).sum();
        self.spend(entries.len().saturating_add(segments))
    }

    fn program_over(&self) -> bool {
        self.total.get() > PROGRAM_WORK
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
        let total = Cell::new(0);
        for f in fns {
            let lets = lets_of(&f.body);
            let followed = RefCell::new(HashMap::new());
            let mut tables = Vec::new();
            crate::visit::by_ref::walk_block(&f.body, &mut |node| {
                if let crate::visit::by_ref::Node::Expr(e) = node {
                    if self.is_table(&e.ty) {
                        tables.push(e.clone());
                    }
                }
            });
            for t in tables {
                let budget = Budget::new(&total);
                let entries = self.table_with(fns, &lets, &t, &mut known, &budget, &followed);
                if let Some(entries) = entries {
                    if self.report_clashes(&entries, &mut reported, &budget).is_some() {
                        continue;
                    }
                }
                if !budget.over.get() {
                    continue;
                }
                // The program is refused: one error says so, and the
                // tables after it aren't followed.
                if let Some(site) = budget.first.get() {
                    let module = std::mem::replace(&mut self.current_module, site.module);
                    let msg = if budget.program_over() {
                        "the program's route tables are too large to check for clashes, by the table holding this route".to_string()
                    } else {
                        format!("the route table holding this route is too large to check for clashes (more than {TABLE_ROUTES} routes, or routes copied too many times)")
                    };
                    self.err(site.span, msg, "build it from fewer routes, mounting each table fewer times");
                    self.current_module = module;
                }
                return;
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
    /// Its work is added to `total`, the work of every table the caller
    /// follows: None once that is spent.
    pub(crate) fn table_of(&self, fns: &[HFn], lets: &HashMap<LocalId, HExpr>, e: &HExpr, known: &mut Tables, total: &Cell<usize>) -> Option<Vec<Entry>> {
        self.table_with(fns, lets, e, known, &Budget::new(total), &RefCell::new(HashMap::new()))
    }

    /// `table_of`, counting its work in `budget`, with the tables of
    /// `lets` already followed.
    fn table_with(&self, fns: &[HFn], lets: &HashMap<LocalId, HExpr>, e: &HExpr, known: &mut Tables, budget: &Budget, followed: &RefCell<HashMap<LocalId, Option<Vec<Entry>>>>) -> Option<Vec<Entry>> {
        self.table_in(fns, &Scope { lets, params: &HashMap::new(), followed, budget }, e, known, &mut Vec::new())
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
                None => {
                    let done = scope.followed.borrow().get(id).cloned();
                    if let Some(done) = done {
                        return done;
                    }
                    let found = self.table_in(fns, scope, scope.lets.get(id)?, known, calls);
                    scope.followed.borrow_mut().insert(*id, found.clone());
                    found
                }
            },
            HExprKind::Inline { body, .. } => self.table_in(fns, scope, body, known, calls),
            HExprKind::Call(idx, args) => {
                let target = self.callee(*idx);
                if self.is_known(target, Known::RouteValue) || self.is_known(target, Known::RouteUnit) {
                    let (HExprKind::MakeFn(_, site), HExprKind::Str(method), HExprKind::Str(pattern)) =
                        (&args.first()?.kind, &args.get(1)?.kind, &args.get(2)?.kind) else { return None };
                    return Some(vec![Entry { method: method.to_string(), segments: segments(pattern), site: *site, security: Vec::new(), ruled: false }]);
                }
                if self.is_known(target, Known::Mount) {
                    let HExprKind::Str(prefix) = &args.get(1)?.kind else { return None };
                    let mut entries = self.table_in(fns, scope, args.first()?, known, calls)?;
                    // Counted before the prefix is copied into each route.
                    let prefix_segments = segments(prefix);
                    scope.budget.spend(prefix_segments.len().saturating_mul(entries.len()))?;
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
                if self.is_known(target, Known::Allow) {
                    let mut entries = self.table_in(fns, scope, args.first()?, known, calls)?;
                    for entry in &mut entries {
                        entry.ruled = true;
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
                self.table_in(fns, &Scope { lets: &lets_of(&body.body), params: &params, followed: &RefCell::new(HashMap::new()), budget: scope.budget }, e, known, calls),
            _ => None,
        };
        calls.pop();
        if params.is_empty() {
            known.insert(g, found.clone());
        }
        found
    }

    /// The same method and path twice, or two patterns matching the same
    /// paths, in one table: each route reported once, against the first
    /// it clashes with, and past `CLASHES_SHOWN` only counted. Routes
    /// without `files`' `*` are grouped by their method and segments,
    /// parameters alike; one with `*` is compared with every route, that
    /// work counted in `budget`. None once it is spent.
    fn report_clashes(&mut self, entries: &[Entry], reported: &mut HashSet<(usize, u32, usize, u32)>, budget: &Budget) -> Option<()> {
        let rest = |e: &Entry| e.segments.last().is_some_and(|x| x == "*");
        let wild: Vec<usize> = (0..entries.len()).filter(|&i| rest(&entries[i])).collect();
        budget.spend(wild.len().saturating_mul(entries.len()))?;
        let mut groups: HashMap<(&str, Vec<&str>), usize> = HashMap::new();
        let (mut shown, mut more) = (0, 0usize);
        for (j, b) in entries.iter().enumerate() {
            let mut first = None;
            if !rest(b) {
                let key = (b.method.as_str(), b.segments.iter().map(|x| if x.starts_with('{') { "{}" } else { x.as_str() }).collect());
                let at = *groups.entry(key).or_insert(j);
                first = (at < j).then_some(at);
            }
            let others: &[usize] = if rest(b) { &[] } else { &wild };
            let candidates = if rest(b) { (0..j).collect::<Vec<_>>() } else { others.iter().copied().filter(|&i| i < j).collect() };
            if let Some(i) = candidates.into_iter().find(|&i| entries[i].method == b.method && same_paths(&entries[i].segments, &b.segments)) {
                first = Some(first.map_or(i, |f: usize| f.min(i)));
            }
            let Some(i) = first else { continue };
            let a = &entries[i];
            if !reported.insert((a.site.module, a.site.span.start, b.site.module, b.site.span.start)) {
                continue;
            }
            if shown == CLASHES_SHOWN {
                more += 1;
                continue;
            }
            shown += 1;
            let first = self.site_text(a.site);
            let (pa, pb) = (path_text(&a.segments), path_text(&b.segments));
            let msg = if pa == pb { format!("`{} {pb}` is routed twice", b.method) } else { format!("`{} {pa}` and `{} {pb}` match the same paths", a.method, b.method) };
            let module = std::mem::replace(&mut self.current_module, b.site.module);
            let fix = if rest(a) || rest(b) { "move the files or the route to another prefix" } else { "keep one, or tell them apart with a literal segment" };
            self.err(b.site.span, msg, format!("the first is at {first}: {fix}"));
            self.current_module = module;
        }
        if more > 0 {
            if let Some(last) = entries.last() {
                let module = std::mem::replace(&mut self.current_module, last.site.module);
                self.err(last.site.span, format!("and {more} more routes in this table clash with an earlier one"), "keep one of each, or tell them apart with a literal segment");
                self.current_module = module;
            }
        }
        Some(())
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

/// Each local's value where a `let` binds it, or a call binds an argument
/// before a function computed after it, for following a table through a
/// name.
pub(crate) fn lets_of(body: &HBlock) -> HashMap<LocalId, HExpr> {
    let mut lets: HashMap<LocalId, HExpr> = body.stmts.iter().filter_map(|s| match &s.kind {
        HStmtKind::Let { local, value } => Some((*local, value.clone())),
        _ => None,
    }).collect();
    crate::visit::by_ref::walk_block(body, &mut |n| {
        if let crate::visit::by_ref::Node::Expr(HExpr { kind: HExprKind::Inline { binds, .. }, .. }) = n {
            lets.extend(binds.iter().cloned());
        }
    });
    lets
}
