//! Module constants (ADR 0116): `const NAME = value` at the top level.
//!
//! A constant's value is computed when compiling, from literals, other
//! constants (of its module, imported by name, or `m.NAME`) and operators,
//! with the arithmetic of a running program; anything that would panic
//! there (overflow, division by zero, a shift outside the width) is a
//! compile error here. A use of a constant is its value written in place,
//! so the generated C holds no global and no initialization runs.

use super::*;

/// A computed constant.
#[derive(Clone, Debug)]
enum V {
    Int(i64),
    Float(f64),
    Bool(bool),
    Str(String),
}

impl V {
    fn ty(&self) -> Ty {
        match self {
            V::Int(_) => Ty::Int,
            V::Float(_) => Ty::Float,
            V::Bool(_) => Ty::Bool,
            V::Str(_) => Ty::Str,
        }
    }
}

/// The most text constants may write in place, over all their uses: a
/// use copies its value, so a long text read many times is refused rather
/// than copied without end.
const TEXT_IN_PLACE: usize = 16 << 20;

/// One constant to compute: its module and declaration.
pub(crate) type ConstSite<'a> = (usize, &'a ast::ConstDecl);

/// The state of each constant while computing them.
#[derive(Clone)]
enum State {
    Waiting,
    Computing,
    Done(Option<V>),
}

/// The names a module's constants see: its own and those it imports by
/// name (`scopes`), and the modules it imports whole (`qualified`).
pub(crate) struct ConstScopes<'a> {
    pub(crate) scopes: &'a [HashMap<String, usize>],
    pub(crate) qualified: &'a [HashMap<String, ModuleScope>],
}

