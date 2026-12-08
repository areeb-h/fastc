//! Explicit vector lowering for independently proven bounded pipelines.
use super::*;

fn splat(v: i64) -> String {
    let k = if v == i64::MIN { "INT64_MIN".to_owned() }
        else if v < 0 { format!("-INT64_C({})", -v) }
        else { format!("INT64_C({v})") };
    format!("((fc_vec2){{{k}, {k}}})")
}

fn expression(e: &HExpr, id: LocalId, input: &str) -> Option<String> {
    match &e.kind {
        HExprKind::Int(v) => Some(splat(*v)),
        HExprKind::Bool(v) => Some(splat(if *v { -1 } else { 0 })),
        HExprKind::Local(p) if *p == id => Some(input.to_owned()),
        HExprKind::Not(x) | HExprKind::BitNot(x) => {
            Some(format!("(~{})", expression(x, id, input)?))
        }
        HExprKind::Arith(op, a, b) => {
            let op = match op {
                Arith::IntAdd => "+", Arith::IntSub => "-", Arith::IntMul => "*",
                Arith::BitAnd => "&", Arith::BitOr => "|", Arith::BitXor => "^",
                _ => return None,
            };
            Some(format!("({} {op} {})", expression(a, id, input)?, expression(b, id, input)?))
        }
        HExprKind::Cmp(op, a, b) => {
            let op = match op {
                Cmp::Eq => "==", Cmp::Ne => "!=", Cmp::Lt => "<",
                Cmp::Le => "<=", Cmp::Gt => ">", Cmp::Ge => ">=",
            };
            Some(format!("((fc_vec2)({} {op} {}))", expression(a, id, input)?, expression(b, id, input)?))
        }
        HExprKind::And(a,b) | HExprKind::Or(a,b) => {
            let op = if matches!(e.kind, HExprKind::And(..)) { "&" } else { "|" };
            Some(format!("({} {op} {})", expression(a, id, input)?, expression(b, id, input)?))
        }
        _ => None,
    }
}

impl Gen<'_> {
    /// Consume complete pairs, leaving the scalar loop to handle the tail.
    /// Caller has already proved the whole nonnegative reduction fits.
    pub(crate) fn vector_prefix(&mut self, plan: &fastc_check::semantic::PipelineReduce<'_>,
        ta: &str, i: &str, sum: &str, ct: &str) {
        if !plan.stages.iter().all(|s| expression(&s.lambda.body, s.lambda.params[0], "x").is_some()) {
            return;
        }
        self.line("#if defined(FC_SIMD) && (defined(__x86_64__) && defined(__SSE2__) || defined(__aarch64__) && defined(__ARM_NEON))");
        self.line("{ /* explicit vector pipeline */");
        self.indent += 1;
        self.line("typedef int64_t fc_vec2 __attribute__((vector_size(16)));");
        let accum = self.tmp();
        let x = self.tmp();
        let live = self.tmp();
        self.line(format!("fc_vec2 {accum} = {{0, 0}};"));
        self.line(format!("for (; {ta}->len - {i} >= 2; {i} += 2) {{"));
        self.indent += 1;
        self.line(format!("fc_vec2 {x};"));
        self.line(format!("__builtin_memcpy(&{x}, ((const int64_t *){ta}->data) + {i}, sizeof({x}));"));
        self.line(format!("fc_vec2 {live} = {{-1, -1}};"));
        for stage in &plan.stages {
            let p = self.tmp();
            let lo = splat(stage.input.lo);
            self.line(format!("fc_vec2 {p} = ({x} & {live}) | ({lo} & ~{live}); (void){p};"));
            let e = expression(&stage.lambda.body, stage.lambda.params[0], &p).expect("validated vector expression");
            match stage.op {
                Each::Filter => self.line(format!("{live} &= {e};")),
                Each::Map => self.line(format!("{x} = {e};")),
                _ => unreachable!(),
            }
        }
        self.line(format!("{accum} += {x} & {live};"));
        self.indent -= 1;
        self.line("}");
        self.line(format!("{sum} += ({ct})({accum}[0] + {accum}[1]);"));
        self.indent -= 1;
        self.line("}");
        self.line("#endif");
    }
}
