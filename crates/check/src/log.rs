//! std.log's calls (ADR 0063 sections 1, 2 and 4) and the holes of a
//! `panic` message (section 9): what may be written in operational
//! diagnostics, checked where it's written.
use super::*;
use crate::args::Args;
use crate::builtins::Known;
use crate::route::literal;
use fastc_syntax::ast::{ArmBody, Handler};

/// An event's fields, by key, and where it was first written.
pub(crate) type Schema = (Vec<(String, Ty)>, FnSite);

/// The level of each std.log function, as std.log numbers them.
const LEVELS: [(Known, i64); 4] = [(Known::LogDebug, 0), (Known::LogInfo, 1), (Known::LogWarn, 2), (Known::LogError, 3)];

/// What a failed `assert` shows in place of a value made from a `Secret`.
pub(crate) const NO_SECRET: &str = "a secret value, which can't be shown";

impl Checker<'_> {
    /// The level of std.log's function `idx`, when it's one of them.
    pub(crate) fn log_level(&self, idx: usize) -> Option<i64> {
        let k = self.known_as(idx)?;
        LEVELS.iter().find(|(l, _)| *l == k).map(|&(_, n)| n)
    }

    /// `log.info("charging {account.id} {amount}", event: "payment.charge")`:
    /// written as `if enabled(1, module) then write(…) else skip()`, so a
    /// call below its level evaluates nothing.
    pub(crate) fn log_call(&mut self, cx: &mut FnCx, level: i64, recv: Option<HExpr>, given: &Args, span: Span) -> (HExprKind, Ty) {
        let err = (HExprKind::Int(0), Ty::Error);
        let usage = "like `log.info(\"charging {amount}\")`, or with a stable name, `log.info(\"charging {amount}\", event: \"payment.charge\")`";
        let (Some(message), None, [_]) = (given.positional.first(), recv, given.positional.as_slice()) else {
            self.err(span, "a log call takes its message, a string written out", usage);
            return err;
        };
        let ExprKind::Str(parts) = &message.kind else {
            self.expr(cx, message, None);
            self.err(message.span, "a log message is a string written out: it names the event, so it's the same on every line", "put the values in its holes: `log.info(\"refused {reason}\")`");
            return err;
        };
        let mut event = None;
        for n in &given.named {
            match (n.label, literal(n.value)) {
                ("event", Some(name)) if is_event_name(&name) => event = Some(name),
                ("event", _) => {
                    self.err(n.span, "an event name is lowercase words joined by dots, written out", "like `event: \"payment.charge.started\"`");
                    return err;
                }
                (label, _) => {
                    self.err(n.span, format!("a log call takes its message and `event:`, not `{label}:`"), usage);
                    return err;
                }
            }
        }
        let mut pieces = Vec::new();
        let mut template = String::new();
        let mut fields: Vec<(String, HExpr)> = Vec::new();
        for p in parts {
            match p {
                StrPart::Lit(s) => {
                    template.push_str(s);
                    pieces.push(HPiece::Lit(s.clone()));
                }
                StrPart::Hole(h, spec) => {
                    let Some(key) = hole_path(h) else {
                        self.expr(cx, h, None);
                        self.err(h.span, "a log field is a name or a field path", "name it first: `reason = e.message`, then `{reason}`: the name is the field's key");
                        return err;
                    };
                    let v = self.expr(cx, h, None);
                    self.printable(&v, h.span);
                    if !self.loggable(h, &v) {
                        return err;
                    }
                    template.push_str(&format!("{{{key}}}"));
                    pieces.push(HPiece::Hole(v.clone(), *spec));
                    if !fields.iter().any(|(k, _)| *k == key) {
                        fields.push((key, v));
                    }
                }
            }
        }
        let module = self.module_name(self.current_module);
        let event = event.unwrap_or_else(|| template.clone());
        let site = FnSite { span, module: self.current_module };
        self.check_schema(&module, &event, &fields, site);
        let (Some(enabled), Some(skip)) = (self.known(Known::LogEnabled), self.known(Known::LogSkip)) else {
            return err;
        };
        let at = self.site_text(site);
        let listed = LogEvent { event: event.clone(), module: module.clone(), level, at: at.clone(), template,
            fields: fields.iter().map(|(k, v)| LogField { key: k.clone(), ty: v.ty.name(), json: json_kind(&v.ty) }).collect() };
        if !self.log_sites.contains(&listed) {
            self.log_sites.push(listed);
        }
        let args = vec![HExpr { kind: HExprKind::Int(level), ty: Ty::Int }, HExpr { kind: HExprKind::Str(module.clone().into()), ty: Ty::Str }];
        let cond = HExpr { kind: HExprKind::Call(enabled, args), ty: Ty::Bool };
        let write = LogWrite { level, event, module, at, message: pieces, fields };
        let then = HExpr { kind: HExprKind::LogWrite(Box::new(write)), ty: Ty::Unit };
        let els = HExpr { kind: HExprKind::Call(skip, Vec::new()), ty: Ty::Unit };
        (HExprKind::IfElse(Box::new(cond), Box::new(then), Box::new(els)), Ty::Unit)
    }

    /// `s.reveal()` (and `reveal(s)`, checked here as that): the secret's
    /// field, read in place and borrowed like any field read. `None` when
    /// the call isn't one of those, to be checked as a call.
    pub(crate) fn reveal_call(&mut self, cx: &mut FnCx, idx: usize, name: &str, recv: &mut Option<HExpr>, given: &Args, span: Span) -> Option<(HExprKind, Ty)> {
        if recv.is_none() {
            let [first] = given.positional.as_slice() else { return None };
            if !given.named.is_empty() {
                return None;
            }
            let v = self.expr(cx, first, None);
            let alone = Args { positional: Vec::new(), named: Vec::new(), expected: given.expected.clone(), targs: None, first: false };
            return Some(self.call_resolved(cx, idx, name, Some(v), &alone, span));
        }
        let secret = recv.as_ref()?;
        if !given.positional.is_empty() || !given.named.is_empty() || !self.is_known_type(&secret.ty, crate::builtins::KnownType::Secret) {
            return None;
        }
        let (i, ty) = self.field_lookup(&secret.ty, "value")?;
        Some((HExprKind::Field(Box::new(recv.take()?), i), ty))
    }

    /// Whether hole `h`, checked as `v`, may be written in operational
    /// diagnostics: its type is `Log`, and so is every value its path
    /// passes through, so taking a value out of one is a named step.
    pub(crate) fn loggable(&mut self, h: &Expr, v: &HExpr) -> bool {
        if v.ty.has_error() {
            return true;
        }
        for t in read_through(h, v).into_iter().rev() {
            if self.missing_bounds(&t, bound::LOG).is_some() {
                let path = hole_path(h).unwrap_or_else(|| self.files[self.current_module].text.get(h.span.start as usize..h.span.end as usize).unwrap_or("this").to_string());
                let help = match &h.kind {
                    // The part itself can be logged: taking it out is the
                    // named step ADR 0063 asks for, so show it.
                    ExprKind::Field { name, .. } if name.parse::<usize>().is_err() && (self.missing_bounds(&v.ty, bound::LOG).is_none() || v.ty.has_error()) => format!(
                        "{}, so a log line takes nothing out of it by itself: name the part first, `{name} = {path}`, then write `{{{name}}}`",
                        self.gives_up_why(&t, bound::LOG).unwrap_or_else(|| format!("{} isn't `Log`", t.name()))),
                    _ if self.missing_bounds(&v.ty, bound::LOG).is_none() => format!(
                        "{}, so a log line takes nothing out of it by itself: name the value first, `value = {path}`, then write `{{value}}`",
                        self.gives_up_why(&t, bound::LOG).unwrap_or_else(|| format!("{} isn't `Log`", t.name()))),
                    _ => self.missing_help(&v.ty, bound::LOG),
                };
                self.err(h.span, format!("`{path}` is read out of {}, which isn't written in logs", t.name()), help);
                return false;
            }
        }
        if self.missing_bounds(&v.ty, bound::LOG).is_some() && v.ty != Ty::Unit {
            self.err(h.span, format!("{} isn't written in logs", v.ty.name()), self.missing_help(&v.ty, bound::LOG));
            return false;
        }
        true
    }

    /// Whether `h`, checked as `v`, is read out of a type declared `without(Log)`.
    fn reads_unlogged(&self, h: &Expr, v: &HExpr) -> bool {
        read_through(h, v).iter().any(|t| match t {
            Ty::Record(r) | Ty::Sum(r) => self.type_without.get(r.id).is_some_and(|w| w & bound::LOG != 0),
            _ => false,
        })
    }

    /// A `panic` message, or a value shown in one, checked as `checked`: it
    /// goes to operational diagnostics, so what it is written from must be
    /// `Log` (section 9). A string written out is looked into, as an
    /// `assert`'s own message is a hole of its report.
    pub(crate) fn check_panic_holes(&mut self, cx: &FnCx, message: &Expr, checked: &HExpr) {
        // `assert load().email == "x"` shows a name bound to the side: the
        // rule is about what was written.
        let side = match &checked.kind {
            HExprKind::Local(l) => cx.asserted.iter().find(|(id, ..)| id == l),
            _ => None,
        };
        let (h, v) = side.map_or((message, checked), |(_, h, v)| (h, v));
        if let ExprKind::Str(_) = &h.kind {
            for (h, v) in holes(h, v) {
                self.check_panic_holes(cx, h, v);
            }
            return;
        }
        let before = self.diags.len();
        for (h, v) in given(h, v) {
            self.check_panic_holes(cx, h, v);
        }
        if self.diags.len() > before {
            return;
        }
        // A test's `assert v.balance == 5` names the part it reads, and
        // what it prints goes to who runs the tests: the part's own type
        // decides. A value that isn't `Log` itself is refused there too,
        // and a part of a type declared `without(Log)`: test output is
        // kept by CI, and its author said it holds what no log may.
        if cx.test && self.missing_bounds(&v.ty, bound::LOG).is_none() && !self.reads_unlogged(h, v) {
            return;
        }
        if !self.loggable(h, v) {
            for d in &mut self.diags[before..] {
                d.help = d.help.take().map(|t| t.replace("so a log line takes", "so a panic's or an `assert`'s message takes"));
            }
        }
    }

    /// Whether an `assert` comparison operand `checked` references a
    /// `Secret[T]` (directly or through a compiler-bound `_assert_left` /
    /// `_assert_right` local in `cx.asserted`), so its failure diagnostic
    /// must redact the value rather than printing the revealed secret.
    pub(crate) fn assert_touches_secret(&self, cx: &FnCx, checked: &HExpr) -> bool {
        if checked.ty.has_error() {
            return false;
        }
        let target = match &checked.kind {
            HExprKind::Local(id) => cx.asserted.iter().find(|(l, ..)| l == id).map_or(checked, |(_, _, v)| v),
            _ => checked,
        };
        let mut touches_secret = false;
        crate::visit::by_ref::walk_expr(target, &mut |n| {
            if let crate::visit::by_ref::Node::Expr(e) = n {
                if self.is_known_type(&e.ty, crate::builtins::KnownType::Secret) || e.ty.is_secret(&self.types) {
                    touches_secret = true;
                }
            }
        });
        touches_secret
    }

    /// Checks a compiler-synthesized `assert` panic message string: custom
    /// message holes and ordinary comparison operands keep full `Log`
    /// enforcement via `check_panic_holes`. When either side of a comparison
    /// touches a `Secret[T]` (for example through `.reveal()`), neither side
    /// is shown: a failed `!=` says they are equal.
    pub(crate) fn check_assert_panic_message(&mut self, cx: &mut FnCx, parts: &[StrPart]) -> HExpr {
        let checked: Vec<Option<HExpr>> = parts.iter().map(|p| match p {
            StrPart::Lit(_) => None,
            // `assert x == none` (ADR 0133): it has no type of its own.
            StrPart::Hole(h, _) if matches!(h.kind, ExprKind::None) => None,
            StrPart::Hole(h, _) => Some(self.expr(cx, h, None)),
        }).collect();
        let side = |k: usize| k > 0 && matches!(&parts[k - 1], StrPart::Lit(s) if s == "\n  left:  " || s == "\n  right: ");
        let secret = checked.iter().enumerate().any(|(k, v)| v.as_ref().is_some_and(|v| side(k) && self.assert_touches_secret(cx, v)));
        // Asking only whether a value is there works for any `T?`, so one
        // that can't be shown is named by its type.
        let presence = parts.iter().zip(&checked).any(|(p, v)| matches!(p, StrPart::Hole(..)) && v.is_none());
        let mut pieces = Vec::new();
        for (k, (p, v)) in parts.iter().zip(checked).enumerate() {
            match (p, v) {
                (StrPart::Hole(..), Some(_)) if secret && side(k) => pieces.push(HPiece::Lit(NO_SECRET.into())),
                (StrPart::Hole(h, spec), Some(v)) => {
                    let before = self.diags.len();
                    self.printable(&v, h.span);
                    if !v.ty.has_error() {
                        self.check_panic_holes(cx, h, &v);
                    }
                    if presence && side(k) && !v.ty.has_error() && self.diags.len() > before {
                        self.diags.truncate(before);
                        pieces.push(HPiece::Lit(format!("a value of type {}, which can't be shown", v.ty.name())));
                        continue;
                    }
                    pieces.push(HPiece::Hole(v, *spec));
                }
                (StrPart::Lit(s), _) => pieces.push(HPiece::Lit(s.clone())),
                (StrPart::Hole(..), None) => pieces.push(HPiece::Lit("none".into())),
            }
        }
        HExpr { kind: HExprKind::Interp(pieces), ty: Ty::Str }
    }

    /// Calls naming the same event write the same fields (section 4).
    fn check_schema(&mut self, module: &str, event: &str, fields: &[(String, HExpr)], site: FnSite) {
        let schema: Vec<(String, Ty)> = fields.iter().map(|(k, v)| (k.clone(), v.ty.clone())).collect();
        let key = (module.to_string(), event.to_string());
        match self.log_events.get(&key) {
            None => {
                self.log_events.insert(key, (schema, site));
            }
            Some((first, at)) if *first != schema => {
                let shown = |s: &[(String, Ty)]| s.iter().map(|(k, t)| format!("{k}: {}", t.name())).collect::<Vec<_>>().join(", ");
                let msg = format!("event `{event}` is written with ({}) here and ({}) at {}", shown(&schema), shown(first), self.site_text(*at));
                self.err(site.span, msg, "give the calls the same fields, or each its own `event:` name");
            }
            Some(_) => {}
        }
    }

    /// `billing` for billing.fc, `std.http` for std's.
    fn module_name(&self, module: usize) -> String {
        let path = std::path::Path::new(&self.files[module].path);
        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("main");
        if fastc_syntax::std_library::is_std(path) { format!("std.{stem}") } else { stem.to_string() }
    }
}

