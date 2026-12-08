//! Explicit vector lowering for independently proven bounded pipelines.
use super::*;

fn splat(v: i64, lanes: usize) -> String {
    let k = if v == i64::MIN { "INT64_MIN".to_owned() }
        else if v < 0 { format!("-INT64_C({})", -v) }
        else { format!("INT64_C({v})") };
    format!("((fc_vec{lanes}){{{}}})", vec![k; lanes].join(", "))
}

fn expression(e: &HExpr, id: LocalId, input: &str, lanes: usize) -> Option<String> {
    match &e.kind {
        HExprKind::Int(v) => Some(splat(*v, lanes)),
        HExprKind::Bool(v) => Some(splat(if *v { -1 } else { 0 }, lanes)),
        HExprKind::Local(p) if *p == id => Some(input.to_owned()),
        HExprKind::Not(x) | HExprKind::BitNot(x) => {
            Some(format!("(~{})", expression(x, id, input, lanes)?))
        }
        HExprKind::Arith(op, a, b) => {
            let op = match op {
                Arith::IntAdd => "+", Arith::IntSub => "-", Arith::IntMul => "*",
                Arith::BitAnd => "&", Arith::BitOr => "|", Arith::BitXor => "^",
                _ => return None,
            };
            Some(format!("({} {op} {})", expression(a, id, input, lanes)?, expression(b, id, input, lanes)?))
        }
        HExprKind::Cmp(op, a, b) => {
            let op = match op {
                Cmp::Eq => "==", Cmp::Ne => "!=", Cmp::Lt => "<",
                Cmp::Le => "<=", Cmp::Gt => ">", Cmp::Ge => ">=",
            };
            Some(format!("((fc_vec{lanes})({} {op} {}))", expression(a, id, input, lanes)?, expression(b, id, input, lanes)?))
        }
        HExprKind::And(a,b) | HExprKind::Or(a,b) => {
            let op = if matches!(e.kind, HExprKind::And(..)) { "&" } else { "|" };
            Some(format!("({} {op} {})", expression(a, id, input, lanes)?, expression(b, id, input, lanes)?))
        }
        _ => None,
    }
}

impl Gen<'_> {
    /// A private AVX2 function has a scalar ABI and cannot leak wide
    /// instructions into the baseline caller.
    fn wide_prefix(&mut self, plan: &fastc_check::semantic::PipelineReduce<'_>,
        ta: &str, i: &str, sum: &str, ct: &str) {
        let name = format!("fc_wide_{}", self.statics.len());
        let guard = "#if defined(FC_SYMBOLIC) && defined(FC_SIMD) && defined(FC_SIMD_WIDE) && defined(__x86_64__) && (defined(__GNUC__) || defined(__clang__))";
        let mut helper = format!("{guard}\nstatic __attribute__((target(\"avx2\"), noinline, unused)) int64_t {name}(const int64_t *data, size_t n) {{\n");
        helper.push_str("    typedef int64_t fc_vec4 __attribute__((vector_size(32)));\n    fc_vec4 accum = {0, 0, 0, 0};\n    for (size_t j = 0; j < n; j += 4) {\n        fc_vec4 x;\n        __builtin_memcpy(&x, data + j, sizeof(x));\n        fc_vec4 live = {-1, -1, -1, -1};\n");
        for (j, stage) in plan.stages.iter().enumerate() {
            let p = format!("p{j}");
            let lo = splat(stage.input.lo, 4);
            let _ = writeln!(helper, "        fc_vec4 {p} = (x & live) | ({lo} & ~live); (void){p};");
            let e = expression(&stage.lambda.body, stage.lambda.params[0], &p, 4).expect("validated vector expression");
            match stage.op {
                Each::Filter => { let _ = writeln!(helper, "        live &= {e};"); }
                Each::Map => { let _ = writeln!(helper, "        x = {e};"); }
                _ => unreachable!(),
            }
        }
        helper.push_str("        accum += x & live;\n    }\n    return accum[0] + accum[1] + accum[2] + accum[3];\n}\n#endif\n");
        self.statics.push_str(&helper);
        self.line(guard);
        self.line(format!("if ({ta}->len >= 4 && __builtin_cpu_supports(\"avx2\")) {{ /* dispatched AVX2 pipeline */"));
        self.indent += 1;
        self.line(format!("{i} = {ta}->len - {ta}->len % 4;"));
        self.line(format!("{sum} += ({ct}){name}((const int64_t *){ta}->data, {i});"));
        self.indent -= 1;
        self.line("}");
        self.line("#endif");
    }

    /// Consume complete pairs, leaving the scalar loop to handle the tail.
    /// Caller has already proved the whole nonnegative reduction fits.
    pub(crate) fn vector_prefix(&mut self, plan: &fastc_check::semantic::PipelineReduce<'_>,
        ta: &str, i: &str, sum: &str, ct: &str) {
        if !plan.stages.iter().all(|s| expression(&s.lambda.body, s.lambda.params[0], "x", 2).is_some()) {
            return;
        }
        self.wide_prefix(plan, ta, i, sum, ct);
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
            let lo = splat(stage.input.lo, 2);
            self.line(format!("fc_vec2 {p} = ({x} & {live}) | ({lo} & ~{live}); (void){p};"));
            let e = expression(&stage.lambda.body, stage.lambda.params[0], &p, 2).expect("validated vector expression");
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
