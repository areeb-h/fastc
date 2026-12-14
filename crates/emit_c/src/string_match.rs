//! Experimental, bounded literal classifier lowering. No general borrowed ABI.
use super::*;
use std::collections::BTreeMap;

struct Plan<'a> {
    literals: Vec<(&'a str, i64)>,
    default: i64,
}

fn plan<'a>(ty: &Ty, scrut: &HExpr, arms: &'a [HArm]) -> Option<Plan<'a>> {
    if *ty != Ty::Int || scrut.ty != Ty::Str || !(2..=65).contains(&arms.len()) {
        return None;
    }
    let (fallback, literals) = arms.split_last()?;
    let literal_value = |arm: &HArm| match (&arm.guard, &arm.body) {
        (None, HArmBody::Expr(HExpr { ty: Ty::Int, kind: HExprKind::Int(n) })) => Some(*n),
        _ => None,
    };
    if !matches!(fallback.pat, HPat::Wild) { return None; }
    let default = literal_value(fallback)?;
    let mut bytes = 0;
    let mut result = Vec::new();
    for arm in literals {
        let HPat::Str(text) = &arm.pat else { return None };
        if text.len() > 32 { return None; }
        bytes += text.len();
        if bytes > 512 { return None; }
        result.push((text.as_str(), literal_value(arm)?));
    }
    Some(Plan { literals: result, default })
}

/// A view may cross only a structurally proven pure classifier call: no other
/// statements, guards, bindings, calls, ownership-producing results or effects.
pub(crate) fn read_only_classifier(f: &HFn) -> bool {
    let [param] = f.params.as_slice() else { return false };
    let Some(local) = f.locals.get(*param) else { return false };
    let [stmt] = f.body.stmts.as_slice() else { return false };
    let HStmtKind::Return(Some(HExpr { ty, kind: HExprKind::Match { scrut, arms } })) = &stmt.kind else { return false };
    f.errs.is_none() && f.ret == Ty::Int && local.ty == Ty::Str && !local.mutable
        && matches!(scrut.kind, HExprKind::Local(id) if id == *param)
        && plan(ty, scrut, arms).is_some()
}

/// Only these structural facts authorize a stack-backed string view.
/// Unknown is not a claim that a function mutates or retains its argument.
#[derive(Clone, Copy)]
enum ViewContract {
    Unknown,
    Classifier,
    Forward(usize),
}

fn view_contract(f: &HFn) -> ViewContract {
    if f.is_generic() { return ViewContract::Unknown; }
    if read_only_classifier(f) { return ViewContract::Classifier; }
    fn forward(f: &HFn) -> Option<usize> {
        let [param] = f.params.as_slice() else { return None };
        let local = f.locals.get(*param)?;
        if f.errs.is_some() || f.ret != Ty::Int || local.ty != Ty::Str || local.mutable {
            return None;
        }
        let [stmt] = f.body.stmts.as_slice() else { return None };
        let HStmtKind::Return(Some(HExpr { ty: Ty::Int, kind: HExprKind::Call(next, args) })) = &stmt.kind else { return None };
        let [arg] = args.as_slice() else { return None };
        (arg.ty == Ty::Str && matches!(arg.kind, HExprKind::Local(id) if id == *param))
            .then_some(*next)
    }
    forward(f).map_or(ViewContract::Unknown, ViewContract::Forward)
}

/// Resolve only chains rooted in a proven classifier. Cycles and unknown
/// callees never enter the work queue. Preserve the original 32-node limit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ViewDecision {
    Proven { depth: u8 },
    Unsupported,
    InvalidTarget,
    UnprovenChain,
}

impl ViewDecision {
    pub(crate) fn eligible(self) -> bool {
        matches!(self, Self::Proven { .. })
    }
}

fn resolve_decisions(contracts: &[ViewContract]) -> Vec<ViewDecision> {
    use std::collections::VecDeque;
    let mut callers = vec![Vec::new(); contracts.len()];
    let mut depth = vec![0u8; contracts.len()];
    let mut queue = VecDeque::new();
    for (i, contract) in contracts.iter().enumerate() {
        match *contract {
            ViewContract::Classifier => {
                depth[i] = 1;
                queue.push_back(i);
            }
            ViewContract::Forward(target) if target < contracts.len() => callers[target].push(i),
            _ => {}
        }
    }
    while let Some(target) = queue.pop_front() {
        if depth[target] == 32 { continue; }
        for &caller in &callers[target] {
            if depth[caller] == 0 {
                depth[caller] = depth[target] + 1;
                queue.push_back(caller);
            }
        }
    }
    depth.into_iter().zip(contracts).map(|(d, contract)| {
        if d != 0 { return ViewDecision::Proven { depth: d }; }
        match *contract {
            ViewContract::Unknown => ViewDecision::Unsupported,
            ViewContract::Forward(target) if target >= contracts.len() => ViewDecision::InvalidTarget,
            _ => ViewDecision::UnprovenChain,
        }
    }).collect()
}