/// How std/log.c writes a field of type `t`.
fn json_kind(t: &Ty) -> &'static str {
    match t {
        Ty::Int | Ty::Fixed(_) => "integer",
        Ty::Float => "float",
        Ty::Bool => "boolean",
        _ => "string",
    }
}

/// The types whose fields `h`, checked as `v`, is read out of, through an
/// index, a slice, `?` and `catch` too: each gives what it read as it is.
/// Where the path starts at a value written there, a branch, an array's
/// item or a record's field, it goes on through the part it takes.
/// `s.reveal()` is a field when checked, but a named step (ADR 0063) as
/// written, so it ends the path, as any call does.
fn read_through(h: &Expr, v: &HExpr) -> Vec<Ty> {
    let mut types = Vec::new();
    read_from(h, v, Vec::new(), &mut types);
    types
}

/// A step a path takes out of the value before it.
#[derive(Clone, Copy, PartialEq)]
enum Step {
    Field(usize),
    /// Any item: which one an index names is known when it runs.
    Item,
}

/// `read_through` of `h`, of which only the part `path` names, its last
/// step first, is used.
fn read_from<'e>(mut h: &'e Expr, mut v: &'e HExpr, mut path: Vec<Step>, types: &mut Vec<Ty>) {
    loop {
        let next: (&Expr, &HExpr) = match (&h.kind, &v.kind) {
            (_, HExprKind::Some(inner)) => (h, inner),
            (ExprKind::Field { base: from, .. }, HExprKind::Field(base, i)) => {
                types.push(base.ty.clone());
                path.push(Step::Field(*i));
                (from, base)
            }
            (ExprKind::Index(from, _), HExprKind::Index { arr: base, .. } | HExprKind::Key { map: base, .. }) => {
                path.push(Step::Item);
                (from, base)
            }
            (ExprKind::Try(from), HExprKind::Try(base)) => (from, base),
            (ExprKind::Catch { value: from, .. }, HExprKind::Catch { value: base, .. }) => {
                for (h, v) in given(h, v) {
                    read_from(h, v, path.clone(), types);
                }
                (from, base)
            }
            (ExprKind::Index(from, _) | ExprKind::Slice { base: from, .. }, HExprKind::Builtin(_, args)) if !args.is_empty() => (from, &args[0]),
            (ExprKind::Str(_), HExprKind::Interp(_)) => {
                for (h, v) in holes(h, v) {
                    read_from(h, v, Vec::new(), types);
                }
                return;
            }
            (ExprKind::IfElse(..) | ExprKind::Match { .. }, _) => {
                for (h, v) in given(h, v) {
                    read_from(h, v, path.clone(), types);
                }
                return;
            }
            (ExprKind::Map(hs), HExprKind::Map(vs)) if path.last() == Some(&Step::Item) => {
                path.pop();
                for ((_, h), (_, v)) in hs.iter().zip(vs) {
                    read_from(h, v, path.clone(), types);
                }
                return;
            }
            (ExprKind::Array(_), HExprKind::Array(_)) if path.last() == Some(&Step::Item) => {
                path.pop();
                for (h, v) in given(h, v) {
                    read_from(h, v, path.clone(), types);
                }
                return;
            }
            _ => {
                let Some(b) = built(h, v) else {
                    for (h, v) in given(h, v) {
                        read_from(h, v, Vec::new(), types);
                    }
                    return;
                };
                let taken = match path.last() {
                    Some(Step::Field(i)) => b.fields.iter().find(|(k, ..)| k == i),
                    _ => None,
                };
                if let Some(&(_, h, v)) = taken {
                    path.pop();
                    read_from(h, v, path, types);
                    return;
                }
                if path.is_empty() {
                    for (_, h, v) in b.fields {
                        read_from(h, v, Vec::new(), types);
                    }
                }
                let Some((from, base)) = b.base else { return };
                if base.ty != v.ty {
                    // Its fields are read by name into another type's.
                    types.push(base.ty.clone());
                    path.clear();
                }
                (from, base)
            }
        };
        (h, v) = next;
    }
}

