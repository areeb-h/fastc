//! A function body as a small tree of control flow in evaluation order,
//! for the backward liveness pass. Building it also numbers every use of
//! a local (ADR 0067 section 9): the statement's place in a pre-order walk
//! of the body, then the occurrence's place in that statement.
use super::{Budget, Use};
use crate::hir::*;

pub(super) enum Node {
    Use(usize),
    Def(LocalId),
    Seq(Vec<Node>),
    /// Exactly one of these runs.
    Branch(Vec<Node>),
    /// A source loop: left only by `Break` (or an exit).
    Loop(Box<Node>),
    /// Runs any number of times: a lambda the callee calls, an `each`
    /// body. `break` and `continue` inside belong to the enclosing loop.
    Repeat(Box<Node>),
    /// `match` arms, tried in order.
    Arms(Vec<Arm>),
    Break,
    Continue,
    /// Leaves the function: `return`, an error, a panic.
    Exit,
    /// A fallible block: an error raised inside leaves it, not the
    /// function, and goes on to what follows the block.
    Attempt(Box<Node>),
    /// An error raised inside a fallible block: leaves the innermost one.
    Fail,
}

pub(super) struct Arm {
    /// The pattern's bindings, then the guard.
    pub pre: Node,
    pub guarded: bool,
    pub body: Node,
}

/// Marks every local the tree writes.
pub(super) fn defined(n: &Node, out: &mut [bool]) {
    match n {
        Node::Def(id) => out[*id] = true,
        Node::Seq(ns) | Node::Branch(ns) => ns.iter().for_each(|n| defined(n, out)),
        Node::Loop(b) | Node::Repeat(b) | Node::Attempt(b) => defined(b, out),
        Node::Arms(arms) => arms.iter().for_each(|a| {
            defined(&a.pre, out);
            defined(&a.body, out);
        }),
        Node::Use(_) | Node::Break | Node::Continue | Node::Exit | Node::Fail => {}
    }
}

fn seq(nodes: Vec<Node>) -> Node {
    Node::Seq(nodes)
}

fn nothing() -> Node {
    Node::Seq(Vec::new())
}

/// Where a local gets a value.
#[derive(Clone, Copy)]
pub(super) struct Definition {
    pub local: LocalId,
    /// A `let` or an assignment, which stores a counted reference.
    pub plain: bool,
    /// An argument a call binds before a later one (args.rs): the emitter
    /// gives the binding a count of its own when the value has one to give.
    pub argument: bool,
}