#[cfg(test)]
fn resolve_views(contracts: &[ViewContract]) -> Vec<bool> {
    resolve_decisions(contracts).into_iter().map(ViewDecision::eligible).collect()
}

#[test]
fn view_decisions_record_conservative_reasons() {
    use ViewContract::*;
    use ViewDecision::*;
    assert_eq!(
        resolve_decisions(&[Classifier, Forward(0), Unknown, Forward(99), Forward(4), Forward(2)]),
        vec![Proven { depth: 1 }, Proven { depth: 2 }, Unsupported,
            InvalidTarget, UnprovenChain, UnprovenChain],
    );
}

pub(crate) fn read_only_decisions(program: &HProgram) -> Vec<ViewDecision> {
    let contracts: Vec<_> = program.fns.iter().map(view_contract).collect();
    resolve_decisions(&contracts)
}

#[cfg(test)]
fn read_only_summaries(program: &HProgram) -> Vec<bool> {
    read_only_decisions(program).into_iter().map(ViewDecision::eligible).collect()
}

#[cfg(test)]
pub(crate) fn read_only_chain(program: &HProgram, index: usize) -> bool {
    read_only_summaries(program).get(index).copied().unwrap_or(false)
}

#[test]
fn view_graph_rejects_unknown_cycles_and_excessive_depth() {
    use ViewContract::*;
    let mut graph = vec![Classifier, Forward(0), Forward(1), Forward(4),
        Forward(3), Unknown, Forward(5), Forward(999)];
    assert_eq!(resolve_views(&graph), vec![true, true, true, false, false, false, false, false]);
    graph = vec![Classifier];
    for i in 0..33 { graph.push(Forward(i)); }
    let result = resolve_views(&graph);
    assert!(result[..32].iter().all(|&v| v));
    assert!(result[32..].iter().all(|&v| !v));
}

// Independent forward-walk oracle for the reverse-graph resolver.
// Exhaust all four-node graphs, including invalid targets and cycles.
#[test]
fn view_graph_matches_forward_walk_oracle() {
    use ViewContract::*;
    fn oracle(graph: &[ViewContract], mut index: usize) -> bool {
        for _ in 0..32 {
            match graph.get(index) {
                Some(Classifier) => return true,
                Some(Forward(next)) => index = *next,
                _ => return false,
            }
        }
        false
    }
    let choices = [Unknown, Classifier, Forward(0), Forward(1),
        Forward(2), Forward(3), Forward(4)];
    for encoded in 0..choices.len().pow(4) {
        let mut code = encoded;
        let mut graph = [Unknown; 4];
        for node in &mut graph {
            *node = choices[code % choices.len()];
            code /= choices.len();
        }
        let expected: Vec<_> = (0..graph.len()).map(|i| oracle(&graph, i)).collect();
        assert_eq!(resolve_views(&graph), expected, "graph encoding {encoded}");
    }
}

