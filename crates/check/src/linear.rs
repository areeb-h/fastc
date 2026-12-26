//! The linear check (ADR 0067 O6): every path through a function uses up
//! each owned block exactly once, by freeing it, returning it, assigning
//! it to another binding or passing it to a parameter that takes it. It
//! runs on the checked program, after specialization, and follows each
//! block binding's state along every path: owned, used up, or used up on
//! some paths only. A path that leaves with a block owned leaks it; a use
//! after it was used up is a use after free.
use crate::hir::*;
use crate::ownership::Refusal;
use std::collections::BTreeMap;

/// How a block was used up, for the messages.
#[derive(Clone, Debug, PartialEq)]
enum How {
    Freed,
    Returned,
    Assigned(String),
    Handed(String),
}

impl How {
    fn past(&self) -> String {
        match self {
            How::Freed => "freed".into(),
            How::Returned => "returned".into(),
            How::Assigned(to) => format!("assigned to `{to}`"),
            How::Handed(to) => format!("handed to `{to}`"),
        }
    }
}

/// The name of a local a call binds an argument to (args.rs).
const ARGUMENT: &str = "_argument";

#[derive(Clone, Debug, PartialEq)]
enum St {
    Owned,
    /// Used up, at this line.
    Gone(usize, How),
    /// Used up on some paths reaching here.
    Maybe(usize, How),
    /// A `borrow Block[T]` parameter: read only, never used up.
    Borrowed,
    /// Looped over by the `for` loop at this line: its elements can be
    /// read and written, but the loop holds its storage, so it can't be
    /// used up or given a new block until the loop ends.
    Lent(usize),
    /// Passed to the call at this line, to the function named, which
    /// takes it once every argument has run: the arguments after it can
    /// read it, but can't use it up or give it a new block.
    Passed(usize, String),
}

fn join(a: &St, b: &St) -> St {
    match (a, b) {
        _ if a == b => a.clone(),
        (St::Gone(l, _), St::Gone(m, _)) => if l <= m { a.clone() } else { b.clone() },
        (St::Gone(l, h) | St::Maybe(l, h), _) | (_, St::Gone(l, h) | St::Maybe(l, h)) => St::Maybe(*l, h.clone()),
        _ => a.clone(),
    }
}

type State = BTreeMap<LocalId, St>;

fn join_states(a: &State, b: &State) -> State {
    a.iter().filter_map(|(k, v)| b.get(k).map(|w| (*k, join(v, w)))).collect()
}

/// How the value of an expression is used by what holds it.
#[derive(Clone, Copy)]
enum Pos<'p> {
    /// Used up: freed, returned, moved or handed on.
    Take(&'p dyn Fn() -> How),
    /// Read: indexed, counted, looped over, copied, or lent.
    Read,
    Printed,
    /// Anything else, named for the message.
    Other(&'static str),
}

struct Loop {
    entry: State,
    breaks: Vec<State>,
    continues: Vec<State>,
}

/// A fallible block (a transaction's body): an error raised inside goes
/// to its end, not out of the function.
struct Attempt {
    entry: State,
    fails: Vec<State>,
}

struct Check<'a> {
    prog: &'a HProgram,
    f: &'a HFn,
    loops: Vec<Loop>,
    attempts: Vec<Attempt>,
    found: Vec<(Option<LocalId>, String, String)>,
    facts: BlockFacts,
    /// Inside the body of an array builtin's lambda, which runs in this
    /// function's frame: the blocks the function owns around it.
    around: Vec<LocalId>,
}

/// What the linear check followed in one function, for `fastc explain
/// resources`.
#[derive(Clone, Debug, Default)]
pub struct BlockFacts {
    /// Each block used up: the line, the binding and how.
    pub events: Vec<(usize, LocalId, String)>,
    /// Each way out of the function.
    pub exits: Vec<Exit>,
    /// At each call, by the call's address, the blocks still owned once its
    /// arguments are handed over: what a resumable function frees if it is
    /// cancelled while the call is suspended (ADR 0107, C1). The check
    /// refuses a block owned on some paths only, so these are exact.
    pub owned_at_calls: Vec<(usize, Vec<LocalId>)>,
}

/// A way out of a function.
#[derive(Clone, Debug)]
pub struct Exit {
    pub line: usize,
    /// `end`, `return`, `fail` or `?`.
    pub way: &'static str,
    /// Each block binding in scope there, with what became of it.
    pub held: Vec<(LocalId, String)>,
}

/// The linear check's facts for each function that uses blocks.
pub fn facts(prog: &HProgram) -> Vec<Option<BlockFacts>> {
    prog.fns.iter().map(|f| run(prog, f).map(|c| c.facts)).collect()
}

/// The linear check's facts for function `f` of `prog`, if it uses blocks.
pub fn facts_of(prog: &HProgram, f: &HFn) -> Option<BlockFacts> {
    run(prog, f).map(|c| c.facts)
}