pub(super) struct Lower<'a> {
    /// Follows these fields of locals, each as a local numbered from the
    /// second item up, instead of the locals (moves.rs, O8).
    pub parts: Option<(&'a [(LocalId, usize)], LocalId)>,
    budget: &'a Budget,
    arguments: std::collections::HashSet<LocalId>,
    pub uses: Vec<Use>,
    pub definitions: Vec<Definition>,
    /// Each `for` over an array, with its statement's pre-order index.
    pub array_loops: Vec<(usize, &'a HStmt)>,
    /// For each statement, by pre-order index, the statements whose own
    /// expression holds it (a `catch` handler's or a block arm's, at any
    /// depth): those are still being evaluated while it runs.
    pub holders: Vec<Vec<usize>>,
    /// The holders of the code being lowered, and whether it is inside the
    /// current statement's own expression.
    held_by: Vec<usize>,
    in_expr: bool,
    stmt: usize,
    next_stmt: usize,
    occurrence: usize,
    line: usize,
    depth: usize,
    loops: Vec<usize>,
    next_loop: usize,
    /// How many fallible blocks enclose the code being lowered, within
    /// the current function or lambda body.
    attempts: usize,
    pub error: Option<String>,
}

impl<'a> Lower<'a> {
    pub fn new(f: &'a HFn, budget: &'a Budget) -> Self {
        let arguments = (0..f.locals.len()).filter(|&l| ["_argument", "_receiver"].contains(&f.locals[l].name.as_str())).collect();
        Self {
            parts: None, budget, arguments, uses: Vec::new(), definitions: Vec::new(), array_loops: Vec::new(), holders: Vec::new(), held_by: Vec::new(), in_expr: false, stmt: 0, next_stmt: 0,
            occurrence: 0, line: f.line, depth: 0, loops: Vec::new(), next_loop: 0, attempts: 0, error: None,
        }
    }

    fn fail(&mut self, why: String) -> Node {
        self.error.get_or_insert(why);
        nothing()
    }

    fn enter(&mut self) -> bool {
        self.depth += 1;
        if self.depth > self.budget.depth && self.error.is_none() {
            self.error = Some(format!("nesting deeper than {}", self.budget.depth));
        }
        self.error.is_none()
    }

    fn use_of(&mut self, local: LocalId) -> Node {
        self.use_at(local, 0)
    }

    fn use_at(&mut self, local: LocalId, address: usize) -> Node {
        let Some((parts, first)) = self.parts else { return self.note_use(local, address) };
        seq((0..parts.len()).filter(|&k| parts[k].0 == local).map(|k| self.note_use(first + k, 0)).collect())
    }

    /// A use of field `i` of `local`, read by the expression at `address`:
    /// nothing unless the lowering is by part and follows that field.
    fn use_part(&mut self, local: LocalId, i: usize, address: usize) -> Node {
        let Some((parts, first)) = self.parts else { return self.use_of(local) };
        match parts.iter().position(|&p| p == (local, i)) {
            Some(k) => self.note_use(first + k, address),
            None => nothing(),
        }
    }

    /// The change of a place's local. By part, a field given a new value is
    /// a definition of it, and a change inside a field a use of that one.
    fn change(&mut self, p: &'a Place, set: bool) -> Node {
        let (Some((parts, first)), Some(Step::Field(i))) = (self.parts, p.path.first()) else { return self.use_of(p.local) };
        match parts.iter().position(|&q| q == (p.local, *i)) {
            Some(k) if set && p.path.len() == 1 => Node::Def(first + k),
            Some(k) => self.note_use(first + k, 0),
            None => nothing(),
        }
    }

    fn note_use(&mut self, local: LocalId, address: usize) -> Node {
        if self.uses.len() >= self.budget.uses {
            return self.fail(format!("more than {} uses of locals", self.budget.uses));
        }
        self.uses.push(Use {
            local, stmt: self.stmt, occurrence: self.occurrence, line: self.line, last: false,
            in_loop: !self.loops.is_empty(), loop_id: self.loops.last().copied(), address,
        });
        self.occurrence += 1;
        Node::Use(self.uses.len() - 1)
    }

    pub fn block(&mut self, b: &'a HBlock) -> Node {
        seq(b.stmts.iter().map(|s| self.stmt(s)).collect())
    }

    /// Where an error raised here goes: the end of the innermost fallible
    /// block, or out of the function.
    fn raised(&self) -> Node {
        if self.attempts > 0 { Node::Fail } else { Node::Exit }
    }

    fn looped(&mut self, f: impl FnOnce(&mut Self) -> Node) -> Node {
        self.loops.push(self.next_loop);
        self.next_loop += 1;
        let n = f(self);
        self.loops.pop();
        n
    }

    fn def(&mut self, local: LocalId, plain: bool) -> Node {
        self.definitions.push(Definition { local, plain, argument: false });
        let Some((parts, first)) = self.parts else { return Node::Def(local) };
        seq((0..parts.len()).filter(|&k| parts[k].0 == local).map(|k| Node::Def(first + k)).collect())
    }

    pub fn stmt(&mut self, s: &'a HStmt) -> Node {
        if !self.enter() {
            return nothing();
        }
        let saved = (self.stmt, self.occurrence, self.line);
        let held = self.held_by.len();
        if self.in_expr {
            self.held_by.push(self.stmt);
        }
        let was_in_expr = std::mem::replace(&mut self.in_expr, false);
        self.stmt = self.next_stmt;
        self.next_stmt += 1;
        self.holders.push(self.held_by.clone());
        self.occurrence = 0;
        self.line = s.line;
        if matches!(s.kind, HStmtKind::ForArray { .. }) {
            self.array_loops.push((self.stmt, s));
        }
        let node = self.stmt_kind(&s.kind);
        (self.stmt, self.occurrence, self.line) = saved;
        self.held_by.truncate(held);
        self.in_expr = was_in_expr;
        self.depth -= 1;
        node
    }

    fn stmt_kind(&mut self, kind: &'a HStmtKind) -> Node {
        match kind {
            HStmtKind::Let { local, value } | HStmtKind::Assign { local, value } => {
                let value = self.expr(value);
                seq(vec![value, self.def(*local, true)])
            }
            HStmtKind::Compound { local, value, .. } => {
                let value = self.expr(value);
                let read = self.use_of(*local);
                seq(vec![value, read, self.def(*local, false)])
            }
            // As the C evaluates them: the indices and key, the value, then
            // the change to the local.
            HStmtKind::PlaceSet { place, value } | HStmtKind::PlaceCompound { place, value, .. } => {
                let mut nodes = self.indices(place);
                nodes.push(self.expr(value));
                nodes.push(self.change(place, matches!(kind, HStmtKind::PlaceSet { .. })));
                seq(nodes)
            }
            HStmtKind::Expr(e) => self.expr(e),
            HStmtKind::If { cond, then, els } => {
                let cond = self.expr(cond);
                let then = self.block(then);
                let els = els.as_ref().map_or_else(nothing, |b| self.block(b));
                seq(vec![cond, Node::Branch(vec![then, els])])
            }
            HStmtKind::While { cond, body } => self.looped(|l| {
                let cond = l.expr(cond);
                let body = l.block(body);
                Node::Loop(Box::new(seq(vec![cond, Node::Branch(vec![body, Node::Break])])))
            }),
            HStmtKind::ForRange { var, start, end, body, .. } => {
                let bounds = vec![self.expr(start), self.expr(end)];
                self.for_loop(bounds, *var, body)
            }
            HStmtKind::ForArray { var, arr, body } => {
                let arr = self.expr(arr);
                self.for_loop(vec![arr], *var, body)
            }
            HStmtKind::Return(e) => seq(vec![e.as_ref().map_or_else(nothing, |e| self.expr(e)), Node::Exit]),
            HStmtKind::Raise(e) => seq(vec![self.expr(e), self.raised()]),
            HStmtKind::IfLet { local, value, then, els } => {
                let value = self.expr(value);
                let then = seq(vec![self.def(*local, false), self.block(then)]);
                let els = els.as_ref().map_or_else(nothing, |b| self.block(b));
                seq(vec![value, Node::Branch(vec![then, els])])
            }
            HStmtKind::Seq(stmts) => seq(stmts.iter().map(|s| self.stmt(s)).collect()),
            HStmtKind::Region { body, .. } => self.block(body),
            HStmtKind::Break => Node::Break,
            HStmtKind::Continue => Node::Continue,
        }
    }

    fn for_loop(&mut self, mut before: Vec<Node>, var: Option<LocalId>, body: &'a HBlock) -> Node {
        let iteration = self.looped(|l| {
            let var = var.map(|v| l.def(v, false));
            seq(var.into_iter().chain([l.block(body)]).collect())
        });
        before.push(Node::Loop(Box::new(Node::Branch(vec![iteration, Node::Break]))));
        seq(before)
    }

    /// The place's index and key expressions, in order.
    fn indices(&mut self, p: &'a Place) -> Vec<Node> {
        p.path.iter().filter_map(|step| match step {
            Step::Index { index, .. } | Step::Key(index) => Some(self.expr(index)),
            _ => None,
        }).collect()
    }

    /// The place's index expressions, then the local it changes.
    fn place(&mut self, p: &'a Place) -> Node {
        let mut nodes = self.indices(p);
        nodes.push(self.change(p, false));
        seq(nodes)
    }

    fn exprs(&mut self, es: &'a [HExpr]) -> Vec<Node> {
        es.iter().map(|e| self.expr(e)).collect()
    }

    fn pieces(&mut self, ps: &'a [HPiece]) -> Vec<Node> {
        ps.iter().filter_map(|p| match p {
            HPiece::Hole(e, _) => Some(self.expr(e)),
            HPiece::Lit(_) => None,
        }).collect()
    }

    /// A lambda the callee runs any number of times.
    fn repeated(&mut self, l: &'a HLambda) -> Node {
        let attempts = std::mem::take(&mut self.attempts);
        let node = self.looped(|s| {
            let params: Vec<Node> = l.params.iter().map(|&p| s.def(p, false)).collect();
            let body = seq(params.into_iter().chain([s.expr(&l.body)]).collect());
            Node::Repeat(Box::new(body))
        });
        self.attempts = attempts;
        node
    }

    pub fn expr(&mut self, e: &'a HExpr) -> Node {
        if !self.enter() {
            return nothing();
        }
        let was_in_expr = std::mem::replace(&mut self.in_expr, true);
        let node = match &e.kind {
            HExprKind::Local(id) => self.use_at(*id, e as *const HExpr as usize),
            HExprKind::Field(base, i) if matches!(base.kind, HExprKind::Local(_)) && self.parts.is_some() => {
                let HExprKind::Local(id) = base.kind else { unreachable!() };
                self.use_part(id, *i, e as *const HExpr as usize)
            }
            kind => self.expr_kind(kind),
        };
        self.in_expr = was_in_expr;
        self.depth -= 1;
        node
    }

    fn expr_kind(&mut self, kind: &'a HExprKind) -> Node {
        match kind {
            HExprKind::Int(_) | HExprKind::Decimal(_) | HExprKind::Float(_) | HExprKind::Bool(_) | HExprKind::Str(_)
            | HExprKind::ApiDoc(_) | HExprKind::None => nothing(),
            HExprKind::Interp(ps) => seq(self.pieces(ps)),
            HExprKind::LogWrite(w) => {
                let mut nodes = self.pieces(&w.message);
                for (_, e) in &w.fields {
                    nodes.push(self.expr(e));
                }
                seq(nodes)
            }
            HExprKind::Local(_) => unreachable!("lowered by `expr`"),
            HExprKind::Array(es) | HExprKind::Tuple(es) | HExprKind::ExternCall(_, es) => seq(self.exprs(es)),
            HExprKind::Map(pairs) => seq(pairs.iter().flat_map(|(k, v)| [k, v]).map(|e| self.expr(e)).collect()),
            HExprKind::IntNeg(e) | HExprKind::FloatNeg(e) | HExprKind::BitNot(e) | HExprKind::Not(e)
            | HExprKind::Some(e) | HExprKind::Field(e, _) => self.expr(e),
            HExprKind::Arith(_, a, b) | HExprKind::Cmp(_, a, b) => seq(vec![self.expr(a), self.expr(b)]),
            HExprKind::And(a, b) | HExprKind::Or(a, b) => {
                let a = self.expr(a);
                let b = self.expr(b);
                seq(vec![a, Node::Branch(vec![b, nothing()])])
            }
            HExprKind::Call(_, args) => {
                let mut nodes = Vec::new();
                let mut lambdas = Vec::new();
                for a in args {
                    match &a.kind {
                        HExprKind::Lambda(l) => lambdas.push(l),
                        _ => nodes.push(self.expr(a)),
                    }
                }
                for l in lambdas {
                    nodes.push(self.repeated(l));
                }
                seq(nodes)
            }
            HExprKind::Lambda(l) => self.repeated(l),
            HExprKind::CallParam(local, args) => {
                let mut nodes = self.exprs(args);
                nodes.push(self.use_of(*local));
                seq(nodes)
            }
            // The captures are copied when the value is made; the body
            // runs later, when the value is called.
            HExprKind::MakeFn(l, _) => {
                let captured = super::flow::free_locals(l);
                seq(captured.into_iter().map(|id| self.use_of(id)).collect())
            }
            HExprKind::CallFn(callee, args) => {
                let mut nodes = vec![self.expr(callee)];
                nodes.extend(self.exprs(args));
                seq(nodes)
            }
            HExprKind::Inline { binds, body, .. } => {
                let mut nodes: Vec<Node> = binds.iter().map(|(_, e)| self.expr(e)).collect();
                let defs: Vec<Node> = binds.iter().map(|(id, _)| {
                    let def = self.def(*id, false);
                    // By how it's bound, not its name alone: a loop or a
                    // pattern may bind a variable called `_argument`.
                    if self.arguments.contains(id) {
                        self.definitions.last_mut().expect("just added").argument = true;
                    }
                    def
                }).collect();
                nodes.extend(defs);
                nodes.push(self.expr(body));
                seq(nodes)
            }
            HExprKind::Each { arr, init, lambda, .. } => {
                let mut nodes = vec![self.expr(arr)];
                if let Some(i) = init {
                    nodes.push(self.expr(i));
                }
                nodes.push(self.repeated(lambda));
                seq(nodes)
            }
            HExprKind::Builtin(Builtin::Panic, args) => {
                let mut nodes = self.exprs(args);
                nodes.push(Node::Exit);
                seq(nodes)
            }
            HExprKind::Builtin(_, args) => seq(self.exprs(args)),
            HExprKind::Push(place, v) | HExprKind::Append(place, v) | HExprKind::Remove(place, v) | HExprKind::Truncate(place, v) => {
                let v = self.expr(v);
                seq(vec![v, self.place(place)])
            }
            HExprKind::Pop(place) => self.place(place),
            HExprKind::Sort(place, range) => {
                let mut nodes: Vec<Node> = range.iter().flat_map(|r| r.iter()).map(|n| self.expr(n)).collect();
                nodes.push(self.place(place));
                seq(nodes)
            }
            HExprKind::WriteBytes { place, at, value, .. } => {
                let mut nodes: Vec<Node> = at.iter().map(|a| self.expr(a)).collect();
                nodes.push(self.expr(value));
                nodes.push(self.place(place));
                seq(nodes)
            }
            HExprKind::Record { spread, fields } => {
                let mut nodes: Vec<Node> = match (self.parts, spread.as_deref()) {
                    // By part, only the fields not given are read from it.
                    (Some((parts, _)), Some(HExpr { kind: HExprKind::Local(id), .. })) => parts.iter()
                        .filter(|(l, i)| l == id && fields.iter().all(|(given, _)| given != i)).map(|&(l, i)| self.use_part(l, i, 0)).collect(),
                    _ => spread.iter().map(|s| self.expr(s)).collect(),
                };
                nodes.extend(fields.iter().map(|(_, e)| self.expr(e)));
                seq(nodes)
            }
            HExprKind::Variant { fields, .. } => seq(fields.iter().map(|(_, e)| self.expr(e)).collect()),
            HExprKind::Match { scrut, arms } => {
                let scrut = self.expr(scrut);
                let arms = arms.iter().map(|a| {
                    let mut pre: Vec<Node> = super::flow::pattern_binds(&a.pat).into_iter().map(|b| self.def(b, false)).collect();
                    if let Some(g) = &a.guard {
                        pre.push(self.expr(g));
                    }
                    let body = match &a.body {
                        HArmBody::Expr(e) => self.expr(e),
                        HArmBody::Block(b) => self.block(b),
                        HArmBody::Valued(b, x) => {
                            let stmts = self.block(b);
                            seq(vec![stmts, self.expr(x)])
                        }
                    };
                    Arm { pre: seq(pre), guarded: a.guard.is_some(), body }
                }).collect();
                seq(vec![scrut, Node::Arms(arms)])
            }
            HExprKind::Try(e) => seq(vec![self.expr(e), Node::Branch(vec![self.raised(), nothing()])]),
            HExprKind::Fallible { body, value, .. } => {
                self.attempts += 1;
                let mut nodes = vec![self.block(body)];
                if let Some(v) = value {
                    nodes.push(self.expr(v));
                }
                self.attempts -= 1;
                Node::Attempt(Box::new(seq(nodes)))
            }
            HExprKind::Catch { value, bind, handler } => {
                let value = self.expr(value);
                let mut caught: Vec<Node> = bind.iter().map(|&b| self.def(b, false)).collect();
                caught.push(match &**handler {
                    HHandler::Value(h) => self.expr(h),
                    HHandler::Jump(s) => self.stmt(s),
                    HHandler::Block(b, x) => {
                        let stmts = self.block(b);
                        match x {
                            Some(x) => seq(vec![stmts, self.expr(x)]),
                            None => stmts,
                        }
                    }
                });
                seq(vec![value, Node::Branch(vec![nothing(), seq(caught)])])
            }
            HExprKind::Index { arr, index, .. } => seq(vec![self.expr(arr), self.expr(index)]),
            HExprKind::Key { map, key } => seq(vec![self.expr(map), self.expr(key)]),
            HExprKind::IfElse(c, a, b) => {
                let c = self.expr(c);
                let a = self.expr(a);
                let b = self.expr(b);
                seq(vec![c, Node::Branch(vec![a, b])])
            }
        }
    }
}