impl Gen<'_> {
    /// The source is an immutable leaf; bounds are effect-free integer leaves.
    /// This keeps bytes alive and excludes effects during classification.
    pub(crate) fn classifier_slice_view(&mut self, value: &HExpr) -> Option<String> {
        let HExprKind::Builtin(Builtin::Text(TextOp::Slice), args) = &value.kind else { return None };
        let [source, start, end] = args.as_slice() else { return None };
        let immutable = |e: &HExpr| match &e.kind {
            HExprKind::Local(id) => !self.local_mut[*id],
            HExprKind::Int(_) | HExprKind::Str(_) => true,
            _ => false,
        };
        let integer_leaf = |e: &HExpr| matches!(e.kind, HExprKind::Local(_) | HExprKind::Int(_));
        if value.ty != Ty::Str || source.ty != Ty::Str || start.ty != Ty::Int || end.ty != Ty::Int
            || !immutable(source) || !integer_leaf(start) || !integer_leaf(end)
        { return None; }
        let src = self.expr(source);
        let lo = self.expr(start);
        let hi = self.expr(end);
        let view = self.tmp();
        self.line(format!("FcStrX {view} = fc_str_slice_view({}, {}, {}, FC_LOC);", src.c, lo.c, hi.c));
        Some(format!("(&{view}.s)"))
    }

    pub(crate) fn literal_string_match(&mut self, ty: &Ty, scrut: &HExpr, arms: &[HArm]) -> Option<V> {
        let proof = plan(ty, scrut, arms)?;
        let name = if let Some(view) = self.classifier_slice_view(scrut) {
            self.scopes.push(Vec::new());
            view
        } else {
            self.held(scrut)
        };
        let result = self.tmp();
        let end = format!("{}_end", self.tmp());
        self.line(format!("int64_t {result} = {};", int_lit(proof.default, &Ty::Int)));
        let mut groups: BTreeMap<usize, Vec<(&str, i64)>> = BTreeMap::new();
        for (text, value) in proof.literals {
            groups.entry(text.len()).or_default().push((text, value));
        }
        self.line(format!("switch (({name})->len) {{ /* verified literal string match */"));
        self.indent += 1;
        for (len, literals) in groups {
            self.line(format!("case {len}:"));
            self.indent += 1;
            for (text, value) in literals {
                let tests: Vec<_> = text.bytes().enumerate().map(|(i, byte)|
                    format!("((const unsigned char *)({name})->ptr)[{i}] == {byte}u")).collect();
                let test = if tests.is_empty() { "true".into() } else { tests.join(" && ") };
                self.line(format!("if ({test}) {{ {result} = {}; goto {end}; }}", int_lit(value, &Ty::Int)));
            }
            self.line("break;");
            self.indent -= 1;
        }
        self.line("default: break;");
        self.indent -= 1;
        self.line("}");
        self.line(format!("{end}:;"));
        self.release_scopes_from(self.scopes.len() - 1);
        self.scopes.pop();
        Some(V::plain(result))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn compile(functions: &str) -> HProgram {
        let source = format!("{functions}\nfn main() {{}}\n");
        let file = fastc_syntax::SourceFile::new("match.fc", source.clone());
        let (ast, errors) = fastc_syntax::parse(&source);
        assert!(errors.is_empty(), "{errors:?}");
        fastc_check::check(&ast, &file).expect("valid source")
    }
    fn emit(p: &HProgram, enabled: bool) -> String {
        crate::emit_with_options(p, "match.fc", EmitOptions { string_match: enabled, ..EmitOptions::default() })
    }
    const CLASSIFIER: &str = "fn classify(s: str) -> int = match s {\n\"a\" => 1\n\"bb\" => 2\n_ => 0\n}";

    #[test]
    fn literal_dispatch_and_borrow_engage_only_when_enabled() {
        let p = compile(&format!("{CLASSIFIER}\nfn wrapper(s: str, lo: int, hi: int) -> int = classify(s[lo..hi])"));
        assert!(read_only_classifier(&p.fns[0]));
        let off = emit(&p, false);
        assert_eq!(off, crate::emit(&p, "match.fc"));
        assert!(off.contains("fc_str_eq("));
        assert!(off.contains("fc_str_slice("));
        let on = emit(&p, true);
        assert!(on.contains("verified literal string match"));
        assert!(on.contains("case 1:"));
        assert!(on.contains("case 2:"));
        assert!(on.contains("fc_str_slice_view("));
        assert!(!on.contains("fc_str_eq("));
        assert!(!on.contains("fc_str_slice("));
    }

    #[test]
    fn rejects_effectful_or_escaping_classifiers() {
        for function in [
            "fn classify(s: str) -> int = match s {\n\"a\" if s.count() > 0 => 1\n_ => 0\n}",
            "fn classify(s: str) -> int = match s {\n\"a\" => 1\nx => x.count()\n}",
            "fn classify(s: str) -> int {\nprint(s)\nreturn match s {\n\"a\" => 1\n_ => 0\n}\n}",
            "fn classify(s: str) -> str = match s {\n\"a\" => \"yes\"\n_ => s\n}",
            "fn classify(s: str) -> int = match s {\n\"a\" | \"b\" => 1\n_ => 0\n}",
        ] {
            let p = compile(function);
            assert!(!read_only_classifier(&p.fns[0]), "{function}");
        }
        let p = compile(&format!("{CLASSIFIER}\nfn wrapper(s: str, hi: int) -> int {{\nmut text = s\nreturn classify(text[0..hi])\n}}"));
        assert!(!emit(&p, true).contains("fc_str_slice_view("));
        let p = compile(&format!("{CLASSIFIER}\nfn wrapper(s: str, hi: int) -> int = classify(s[0..hi + 1])"));
        assert!(!emit(&p, true).contains("fc_str_slice_view("));
    }

    #[test]
    fn read_only_forwarding_chain() {
        let p = compile(&format!("{CLASSIFIER}\nfn forward(s: str) -> int = classify(s)\nfn forward_again(s: str) -> int = forward(s)\nfn wrapper(s: str, hi: int) -> int = forward_again(s[0..hi])"));
        assert!(read_only_chain(&p, 1));
        assert!(read_only_chain(&p, 2));
        assert!(!read_only_chain(&p, 3));
        assert!(emit(&p, true).contains("fc_str_slice_view("));
        assert!(!emit(&p, true).contains("fc_str_slice("));
        assert!(emit(&p, false).contains("fc_str_slice("));
        let p = compile(&format!("{CLASSIFIER}\nfn forward(s: str) -> int {{\nprint(s)\nreturn classify(s)\n}}\nfn wrapper(s: str, hi: int) -> int = forward(s[0..hi])"));
        assert!(!read_only_chain(&p, 1));
        assert!(!emit(&p, true).contains("fc_str_slice_view("));
        let p = compile("fn cycle(s: str) -> int = cycle(s)");
        assert!(!read_only_chain(&p, 0));
    }

    #[test]
    fn caps_code_growth() {
        let p = compile(&format!("fn classify(s: str) -> int = match s {{\n\"{}\" => 1\n_ => 0\n}}", "x".repeat(33)));
        assert!(!read_only_classifier(&p.fns[0]));
        assert!(!emit(&p, true).contains("verified literal string match"));
    }
}