impl Checker<'_> {
    /// Computes every constant of `sites`, numbered as listed, into
    /// `self.consts`, reporting each that can't be. Each is computed after
    /// the constants it reads, in an order found without recursion, so a
    /// long chain of constants needs no deeper stack than one of them.
    pub(crate) fn fold_constants(&mut self, sites: &[ConstSite<'_>], names: &ConstScopes<'_>) {
        let saved = self.current_module;
        for &(module, decl) in sites {
            if fastc_syntax::module_symbols::BUILTIN_FUNCTIONS.contains(&decl.name.as_str()) {
                self.current_module = module;
                self.err(decl.name_span, format!("a constant can't be named like the builtin `{}`", decl.name), "rename the constant");
            }
        }
        let reads: Vec<Vec<Read<'_>>> = sites.iter().map(|&(module, decl)| {
            let mut out = Vec::new();
            reads_of(&decl.value, module, names, &mut out);
            out
        }).collect();
        let mut states = vec![State::Waiting; sites.len()];
        let mut failed = vec![false; sites.len()];
        for g in self.const_order(sites, &reads, &mut failed) {
            self.constant(g, sites, names, &mut states, failed[g]);
        }
        self.current_module = saved;
        self.consts = states.into_iter().map(|s| match s {
            State::Done(Some(v)) => Some((literal(&v), v.ty())),
            _ => None,
        }).collect();
    }

    /// The order to compute constants in: each after those it reads,
    /// found depth first with a stack of its own. A constant that reads
    /// itself, through others or not, is reported once and fails with
    /// every constant on the way.
    fn const_order(&mut self, sites: &[ConstSite<'_>], reads: &[Vec<Read<'_>>], failed: &mut [bool]) -> Vec<usize> {
        #[derive(Clone, Copy, PartialEq)]
        enum Mark { New, Open, Closed }
        let mut mark = vec![Mark::New; sites.len()];
        let mut order = Vec::with_capacity(sites.len());
        for root in 0..sites.len() {
            if mark[root] != Mark::New {
                continue;
            }
            mark[root] = Mark::Open;
            // Each open constant, with the next of its reads to follow.
            let mut stack = vec![(root, 0usize)];
            while let Some(top) = stack.last_mut() {
                let (g, next) = *top;
                let Some(read) = reads[g].get(next) else {
                    mark[g] = Mark::Closed;
                    order.push(g);
                    stack.pop();
                    continue;
                };
                top.1 += 1;
                match mark[read.target] {
                    Mark::New => {
                        mark[read.target] = Mark::Open;
                        stack.push((read.target, 0));
                    }
                    Mark::Open => {
                        self.current_module = sites[g].0;
                        self.err(read.span, format!("constant `{}` depends on itself", read.name), "compute it from literals and other constants");
                        let from = stack.iter().position(|&(x, _)| x == read.target).unwrap_or(0);
                        for &(x, _) in &stack[from..] {
                            failed[x] = true;
                        }
                    }
                    Mark::Closed => {}
                }
            }
        }
        order
    }

    /// Computes constant `g`, whose reads are computed; one that `failed`
    /// is checked for its own errors and has no value.
    fn constant(&mut self, g: usize, sites: &[ConstSite<'_>], names: &ConstScopes<'_>, states: &mut [State], failed: bool) -> Option<V> {
        let (module, decl) = sites[g];
        states[g] = State::Computing;
        let mut eval = Eval { names, states, module };
        let v = self.eval(&mut eval, &decl.value);
        let v = v.and_then(|v| {
            self.current_module = module;
            let declared = decl.ty.as_ref().map(|t| (t, self.const_type(t)));
            match declared {
                Some((_, None)) => None,
                Some((t, Some(want))) if want != v.ty() => {
                    let help = match (&want, &v) {
                        (Ty::Float, V::Int(n)) => format!("write `{n}.0`"),
                        _ => String::new(),
                    };
                    self.err(t.span().to(decl.value.span), format!("expected {}, found {} (`{}` is declared as {})", want.name(), v.ty().name(), decl.name, want.name()), help);
                    None
                }
                _ => Some(v),
            }
        });
        let v = v.filter(|_| !failed);
        states[g] = State::Done(v.clone());
        v
    }

    /// A constant's declared type: int, float, bool or str.
    fn const_type(&mut self, t: &ast::TypeExpr) -> Option<Ty> {
        match t {
            ast::TypeExpr::Name(n, _) if matches!(n.as_str(), "int" | "float" | "bool" | "str") => Some(self.resolve_type(t)),
            _ => {
                self.err(t.span(), "a constant is an int, float, bool or str", "compute other values in a function");
                None
            }
        }
    }

    fn eval(&mut self, ev: &mut Eval<'_>, e: &Expr) -> Option<V> {
        let module = ev.module;
        let refuse = |c: &mut Self, msg: String| {
            c.current_module = module;
            c.err(e.span, msg, "a constant's value is computed when compiling, from literals, other constants and operators");
            None
        };
        match &e.kind {
            ExprKind::Int(v) => match i64::try_from(*v) {
                Ok(v) => Some(V::Int(v)),
                Err(_) => refuse(self, format!("{v} doesn't fit in an int")),
            },
            ExprKind::Float(v) => Some(V::Float(*v)),
            ExprKind::Bool(b) => Some(V::Bool(*b)),
            ExprKind::Str(parts) => {
                let mut s = String::new();
                for p in parts {
                    match p {
                        ast::StrPart::Lit(t) => s.push_str(t),
                        ast::StrPart::Hole(..) => return refuse(self, "a constant string has no `{…}` holes".into()),
                    }
                }
                Some(V::Str(s))
            }
            ExprKind::Name(n) => match ev.names.scopes.get(module).and_then(|s| s.get(n)) {
                Some(&g) => self.reference(ev, g),
                None => refuse(self, format!("`{n}` is not a constant")),
            },
            ExprKind::Field { base, name, .. } => {
                let found = match &base.kind {
                    ExprKind::Name(alias) => ev.names.qualified.get(module).and_then(|q| q.get(alias)).map(|m| m.consts.get(name).copied()),
                    _ => None,
                };
                match found {
                    Some(Some(g)) => self.reference(ev, g),
                    Some(None) => refuse(self, format!("`{}` is not a constant its module exports", name)),
                    None => refuse(self, "a constant's value can't read a field".into()),
                }
            }
            ExprKind::Unary(op, x) => {
                let v = self.eval(ev, x)?;
                match (op, v) {
                    (UnOp::Neg, V::Int(a)) => a.checked_neg().map(V::Int).or_else(|| refuse(self, format!("integer overflow: -({a})"))),
                    (UnOp::Neg, V::Float(a)) => Some(V::Float(-a)),
                    (UnOp::Not, V::Bool(a)) => Some(V::Bool(!a)),
                    (UnOp::BitNot, V::Int(a)) => Some(V::Int(!a)),
                    (op, v) => {
                        let sym = match op { UnOp::Neg => "-", UnOp::Not => "not", UnOp::BitNot => "~" };
                        refuse(self, format!("`{sym}` doesn't apply to {}", v.ty().name()))
                    }
                }
            }
            ExprKind::Binary(op, a, b) => {
                let l = self.eval(ev, a)?;
                let r = self.eval(ev, b)?;
                match binary(*op, &l, &r) {
                    Ok(v) => Some(v),
                    Err(msg) => refuse(self, msg),
                }
            }
            _ => refuse(self, "this can't be computed when compiling".into()),
        }
    }

    /// A read of constant `g`, computed before this one (`const_order`);
    /// one that failed, or reads itself, has no value and is reported
    /// where it is.
    fn reference(&self, ev: &Eval<'_>, g: usize) -> Option<V> {
        match &ev.states[g] {
            State::Done(v) => v.clone(),
            State::Waiting | State::Computing => None,
        }
    }

    /// The computed constants of `sites`, for tools (`fastc symbols`).
    pub(crate) fn hir_constants(&mut self, sites: &[ConstSite<'_>]) -> Vec<crate::hir::HConst> {
        let saved = self.current_module;
        let mut out = Vec::new();
        for (g, &(module, decl)) in sites.iter().enumerate() {
            if let Some((value, ty)) = self.consts.get(g).cloned().flatten() {
                self.current_module = module;
                out.push(crate::hir::HConst { name: decl.name.clone(), module, line: self.line(decl.name_span), ty, value });
            }
        }
        self.current_module = saved;
        out
    }

    /// A use of constant `g` at `span`: its value in place. Text is
    /// counted toward `TEXT_IN_PLACE`.
    pub(crate) fn const_expr(&mut self, g: usize, span: Span) -> HExpr {
        let text = match self.consts.get(g) {
            Some(Some((HExprKind::Str(s), _))) => s.len(),
            _ => 0,
        };
        if text > 0 {
            self.const_text = self.const_text.saturating_add(text);
            if self.const_text > TEXT_IN_PLACE {
                // Reported once: the uses after it are refused quietly.
                if self.const_text - text <= TEXT_IN_PLACE {
                    self.err(span, format!("constants write more than {} MiB of text in place by here", TEXT_IN_PLACE >> 20),
                        "return a long text from a function, whose callers share it");
                }
                return HExpr { kind: HExprKind::Int(0), ty: Ty::Error };
            }
        }
        match self.consts.get(g).cloned().flatten() {
            Some((kind, ty)) => HExpr { kind, ty },
            None => HExpr { kind: HExprKind::Int(0), ty: Ty::Error },
        }
    }

    /// The constants of a one-file program, checked like a module's.
    pub(crate) fn file_constants(&mut self, prog: &ast::Program) {
        let mut scope = HashMap::new();
        for (g, c) in prog.consts.iter().enumerate() {
            let taken = self.fn_index.contains_key(&c.name) || self.type_ids.contains_key(&c.name) || self.ctors.contains_key(&c.name);
            if taken || scope.contains_key(&c.name) {
                self.err(c.name_span, format!("`{}` is defined twice", c.name), "rename one of them");
            } else {
                scope.insert(c.name.clone(), g);
            }
        }
        let sites: Vec<ConstSite<'_>> = prog.consts.iter().map(|c| (0, c)).collect();
        let scopes = [scope.clone()];
        let qualified = [HashMap::new()];
        self.fold_constants(&sites, &ConstScopes { scopes: &scopes, qualified: &qualified });
        self.const_index = scope;
    }
}

/// Where a computation is: the names constants see, their states, and
/// the module whose names it reads.
struct Eval<'s> {
    names: &'s ConstScopes<'s>,
    states: &'s mut [State],
    module: usize,
}