/// Follows `f`'s blocks along every path; None if it has none.
fn run<'a>(prog: &'a HProgram, f: &'a HFn) -> Option<Check<'a>> {
    if f.is_generic() || !mentions_blocks(f) {
        return None;
    }
    let mut check = Check { prog, f, loops: Vec::new(), attempts: Vec::new(), found: Vec::new(), facts: BlockFacts::default(), around: Vec::new() };
    let mut st = State::new();
    for &p in &f.params {
        if matches!(f.locals[p].ty, Ty::Block(_)) {
            st.insert(p, if f.locals[p].borrow.is_some() { St::Borrowed } else { St::Owned });
        }
    }
    // The body's own bindings stay in scope to the function's end.
    let end = f.body.stmts.iter().try_fold(st, |st, s| check.stmt(s, st));
    if let Some(end) = end {
        check.exit(&end, f.body.end_line, "end", "when the function ends");
    }
    Some(check)
}

pub(crate) fn refusals(prog: &HProgram) -> Vec<Refusal> {
    if cfg!(feature = "research-controls") && std::env::var("FASTC_LINEAR_CHECK").as_deref() == Ok("off") {
        return Vec::new();
    }
    let mut out: Vec<Refusal> = Vec::new();
    for f in &prog.fns {
        let Some(check) = run(prog, f) else { continue };
        let fallback = f.site.or_else(|| f.locals.iter().find_map(|l| l.site));
        for (local, message, help) in check.found {
            let Some(site) = local.and_then(|l| f.locals[l].site).or(fallback) else { continue };
            if !out.iter().any(|r| r.message == message) {
                out.push(Refusal { site, message, help });
            }
        }
    }
    out
}

pub(crate) fn mentions_blocks(f: &HFn) -> bool {
    let mut found = f.locals.iter().any(|l| matches!(l.ty, Ty::Block(_)) || crate::block::holds_block(&l.ty));
    crate::visit::by_ref::walk_block(&f.body, &mut |n| {
        if let crate::visit::by_ref::Node::Expr(e) = n {
            found |= matches!(e.ty, Ty::Block(_)) || crate::block::holds_block(&e.ty);
        }
    });
    found
}