/// A record, a variant or a tuple built where it is written: the fields
/// given, by index, and the record the rest come from.
struct Built<'e> {
    fields: Vec<(usize, &'e Expr, &'e HExpr)>,
    base: Option<(&'e Expr, &'e HExpr)>,
}

fn built<'e>(h: &'e Expr, v: &'e HExpr) -> Option<Built<'e>> {
    fn pair<'e>(written: impl Iterator<Item = &'e Expr>, fields: &'e [(usize, HExpr)]) -> Vec<(usize, &'e Expr, &'e HExpr)> {
        // Defaults and what a spread gives come after the fields written.
        written.zip(fields).map(|(h, (i, v))| (*i, h, v)).collect()
    }
    let (fields, spread) = match &v.kind {
        HExprKind::Tuple(vs) => {
            let ExprKind::Tuple(hs) = &h.kind else { return None };
            return Some(Built { fields: hs.iter().zip(vs).enumerate().map(|(i, (h, v))| (i, h, v)).collect(), base: None });
        }
        HExprKind::Record { spread, fields } => (fields, spread.as_deref()),
        HExprKind::Variant { fields, .. } => (fields, None),
        HExprKind::Inline { binds, body, .. } => match (&binds[..], &body.kind) {
            ([(_, from)], HExprKind::Record { spread: None, fields }) => (fields, Some(from)),
            _ => return None,
        },
        _ => return None,
    };
    match &h.kind {
        ExprKind::With { base, fields: given } => Some(Built { fields: pair(given.iter().map(|(.., x)| x), fields), base: spread.map(|b| (&**base, b)) }),
        ExprKind::Call { args, .. } => {
            let from = args.first().filter(|a| a.spread).map(|a| &a.value);
            Some(Built { fields: pair(args.iter().filter(|a| !a.spread).map(|a| &a.value), fields), base: from.zip(spread) })
        }
        ExprKind::Method { args, named, .. } if spread.is_none() => Some(Built { fields: pair(args.iter().chain(named.iter().map(|(.., x)| x)), fields), base: None }),
        _ => None,
    }
}