/// A read of a constant by another: which, the name written and where.
struct Read<'a> {
    target: usize,
    name: &'a str,
    span: Span,
}

/// The constants `e` reads, in the order written, found as `eval` finds
/// them; a name that isn't a constant is `eval`'s to report.
fn reads_of<'a>(e: &'a Expr, module: usize, names: &ConstScopes<'_>, out: &mut Vec<Read<'a>>) {
    match &e.kind {
        ExprKind::Name(n) => {
            if let Some(&g) = names.scopes.get(module).and_then(|s| s.get(n)) {
                out.push(Read { target: g, name: n, span: e.span });
            }
        }
        ExprKind::Field { base, name, .. } => {
            if let ExprKind::Name(alias) = &base.kind {
                if let Some(&g) = names.qualified.get(module).and_then(|q| q.get(alias)).and_then(|m| m.consts.get(name)) {
                    out.push(Read { target: g, name, span: e.span });
                }
            }
        }
        ExprKind::Unary(_, x) => reads_of(x, module, names, out),
        ExprKind::Binary(_, a, b) => {
            reads_of(a, module, names, out);
            reads_of(b, module, names, out);
        }
        _ => {}
    }
}

/// A computed value as the literal the checker gives a use.
fn literal(v: &V) -> HExprKind {
    match v {
        V::Int(n) => HExprKind::Int(*n),
        V::Float(f) => HExprKind::Float(*f),
        V::Bool(b) => HExprKind::Bool(*b),
        V::Str(s) => HExprKind::Str(s.clone()),
    }
}