impl Check<'_> {
    fn name(&self, l: LocalId) -> &str {
        &self.f.locals[l].name
    }

    /// Records a refusal. Only a binding's first is kept: the ones after
    /// it follow from it.
    fn refuse(&mut self, local: Option<LocalId>, message: String, help: impl Into<String>) {
        if local.is_some() && self.found.iter().any(|(l, ..)| *l == local) {
            return;
        }
        self.found.push((local, message, help.into()));
    }

    /// A way out of the function: every block in scope must be used up.
    fn exit(&mut self, st: &State, line: usize, way: &'static str, when: &str) {
        let held = st.iter().map(|(&l, s)| (l, match s {
            St::Owned => "still held".to_string(),
            St::Gone(at, how) => format!("{} at line {at}", how.past()),
            St::Maybe(at, how) => format!("maybe {} at line {at}", how.past()),
            St::Borrowed => "borrowed".to_string(),
            St::Lent(at) => format!("looped over at line {at}"),
            St::Passed(at, _) => format!("passed to a call at line {at}"),
        })).collect();
        self.facts.exits.push(Exit { line, way, held });
        self.leaks(st, line, None, when);
    }

    /// An error raised inside a fallible block, or out of the function:
    /// blocks declared inside the block must be used up.
    fn raise(&mut self, st: &State, line: usize, way: &'static str, when: &str) {
        let Some(entry) = self.attempts.last().map(|a| a.entry.clone()) else {
            return self.exit(st, line, way, when);
        };
        self.leaks(st, line, Some(&entry), "when the transaction fails");
        let kept: State = st.iter().filter(|(k, _)| entry.contains_key(k)).map(|(k, v)| (*k, v.clone())).collect();
        self.attempts.last_mut().expect("in a fallible block").fails.push(kept);
    }

    /// Blocks still owned where a path leaves the scope of `only` (all if
    /// None): leaked.
    fn leaks(&mut self, st: &State, line: usize, only: Option<&State>, when: &str) {
        for (&l, s) in st {
            if only.is_some_and(|outer| outer.contains_key(&l)) {
                continue;
            }
            let name = self.name(l).to_string();
            match s {
                St::Owned if name == ARGUMENT => self.refuse(Some(l), format!("a block made in a call's argument is still held {when}, at line {line}: it would never be freed"),
                    "bind the block to a name before the call, then free it with `memory.free(…)` or hand it on, on every path"),
                St::Owned | St::Lent(_) | St::Passed(..) => self.refuse(Some(l), format!("`{name}` still holds a block {when}, at line {line}: it would never be freed"),
                    format!("free it with `memory.free({name})`, return it or hand it on before line {line}")),
                St::Maybe(at, how) => self.refuse(Some(l), format!("`{name}` may still hold a block {when}, at line {line}: it is {} at line {at} on some paths only", how.past()),
                    format!("free it, return it or hand it on on every path before line {line}")),
                _ => {}
            }
        }
    }

    /// Runs `b` from `st`: the state where it falls through, if it does.
    /// Blocks declared in `b` must be used up by its end.
    fn block(&mut self, b: &HBlock, st: State) -> Option<State> {
        let before = st.clone();
        let mut st = st;
        for s in &b.stmts {
            st = self.stmt(s, st)?;
        }
        self.leaks(&st, b.end_line, Some(&before), "when its scope ends");
        st.retain(|l, _| before.contains_key(l));
        Some(st)
    }

    /// A valued block arm (ADR 0075): its statements, then its value,
    /// which can take a block declared in it before its scope ends.
    fn valued(&mut self, b: &HBlock, x: &HExpr, st: State, line: usize, pos: Pos) -> Option<State> {
        let before = st.clone();
        let mut st = st;
        for s in &b.stmts {
            st = self.stmt(s, st)?;
        }
        self.expr(x, &mut st, line, pos);
        self.leaks(&st, b.end_line, Some(&before), "when its scope ends");
        st.retain(|l, _| before.contains_key(l));
        Some(st)
    }

    fn stmt(&mut self, s: &HStmt, mut st: State) -> Option<State> {
        let line = s.line;
        match &s.kind {
            HStmtKind::Let { local, value } => {
                self.held(&value.ty, line);
                if matches!(value.ty, Ty::Block(_)) {
                    let to = self.name(*local).to_string();
                    self.expr(value, &mut st, line, Pos::Take(&|| How::Assigned(to.clone())));
                    st.insert(*local, St::Owned);
                } else {
                    self.expr(value, &mut st, line, Pos::Other("a binding"));
                }
            }
            HStmtKind::Assign { local, value } if matches!(value.ty, Ty::Block(_)) => {
                let to = self.name(*local).to_string();
                self.expr(value, &mut st, line, Pos::Take(&|| How::Assigned(to.clone())));
                match st.get(local) {
                    Some(St::Owned) => self.refuse(Some(*local), format!("`{to}` still holds a block at line {line}, which this assignment would leak"),
                        format!("free it first: `memory.free({to})`")),
                    Some(St::Maybe(at, how)) => self.refuse(Some(*local), format!("`{to}` may still hold a block at line {line}, which this assignment would leak: it is {} at line {at} on some paths only", how.past()),
                        "free it on every path before assigning"),
                    Some(St::Lent(at)) => self.refuse(Some(*local), format!("`{to}` is looped over by the loop at line {at}, so it can't be given a new block inside it, at line {line}"),
                        "change its elements inside the loop, or replace the block after the loop ends"),
                    Some(St::Passed(at, f)) => self.refuse(Some(*local), format!("`{to}` is passed to `{f}` at line {at}, so a later argument of that call can't give it a new block, at line {line}"),
                        "replace the block before the call, or compute that argument first"),
                    _ => {}
                }
                st.insert(*local, St::Owned);
            }
            HStmtKind::Assign { value, .. } | HStmtKind::Compound { value, .. } => self.expr(value, &mut st, line, Pos::Other("an assignment")),
            HStmtKind::PlaceSet { place, value } | HStmtKind::PlaceCompound { place, value, .. } => {
                self.held(&value.ty, line);
                self.steps(&place.path, &mut st, line);
                let block = matches!(self.f.locals[place.local].ty, Ty::Block(_));
                // `b[i] += v` reads the element before `v` runs.
                if let (true, HStmtKind::PlaceCompound { .. }, Some(s @ (St::Gone(..) | St::Maybe(..)))) = (block, &s.kind, st.get(&place.local)) {
                    self.used(place.local, s.clone(), line);
                    return Some(st);
                }
                self.expr(value, &mut st, line, Pos::Other("a field or element"));
                if block {
                    self.write(place.local, &st, line);
                }
            }
            HStmtKind::Expr(e) => {
                self.expr(e, &mut st, line, Pos::Other("a statement"));
                if matches!(e.kind, HExprKind::Builtin(Builtin::Panic, _)) {
                    return None;
                }
            }
            HStmtKind::If { cond, then, els } => {
                self.expr(cond, &mut st, line, Pos::Other("a condition"));
                let a = self.block(then, st.clone());
                let b = match els {
                    Some(e) => self.block(e, st),
                    None => Some(st),
                };
                return merge(a, b);
            }
            HStmtKind::IfLet { value, then, els, .. } => {
                self.expr(value, &mut st, line, Pos::Other("`if let`"));
                let a = self.block(then, st.clone());
                let b = match els {
                    Some(e) => self.block(e, st),
                    None => Some(st),
                };
                return merge(a, b);
            }
            HStmtKind::While { cond, body } => {
                // The condition runs before every iteration, and once more
                // when the loop ends: the body starts from its effects, must
                // bring every block back to the state the condition first
                // found, and the loop ends with the condition's effects.
                let entry = st.clone();
                self.expr(cond, &mut st, line, Pos::Other("a condition"));
                return Some(self.looped(body, entry, st, line));
            }
            HStmtKind::ForRange { start, end, body, .. } => {
                self.expr(start, &mut st, line, Pos::Other("a range"));
                self.expr(end, &mut st, line, Pos::Other("a range"));
                return Some(self.looped(body, st.clone(), st, line));
            }
            HStmtKind::ForArray { arr, body, .. } => {
                self.expr(arr, &mut st, line, Pos::Read);
                // The loop reads the block's storage until it ends: the body
                // can't free it, hand it on or replace it.
                let lent = match &arr.kind {
                    HExprKind::Local(b) if matches!(st.get(b), Some(St::Owned)) => Some(*b),
                    _ => None,
                };
                if let Some(b) = lent {
                    st.insert(b, St::Lent(line));
                }
                let mut out = self.looped(body, st.clone(), st, line);
                if let Some(b) = lent {
                    if let Some(s @ St::Lent(_)) = out.get_mut(&b) {
                        *s = St::Owned;
                    }
                }
                return Some(out);
            }
            HStmtKind::Return(v) => {
                if let Some(v) = v {
                    self.expr(v, &mut st, line, if matches!(v.ty, Ty::Block(_)) { Pos::Take(&|| How::Returned) } else { Pos::Other("a returned value") });
                }
                self.exit(&st, line, "return", "when the function returns");
                return None;
            }
            HStmtKind::Raise(e) => {
                self.expr(e, &mut st, line, Pos::Other("an error"));
                self.raise(&st, line, "fail", "when the function fails");
                return None;
            }
            HStmtKind::Seq(stmts) => {
                // `for (i, x) in b.enumerate()` over a block (`for_enumerate`)
                // reads the block's storage until it ends, as `for x in b`
                // does: the body can't free it, hand it on or replace it.
                if let [HStmt { kind: HStmtKind::ForRange { start, end, body, .. }, line }] = stmts.as_slice() {
                    if let HExprKind::Builtin(Builtin::BlockCount, args) = &end.kind {
                        if let [HExpr { kind: HExprKind::Local(b), .. }] = args.as_slice() {
                            let (b, line) = (*b, *line);
                            self.expr(start, &mut st, line, Pos::Other("a range"));
                            self.expr(end, &mut st, line, Pos::Read);
                            let lent = matches!(st.get(&b), Some(St::Owned));
                            if lent {
                                st.insert(b, St::Lent(line));
                            }
                            let mut out = self.looped(body, st.clone(), st, line);
                            if lent {
                                if let Some(s @ St::Lent(_)) = out.get_mut(&b) {
                                    *s = St::Owned;
                                }
                            }
                            return Some(out);
                        }
                    }
                }
                for s in stmts {
                    st = self.stmt(s, st)?;
                }
            }
            HStmtKind::Break | HStmtKind::Continue => {
                let l = self.loops.last()?;
                let entry = l.entry.clone();
                self.leaks(&st, line, Some(&entry), "when the loop is left");
                let kept: State = st.into_iter().filter(|(k, _)| entry.contains_key(k)).collect();
                let l = self.loops.last_mut().expect("in a loop");
                if matches!(s.kind, HStmtKind::Break) { l.breaks.push(kept) } else { l.continues.push(kept) }
                return None;
            }
            HStmtKind::Region { body, .. } => return self.block(body, st),
        }
        Some(st)
    }

    /// A loop's body, run from `start`. Each block from before the loop must
    /// be in the same state at the end of every iteration (and at each
    /// `continue`) as in `entry`, the state where each iteration begins, so
    /// the next iteration finds what the first did. For a `while` loop,
    /// `start` is `entry` after the condition ran; for a `for` loop they are
    /// the same. The loop ends from `start` (the condition false, or the
    /// sequence done) or from a `break`.
    fn looped(&mut self, body: &HBlock, entry: State, start: State, line: usize) -> State {
        self.loops.push(Loop { entry: entry.clone(), breaks: Vec::new(), continues: Vec::new() });
        let end = self.block(body, start.clone());
        let l = self.loops.pop().expect("pushed");
        for repeat in end.iter().chain(&l.continues) {
            for (&b, s) in repeat {
                let was = &entry[&b];
                if std::mem::discriminant(s) == std::mem::discriminant(was) {
                    continue;
                }
                let name = self.name(b).to_string();
                let message = match s {
                    St::Gone(at, how) | St::Maybe(at, how) => format!("`{name}` is {} inside the loop at line {at}, so the next time round it would be used after that", how.past()),
                    _ => format!("`{name}` gets a new block inside the loop at line {line}, which the next time round would still hold"),
                };
                self.refuse(Some(b), message, "free it after the loop, or give it a new block before the loop repeats");
            }
        }
        l.breaks.iter().fold(start, |acc, b| join_states(&acc, b))
    }

    fn steps(&mut self, path: &[Step], st: &mut State, line: usize) {
        for step in path {
            match step {
                Step::Index { index, .. } => self.expr(index, st, line, Pos::Other("an index")),
                Step::Key(k) => self.expr(k, st, line, Pos::Other("a key")),
                Step::Field(_) => {}
            }
        }
    }

    /// Writing an element of block `b`.
    fn write(&mut self, b: LocalId, st: &State, line: usize) {
        let name = self.name(b).to_string();
        match st.get(&b) {
            Some(St::Borrowed) => self.refuse(Some(b), format!("`{name}` is borrowed, so its elements can't be changed at line {line}"),
                format!("take the block and return it: drop `borrow` and write `{name} = f({name})` where it's called")),
            Some(s) => self.used(b, s.clone(), line),
            None => {}
        }
    }

    /// A read of block `b` in state `s`.
    fn used(&mut self, b: LocalId, s: St, line: usize) {
        let name = self.name(b).to_string();
        match s {
            St::Gone(at, how) => self.refuse(Some(b), format!("`{name}` is used at line {line} after it was {} at line {at}", how.past()),
                "a block can't be used once it is freed or handed on"),
            St::Maybe(at, how) => self.refuse(Some(b), format!("`{name}` is used at line {line}, but it may have been {} at line {at}", how.past()),
                "use it only on paths where it is still held"),
            St::Owned | St::Borrowed | St::Lent(_) | St::Passed(..) => {}
        }
    }

    /// A node that reads block `b` does so after all its parts ran: `b[i]`
    /// reads the storage after `i`, a call's lent argument is read by the
    /// callee after every argument. So `b` must still be held then.
    fn reread(&mut self, e: &HExpr, st: &State, line: usize) {
        if let (HExprKind::Local(b), Ty::Block(_)) = (&e.kind, &e.ty) {
            if let Some(s) = st.get(b).cloned() {
                self.used(*b, s, line);
            }
        }
    }

    /// The type of a value that holds a block inside it is refused.
    fn held(&mut self, t: &Ty, line: usize) -> bool {
        if crate::block::holds_block(t) {
            self.refuse(None, format!("a value at line {line} holds a block inside a `{}`: a block has one owner, which the compiler follows through bindings and calls only", t.name()),
                "keep the block in a binding of its own, or copy it with `memory.to_array(b)`");
            return true;
        }
        false
    }

    fn expr(&mut self, e: &HExpr, st: &mut State, line: usize, pos: Pos<'_>) {
        if self.held(&e.ty, line) {
            return;
        }
        if matches!(e.ty, Ty::Block(_)) {
            match (&e.kind, pos) {
                (HExprKind::Local(b), _) => return self.local(*b, st, line, pos),
                (HExprKind::Call(..) | HExprKind::Builtin(Builtin::BlockAlloc, _), Pos::Take(_)) => {}
                (HExprKind::Call(..) | HExprKind::Builtin(Builtin::BlockAlloc, _), _) => {
                    self.refuse(None, format!("in `{}`, the block made at line {line} is never freed", crate::ownership::dump::function_name(self.f)),
                        "bind it, `b = …`, then free it with `memory.free(b)` or hand it on");
                }
                _ => {
                    self.refuse(None, format!("in `{}`, a block is chosen by `if`, `match` or `catch` at line {line}: only a binding, a call or `memory.alloc` gives one", crate::ownership::dump::function_name(self.f)),
                        "free or hand on each block in its own branch");
                    // The blocks it chooses from are taken as used, so they
                    // aren't refused again.
                    crate::visit::by_ref::walk_expr(e, &mut |n| {
                        if let crate::visit::by_ref::Node::Expr(HExpr { kind: HExprKind::Local(b), .. }) = n {
                            if let Some(s @ St::Owned) = st.get_mut(b) {
                                *s = St::Gone(line, How::Assigned("the chosen value".into()));
                            }
                        }
                    });
                    return;
                }
            }
        }
        let other = Pos::Other("an expression");
        match &e.kind {
            HExprKind::Builtin(Builtin::BlockFree, args) => {
                for a in args { self.expr(a, st, line, Pos::Take(&|| How::Freed)); }
            }
            HExprKind::Builtin(Builtin::BlockCount | Builtin::BlockToArray | Builtin::ReadBytes(_), args) => {
                for a in args { self.expr(a, st, line, Pos::Read); }
                for a in args { self.reread(a, st, line); }
            }
            HExprKind::Builtin(Builtin::Print(_), args) => {
                for a in args { self.expr(a, st, line, Pos::Printed); }
            }
            HExprKind::Builtin(_, args) | HExprKind::Array(args) | HExprKind::Tuple(args)
            | HExprKind::ExternCall(_, args) | HExprKind::CallParam(_, args) => {
                let what = if matches!(e.kind, HExprKind::ExternCall(..)) { Pos::Other("passed to C") } else { other };
                for a in args { self.expr(a, st, line, what); }
            }
            HExprKind::Call(g, args) => {
                let callee = &self.prog.fns[*g];
                let name = crate::ownership::dump::function_name(callee);
                // A block binding is handed over when the call is made,
                // after every argument: one that leaves before then (`?`,
                // `catch return`) finds it still owned here.
                let mut handed: Vec<LocalId> = Vec::new();
                for (i, a) in args.iter().enumerate() {
                    let lent = callee.params.get(i).is_some_and(|&p| callee.locals[p].borrow.is_some());
                    if matches!(a.ty, Ty::Block(_)) && !lent {
                        if let HExprKind::Local(b) = a.kind {
                            self.expr(a, st, line, Pos::Read);
                            // The call's C reads it here, before the
                            // arguments after it: they may only read it.
                            if matches!(st.get(&b), Some(St::Owned)) {
                                st.insert(b, St::Passed(line, name.clone()));
                            }
                            handed.push(b);
                            continue;
                        }
                        // A block made for the call is owned by nothing
                        // until the call: a later argument mustn't leave.
                        if args[i + 1..].iter().any(leaves) {
                            self.refuse(None, format!("in `{}`, the block made at line {line} for `{name}` would never be freed if a later argument left before the call", crate::ownership::dump::function_name(self.f)),
                                "bind it first, `b = …`, or compute the later arguments before the call");
                        }
                        let to = name.clone();
                        self.expr(a, st, line, Pos::Take(&move || How::Handed(to.clone())));
                    } else {
                        self.expr(a, st, line, if lent { Pos::Read } else { other });
                    }
                }
                for b in handed {
                    if let Some(s @ St::Passed(..)) = st.get_mut(&b) {
                        *s = St::Owned;
                    }
                    let to = name.clone();
                    self.local(b, st, line, Pos::Take(&move || How::Handed(to.clone())));
                }
                for (i, a) in args.iter().enumerate() {
                    if callee.params.get(i).is_some_and(|&p| callee.locals[p].borrow.is_some()) {
                        self.reread(a, st, line);
                    }
                }
                // A block a loop is reading is still owned by this function,
                // and so are those around a lambda body this call is in.
                let mut owned: Vec<LocalId> = self.around.clone();
                owned.extend(st.iter().filter(|(_, s)| matches!(s, St::Owned | St::Lent(_) | St::Passed(..))).map(|(l, _)| *l));
                owned.sort_unstable();
                owned.dedup();
                self.facts.owned_at_calls.push((e as *const HExpr as usize, owned));
            }
            HExprKind::CallFn(f, args) => {
                self.expr(f, st, line, other);
                for a in args { self.expr(a, st, line, other); }
            }
            HExprKind::Index { arr, index, .. } => {
                self.expr(arr, st, line, if matches!(arr.ty, Ty::Block(_)) { Pos::Read } else { other });
                self.expr(index, st, line, other);
                self.reread(arr, st, line);
            }
            HExprKind::Interp(pieces) => {
                for p in pieces {
                    if let HPiece::Hole(v, _) = p { self.expr(v, st, line, Pos::Other("written into a string")); }
                }
            }
            HExprKind::Map(pairs) => {
                for (k, v) in pairs { self.expr(k, st, line, other); self.expr(v, st, line, other); }
            }
            // A std.log call's message holes and fields, as a string's.
            HExprKind::LogWrite(w) => {
                for p in &w.message {
                    if let HPiece::Hole(v, _) = p { self.expr(v, st, line, Pos::Other("written in logs")); }
                }
                for (_, v) in &w.fields { self.expr(v, st, line, Pos::Other("written in logs")); }
            }
            HExprKind::IntNeg(x) | HExprKind::FloatNeg(x) | HExprKind::BitNot(x) | HExprKind::Not(x)
            | HExprKind::Some(x) | HExprKind::Field(x, _) => self.expr(x, st, line, other),
            HExprKind::Arith(_, a, b) | HExprKind::Cmp(_, a, b) => {
                self.expr(a, st, line, Pos::Other("compared or computed with"));
                self.expr(b, st, line, Pos::Other("compared or computed with"));
            }
            HExprKind::And(a, b) | HExprKind::Or(a, b) => {
                self.expr(a, st, line, other);
                let mut maybe = st.clone();
                self.expr(b, &mut maybe, line, other);
                *st = join_states(st, &maybe);
            }
            HExprKind::IfElse(c, a, b) => {
                self.expr(c, st, line, other);
                let mut x = st.clone();
                self.expr(a, &mut x, line, other);
                self.expr(b, st, line, other);
                *st = join_states(st, &x);
            }
            HExprKind::Key { map, key } => {
                self.expr(map, st, line, other);
                self.expr(key, st, line, other);
            }
            HExprKind::Push(place, x) | HExprKind::Append(place, x) | HExprKind::Remove(place, x) => {
                self.steps(&place.path, st, line);
                self.expr(x, st, line, other);
            }
            HExprKind::Pop(place) => self.steps(&place.path, st, line),
            HExprKind::Truncate(place, n) => {
                self.steps(&place.path, st, line);
                self.expr(n, st, line, Pos::Read);
            }
            HExprKind::Sort(place, range) => {
                self.steps(&place.path, st, line);
                for n in range.iter().flat_map(|r| r.iter()) {
                    self.expr(n, st, line, Pos::Read);
                }
            }
            HExprKind::WriteBytes { place, at, value, .. } => {
                self.steps(&place.path, st, line);
                if let Some(at) = at {
                    self.expr(at, st, line, other);
                }
                self.expr(value, st, line, other);
                if matches!(self.f.locals[place.local].ty, Ty::Block(_)) {
                    self.write(place.local, st, line);
                }
            }
            HExprKind::Record { spread, fields } => {
                if let Some(s) = spread { self.expr(s, st, line, other); }
                for (_, v) in fields { self.expr(v, st, line, other); }
            }
            HExprKind::Variant { fields, .. } => {
                for (_, v) in fields { self.expr(v, st, line, other); }
            }
            HExprKind::Inline { binds, body, .. } => {
                // Named arguments written out of their parameters' order,
                // and those before a computed function, are bound first, in
                // the order written.
                let reordered = match &body.kind {
                    HExprKind::Call(g, _) => Some(crate::ownership::dump::function_name(&self.prog.fns[*g])),
                    _ => None,
                };
                for (to, v) in binds {
                    match (&reordered, &v.kind) {
                        // A block the argument makes: the call takes it.
                        (Some(_), HExprKind::Call(..) | HExprKind::Builtin(Builtin::BlockAlloc, _)) if matches!(v.ty, Ty::Block(_)) => {
                            self.expr(v, st, line, Pos::Take(&|| How::Assigned("an argument".into())));
                            st.insert(*to, St::Owned);
                        }
                        (Some(g), HExprKind::Local(b)) if matches!(v.ty, Ty::Block(_)) && st.contains_key(b) => {
                            let name = self.name(*b).to_string();
                            self.refuse(Some(*b), format!("`{name}` is a block, so it can't be passed to `{g}` by a named argument written before an earlier parameter's (line {line})"),
                                format!("write `{g}`'s arguments in its parameters' order"));
                        }
                        _ => self.expr(v, st, line, other),
                    }
                }
                self.expr(body, st, line, other);
            }
            HExprKind::Each { arr, init, lambda, .. } => {
                self.expr(arr, st, line, other);
                if let Some(i) = init { self.expr(i, st, line, other); }
                self.lambda(lambda, st, line, true);
            }
            HExprKind::Lambda(l) | HExprKind::MakeFn(l, _) => self.lambda(l, st, line, false),
            HExprKind::Match { scrut, arms } => {
                self.expr(scrut, st, line, other);
                // An arm is reached when every arm before it failed: by its
                // pattern, or by its guard after that guard ran. So each
                // guard's effects carry on to the arms after it.
                let mut fall = st.clone();
                let mut out: Option<State> = None;
                for arm in arms {
                    let mut a = fall.clone();
                    if let Some(g) = &arm.guard {
                        self.expr(g, &mut a, line, other);
                        fall = join_states(&fall, &a);
                    }
                    let after = match &arm.body {
                        HArmBody::Expr(x) => {
                            self.expr(x, &mut a, line, other);
                            if matches!(x.kind, HExprKind::Builtin(Builtin::Panic, _)) { None } else { Some(a) }
                        }
                        HArmBody::Block(b) => self.block(b, a),
                        HArmBody::Valued(b, x) => self.valued(b, x, a, line, other),
                    };
                    out = merge(out, after);
                }
                if let Some(o) = out { *st = o; }
            }
            HExprKind::Try(x) => {
                self.expr(x, st, line, other);
                let snapshot = st.clone();
                self.raise(&snapshot, line, "?", "when `?` passes an error on");
            }
            HExprKind::Fallible { body, value, .. } => {
                self.attempts.push(Attempt { entry: st.clone(), fails: Vec::new() });
                let through = match value {
                    Some(v) => self.valued(body, v, st.clone(), line, pos),
                    None => self.block(body, st.clone()),
                };
                let attempt = self.attempts.pop().expect("pushed above");
                let out = attempt.fails.into_iter().fold(through, |a, b| merge(a, Some(b)));
                if let Some(o) = out { *st = o; }
            }
            HExprKind::Catch { value, handler, .. } => {
                self.expr(value, st, line, other);
                match &**handler {
                    HHandler::Value(v) => {
                        let mut h = st.clone();
                        self.expr(v, &mut h, line, other);
                        *st = join_states(st, &h);
                    }
                    HHandler::Jump(s) => {
                        let _ = self.stmt(s, st.clone());
                    }
                    HHandler::Block(b, x) => {
                        let after = match x {
                            Some(x) => self.valued(b, x, st.clone(), line, other),
                            None => self.block(b, st.clone()),
                        };
                        if let Some(h) = after {
                            *st = join_states(st, &h);
                        }
                    }
                }
            }
            HExprKind::Local(_) | HExprKind::Int(_) | HExprKind::Float(_) | HExprKind::Decimal(_)
            | HExprKind::Bool(_) | HExprKind::Str(_) | HExprKind::ApiDoc(_) | HExprKind::None => {}
        }
    }

    /// A lambda's body, which runs any number of times, perhaps after
    /// this point: a block made in it must be used up in it on every path.
    /// The blocks around it can't be used up in it; the type check
    /// refuses a lambda naming one, and here they are only borrowed.
    /// `inline` is a builtin's lambda, run in this function's frame: the
    /// blocks this function owns around it are still its own at a call
    /// in the body (`owned_at_calls`), which a function value's body, a
    /// function of its own once lowered, doesn't hold.
    fn lambda(&mut self, l: &HLambda, st: &State, line: usize, inline: bool) {
        let mut inner: State = st.iter().map(|(&b, s)| (b, match s {
            St::Owned | St::Lent(_) | St::Passed(..) => St::Borrowed,
            s => s.clone(),
        })).collect();
        let around = if inline {
            let mut a = self.around.clone();
            a.extend(st.iter().filter(|(_, s)| matches!(s, St::Owned | St::Lent(_) | St::Passed(..))).map(|(l, _)| *l));
            std::mem::replace(&mut self.around, a)
        } else {
            std::mem::take(&mut self.around)
        };
        let loops = std::mem::take(&mut self.loops);
        let attempts = std::mem::take(&mut self.attempts);
        let exits = self.facts.exits.len();
        let before = inner.clone();
        self.expr(&l.body, &mut inner, line, Pos::Other("a lambda's value"));
        self.leaks(&inner, line, Some(&before), "when the lambda ends");
        // A way out of the lambda is not one out of the function.
        self.facts.exits.truncate(exits);
        self.loops = loops;
        self.attempts = attempts;
        self.around = around;
    }

    /// Block binding `b`, used as `pos` says.
    fn local(&mut self, b: LocalId, st: &mut State, line: usize, pos: Pos<'_>) {
        let Some(s) = st.get(&b).cloned() else { return };
        let name = self.name(b).to_string();
        match pos {
            Pos::Read => self.used(b, s, line),
            Pos::Take(how) => {
                let how = how();
                match s {
                    St::Owned => {
                        self.facts.events.push((line, b, how.past()));
                        st.insert(b, St::Gone(line, how));
                    }
                    St::Borrowed => self.refuse(Some(b), format!("`{name}` is borrowed: the caller still owns it, so it can't be {} at line {line}", how.past()),
                        "take the block instead: drop `borrow` from the parameter"),
                    St::Lent(at) => self.refuse(Some(b), format!("`{name}` is looped over by the loop at line {at}, so it can't be {} inside it, at line {line}", how.past()),
                        "use it up after the loop ends, or `break` first and use it up after the loop"),
                    St::Passed(at, f) => self.refuse(Some(b), format!("`{name}` is passed to `{f}` at line {at}, so a later argument of that call can't have it {}, at line {line}", how.past()),
                        "pass it once, and use it up only after the call"),
                    St::Gone(at, was) => self.refuse(Some(b), format!("`{name}` is {} at line {line} after it was already {} at line {at}", how.past(), was.past()),
                        "a block is used up once: free it, return it or hand it on on one path only"),
                    St::Maybe(at, was) => self.refuse(Some(b), format!("`{name}` is {} at line {line}, but it may already have been {} at line {at}", how.past(), was.past()),
                        "use it up once on every path"),
                }
            }
            Pos::Printed => self.refuse(Some(b), format!("`{name}` is a block, which can't be printed (line {line})"),
                format!("print its elements: `print(memory.to_array({name}))`")),
            Pos::Other(what) => self.refuse(Some(b), format!("`{name}` is a block, which can't be {what} (line {line}): a block is read, indexed, freed, returned, assigned or passed on"),
                format!("read its elements with `{name}[i]`, or copy them with `memory.to_array({name})`")),
        }
    }
}