/// The holes of the string written as `h`, checked as `v`.
fn holes<'e>(h: &'e Expr, v: &'e HExpr) -> Vec<(&'e Expr, &'e HExpr)> {
    let (ExprKind::Str(parts), HExprKind::Interp(pieces)) = (&h.kind, &v.kind) else { return Vec::new() };
    let written = parts.iter().filter_map(|p| match p {
        StrPart::Hole(h, _) => Some(&**h),
        StrPart::Lit(_) => None,
    });
    let values = pieces.iter().filter_map(|p| match p {
        HPiece::Hole(v, _) => Some(v),
        HPiece::Lit(_) => None,
    });
    written.zip(values).collect()
}

/// The values `h`, checked as `v`, gives one of or holds as they are: an
/// `if`'s and a `match`'s branches, a `catch`'s other value, an array's
/// and a tuple's items.
fn given<'e>(h: &'e Expr, v: &'e HExpr) -> Vec<(&'e Expr, &'e HExpr)> {
    let last = |b: &'e fastc_syntax::ast::Block, v: &'e HExpr| match b.stmts.last().map(|s| &s.kind) {
        Some(StmtKind::Expr(e)) => Some((e, v)),
        _ => None,
    };
    match (&h.kind, &v.kind) {
        (_, HExprKind::Some(inner)) => given(h, inner),
        (ExprKind::IfElse(_, a, b), HExprKind::IfElse(_, x, y)) => vec![(a, x), (b, y)],
        (ExprKind::Array(hs), HExprKind::Array(vs)) | (ExprKind::Tuple(hs), HExprKind::Tuple(vs)) => hs.iter().zip(vs).collect(),
        (ExprKind::Map(hs), HExprKind::Map(vs)) => hs.iter().zip(vs).flat_map(|((a, b), (x, y))| [(a, x), (b, y)]).collect(),
        (ExprKind::Catch { handler, .. }, HExprKind::Catch { handler: checked, .. }) => match (&**handler, &**checked) {
            (Handler::Value(h), HHandler::Value(v)) => vec![(h, v)],
            (Handler::Block(b), HHandler::Block(_, Some(v))) => last(b, v).into_iter().collect(),
            _ => Vec::new(),
        },
        (ExprKind::Match { arms, .. }, HExprKind::Match { arms: checked, .. }) => arms.iter().zip(checked).filter_map(|(a, c)| match (&a.body, &c.body) {
            (ArmBody::Expr(h), HArmBody::Expr(v)) => Some((h, v)),
            (ArmBody::Block(b), HArmBody::Valued(_, v)) => last(b, v),
            _ => None,
        }).collect(),
        _ => Vec::new(),
    }
}

/// The key of a hole written as a name or a field path.
fn hole_path(e: &Expr) -> Option<String> {
    match &e.kind {
        ExprKind::Name(n) => Some(n.clone()),
        ExprKind::Field { base, name, .. } => Some(format!("{}.{name}", hole_path(base)?)),
        _ => None,
    }
}

/// `payment.charge.started`: lowercase words joined by dots.
fn is_event_name(s: &str) -> bool {
    !s.is_empty() && s.split('.').all(|w| {
        w.chars().next().is_some_and(|c| c.is_ascii_lowercase()) && w.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
    })
}