/// `l op r`, with a running program's arithmetic: what would panic
/// there is an error here.
fn binary(op: BinOp, l: &V, r: &V) -> Result<V, String> {
    use BinOp::*;
    let sym = op.text();
    let overflow = || format!("integer overflow computing `{sym}` in a constant");
    let finite = |f: f64| if f.is_finite() { Ok(V::Float(f)) } else { Err(format!("`{sym}` gives {f} here; a constant float is finite")) };
    Ok(match (op, l, r) {
        (Add, V::Int(a), V::Int(b)) => V::Int(a.checked_add(*b).ok_or_else(overflow)?),
        (Sub, V::Int(a), V::Int(b)) => V::Int(a.checked_sub(*b).ok_or_else(overflow)?),
        (Mul, V::Int(a), V::Int(b)) => V::Int(a.checked_mul(*b).ok_or_else(overflow)?),
        (Div, V::Int(a), V::Int(b)) => finite(*a as f64 / *b as f64)?,
        (IntDiv | Mod, V::Int(_), V::Int(0)) => return Err(format!("integer {} by zero in a constant", if op == IntDiv { "division" } else { "remainder" })),
        (IntDiv, V::Int(a), V::Int(b)) => V::Int(a.checked_div_euclid(*b).ok_or_else(overflow)?),
        (Mod, V::Int(_), V::Int(-1)) => V::Int(0),
        (Mod, V::Int(a), V::Int(b)) => V::Int(a.rem_euclid(*b)),
        (Add, V::Float(a), V::Float(b)) => finite(a + b)?,
        (Sub, V::Float(a), V::Float(b)) => finite(a - b)?,
        (Mul, V::Float(a), V::Float(b)) => finite(a * b)?,
        (Div, V::Float(a), V::Float(b)) => finite(a / b)?,
        (BitAnd, V::Int(a), V::Int(b)) => V::Int(a & b),
        (BitOr, V::Int(a), V::Int(b)) => V::Int(a | b),
        (BitXor, V::Int(a), V::Int(b)) => V::Int(a ^ b),
        (Shl | Shr, V::Int(_), V::Int(n)) if !(0..64).contains(n) => return Err(format!("shift amount {n} is outside 0 to 63")),
        (Shl, V::Int(a), V::Int(n)) => V::Int(((*a as u64) << n) as i64),
        (Shr, V::Int(a), V::Int(n)) => V::Int(a >> n),
        (And, V::Bool(a), V::Bool(b)) => V::Bool(*a && *b),
        (Or, V::Bool(a), V::Bool(b)) => V::Bool(*a || *b),
        (Eq | Ne, a, b) if a.ty() == b.ty() => {
            let same = match (a, b) {
                (V::Int(x), V::Int(y)) => x == y,
                (V::Float(x), V::Float(y)) => x == y,
                (V::Bool(x), V::Bool(y)) => x == y,
                (V::Str(x), V::Str(y)) => x == y,
                _ => false,
            };
            V::Bool(same == (op == Eq))
        }
        (Lt | Le | Gt | Ge, V::Int(a), V::Int(b)) => V::Bool(compare(op, a.cmp(b))),
        (Lt | Le | Gt | Ge, V::Float(a), V::Float(b)) => V::Bool(a.partial_cmp(b).is_some_and(|o| compare(op, o))),
        (_, a, b) if a.ty() != b.ty() && matches!((a, b), (V::Int(_), V::Float(_)) | (V::Float(_), V::Int(_))) =>
            return Err(format!("`{sym}` needs both sides of one type, not {} and {}: write a float literal with a `.`", a.ty().name(), b.ty().name())),
        (_, a, b) => return Err(format!("`{sym}` doesn't apply to {} and {} in a constant", a.ty().name(), b.ty().name())),
    })
}

fn compare(op: BinOp, o: std::cmp::Ordering) -> bool {
    use std::cmp::Ordering::*;
    match op {
        BinOp::Lt => o == Less,
        BinOp::Le => o != Greater,
        BinOp::Gt => o == Greater,
        _ => o != Less,
    }
}