/// Whether evaluating `e` may leave the function, or the loop it is in,
/// before it gives a value: `?`, or a `catch` that returns, fails, breaks
/// or continues. A jump in a lambda's body leaves only the lambda, and a
/// `break` or `continue` in a loop inside `e` only that loop.
fn leaves(e: &HExpr) -> bool {
    use crate::visit::by_ref::{walk_block, walk_expr, Node};
    // Jumps that stay inside `e`, by address.
    let mut inner: std::collections::HashSet<*const ()> = std::collections::HashSet::new();
    walk_expr(e, &mut |n| match n {
        Node::Expr(HExpr { kind: HExprKind::Lambda(l) | HExprKind::MakeFn(l, _), .. }) | Node::Expr(HExpr { kind: HExprKind::Each { lambda: l, .. }, .. }) => {
            walk_expr(&l.body, &mut |m| {
                inner.insert(match m {
                    Node::Expr(x) => x as *const HExpr as *const (),
                    Node::Stmt(s) => s as *const HStmt as *const (),
                });
            });
        }
        Node::Stmt(HStmt { kind: HStmtKind::While { body, .. } | HStmtKind::ForRange { body, .. } | HStmtKind::ForArray { body, .. }, .. }) => {
            walk_block(body, &mut |m| {
                if let Node::Stmt(s @ HStmt { kind: HStmtKind::Break | HStmtKind::Continue, .. }) = m {
                    inner.insert(s as *const HStmt as *const ());
                }
            });
        }
        _ => {}
    });
    let mut found = false;
    walk_expr(e, &mut |n| {
        found |= match n {
            Node::Expr(x @ HExpr { kind: HExprKind::Try(_), .. }) => !inner.contains(&(x as *const HExpr as *const ())),
            Node::Stmt(s @ HStmt { kind: HStmtKind::Return(_) | HStmtKind::Raise(_) | HStmtKind::Break | HStmtKind::Continue, .. }) => {
                !inner.contains(&(s as *const HStmt as *const ()))
            }
            _ => false,
        };
    });
    found
}

fn merge(a: Option<State>, b: Option<State>) -> Option<State> {
    match (a, b) {
        (Some(a), Some(b)) => Some(join_states(&a, &b)),
        (a, None) => a,
        (None, b) => b,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joining_paths_keeps_what_every_path_agrees_on() {
        let gone = |line| St::Gone(line, How::Freed);
        assert_eq!(join(&St::Owned, &St::Owned), St::Owned);
        assert_eq!(join(&St::Borrowed, &St::Borrowed), St::Borrowed);
        assert_eq!(join(&gone(4), &gone(9)), gone(4), "used up on both paths: the first line is named");
        assert_eq!(join(&gone(9), &gone(4)), gone(4));
        assert_eq!(join(&St::Owned, &gone(4)), St::Maybe(4, How::Freed), "used up on one path only");
        assert_eq!(join(&gone(4), &St::Owned), St::Maybe(4, How::Freed));
        assert_eq!(join(&St::Maybe(3, How::Returned), &St::Owned), St::Maybe(3, How::Returned));
    }

    #[test]
    fn a_binding_only_one_path_declared_is_dropped_at_the_join() {
        let a: State = [(0, St::Owned), (1, St::Owned)].into_iter().collect();
        let b: State = [(0, St::Gone(2, How::Freed))].into_iter().collect();
        let joined = join_states(&a, &b);
        assert_eq!(joined.len(), 1);
        assert_eq!(joined[&0], St::Maybe(2, How::Freed));
    }
}
