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

/// Render one complete batch; each expansion has private temporaries.
fn batch(plan: &fastc_check::semantic::PipelineReduce<'_>, lanes: usize,
    index: &str, accum: &str, helper: &mut String) {
    let vec = format!("fc_vec{lanes}");
    helper.push_str("        {\n");
        let _ = writeln!(helper, "        {vec} x;\n        __builtin_memcpy(&x, data + {index}, sizeof(x));");
        let _ = writeln!(helper, "        {vec} live = {};", splat(-1, lanes));
        let replacements = fastc_check::semantic::vector_replacements(plan);
        for (j, stage) in plan.stages.iter().enumerate() {
            let p = format!("p{j}");
            let lo = splat(stage.input.lo, lanes);
            if !replacements[j] {
                let _ = writeln!(helper, "#ifdef FC_SIMD_MASK\n        {vec} {p} = x; (void){p}; /* proven total physical lane */\n#else");
            }
            let _ = writeln!(helper, "        {vec} {p} = (x & live) | ({lo} & ~live); (void){p};");
            if !replacements[j] {
                helper.push_str("#endif\n");
            }
            let e = expression(&stage.lambda.body, stage.lambda.params[0], &p, lanes).expect("validated vector expression");
            match stage.op {
                Each::Filter => { let _ = writeln!(helper, "        live &= {e};"); }
                Each::Map => { let _ = writeln!(helper, "        x = {e};"); }
                _ => unreachable!(),
            }
        }
    let _ = writeln!(helper, "        {accum} += x & live;");
    helper.push_str("        }\n");
}

impl Gen<'_> {
    /// Load narrow physical values directly; the entire physical domain,
    /// including inactive lanes, must fit all i32 intermediate operations.
    pub(crate) fn direct_storage_prefix(&mut self, plan: &fastc_check::semantic::PipelineReduce<'_>,
        ta: &str, i: &str, sum: &str, storage: fastc_check::analysis::IntStorage) {
        if !fastc_check::semantic::direct_narrow_vector(plan, storage) { return; }
        self.direct_storage_width(plan, ta, i, sum, storage, 16);
        self.direct_storage_width(plan, ta, i, sum, storage, 8);
    }

    #[allow(clippy::too_many_arguments)]
    fn direct_storage_width(&mut self, plan: &fastc_check::semantic::PipelineReduce<'_>,
        ta: &str, i: &str, sum: &str, storage: fastc_check::analysis::IntStorage, lanes: usize) {
        use fastc_check::analysis::IntStorage::*;
        let (physical, size, suffix) = match storage {
            U8 => ("uint8_t", 1, "epu8"), I8 => ("int8_t", 1, "epi8"),
            U16 => ("uint16_t", 2, "epu16"), I16 => ("int16_t", 2, "epi16"),
            _ => return,
        };
        let (target, feature, extra, prefix) = if lanes == 16 {
            ("avx512f,avx512dq,avx512bw", "__builtin_cpu_supports(\"avx512f\") && __builtin_cpu_supports(\"avx512dq\") && __builtin_cpu_supports(\"avx512bw\")", " && defined(FC_SIMD_MAX)", "fc_direct")
        } else {
            ("avx2", "__builtin_cpu_supports(\"avx2\")", "", "fc_direct_avx2")
        };
        let name = format!("{prefix}_{}", self.statics.len());
        let guard = format!("#if defined(FC_SYMBOLIC) && defined(FC_SIMD) && defined(FC_SIMD_WIDE){extra} && defined(__x86_64__) && (defined(__GNUC__) || defined(__clang__))");
        let vec = format!("fc_vec{lanes}");
        let bytes = lanes * size;
        let mut h = format!("{guard}\n#include <immintrin.h>\nstatic __attribute__((target(\"{target}\"), noinline, unused)) int64_t {name}(const {physical} *data, size_t n) {{\n");
        let _ = writeln!(h, "    typedef int32_t {vec} __attribute__((vector_size({})));", lanes * 4);
        let _ = writeln!(h, "    {vec} accum = {{0}};\n    for (size_t j = 0; n - j >= {lanes}; j += {lanes}) {{");
        if lanes == 16 {
            h.push_str("#ifdef FC_SIMD_DIRECT_TUNE\n");
        }
        let raw = if bytes == 32 { "__m256i" } else { "__m128i" };
        let intrinsic = if lanes == 16 { "_mm512" } else { "_mm256" };
        let _ = writeln!(h, "        {raw} raw = {{0}};\n        __builtin_memcpy(&raw, data + j, {bytes});\n        {vec} x = ({vec}){intrinsic}_cvt{suffix}_epi32(raw);");
        if lanes == 16 {
            let _ = writeln!(h, "#else\n        typedef {physical} fc_storage16 __attribute__((vector_size({bytes})));\n        fc_storage16 raw;\n        __builtin_memcpy(&raw, data + j, sizeof(raw));\n        {vec} x = __builtin_convertvector(raw, {vec});\n#endif");
        }
        let _ = writeln!(h, "        {vec} live = {};", splat(-1, lanes));
        for stage in &plan.stages {
            let e = expression(&stage.lambda.body, stage.lambda.params[0], "x", lanes).expect("validated direct narrow expression");
            match stage.op {
                Each::Filter => { let _ = writeln!(h, "        live &= {e};"); }
                Each::Map => { let _ = writeln!(h, "        x = {e};"); }
                _ => unreachable!(),
            }
        }
        h.push_str("        accum += x & live;\n    }\n");
        if lanes == 16 {
            h.push_str("#ifdef FC_SIMD_DIRECT_TUNE\n");
        }
        // Butterfly reduction: each sum combines disjoint lane subsets.
        for step in (0..lanes.trailing_zeros()).rev().map(|b| 1usize << b) {
            let indices = (0..lanes).map(|j| (j ^ step).to_string()).collect::<Vec<_>>().join(", ");
            let _ = writeln!(h, "    accum += __builtin_shufflevector(accum, accum, {indices});");
        }
        h.push_str("    return (int64_t)accum[0];\n");
        if lanes == 16 {
            let horizontal = (0..16).map(|j| format!("(int64_t)accum[{j}]")).collect::<Vec<_>>().join(" + ");
            let _ = writeln!(h, "#else\n    return {horizontal};\n#endif");
        }
        h.push_str("}\n#endif\n");
        self.statics.push_str(&h);
        self.line(&guard);
        self.line(format!("if ({ta}->len - {i} >= {lanes} && {feature}) {{ /* direct narrow storage vector pipeline */"));
        self.indent += 1;
        let count = self.tmp();
        self.line(format!("size_t {count} = {ta}->len - {i};"));
        self.line(format!("{count} -= {count} % {lanes};"));
        self.line(format!("{sum} += (int32_t){name}(((const {physical} *){ta}->data) + {i}, {count});"));
        self.line(format!("{i} += {count};"));
        self.indent -= 1;
        self.line("}");
        self.line("#endif");
    }

    fn narrow_prefix(&mut self, plan: &fastc_check::semantic::PipelineReduce<'_>,
        ta: &str, i: &str, sum: &str) {
        let Some(start) = fastc_check::semantic::narrow_vector_start(plan) else { return; };
        let name = format!("fc_narrow_{}", self.statics.len());
        let guard = "#if defined(FC_SYMBOLIC) && defined(FC_SIMD) && defined(FC_SIMD_WIDE) && defined(FC_SIMD_MAX) && defined(FC_SIMD_NARROW) && defined(__x86_64__) && (defined(__GNUC__) || defined(__clang__))";
        let mut h = format!("{guard}\nstatic __attribute__((target(\"avx512f,avx512dq\"), noinline, unused)) int64_t {name}(const int64_t *data, size_t n) {{\n");
        h.push_str("    typedef int64_t fc_vec8 __attribute__((vector_size(64)));\n    typedef int32_t fc_half __attribute__((vector_size(32)));\n    typedef int32_t fc_vec16 __attribute__((vector_size(64)));\n    fc_vec16 accum = {0};\n    for (size_t j = 0; n - j >= 16; j += 16) {\n");
        for k in 0..2 {
            let x = format!("x{k}");
            let live = format!("live{k}");
            let _ = writeln!(h, "        fc_vec8 {x}, {live} = {};", splat(-1, 8));
            let _ = writeln!(h, "        __builtin_memcpy(&{x}, data + j + {}, sizeof({x}));", k * 8);
            for stage in &plan.stages[..start] {
                let e = expression(&stage.lambda.body, stage.lambda.params[0], &x, 8).expect("validated filter");
                let _ = writeln!(h, "        {live} &= {e};");
            }
            let lo = splat(plan.stages[start].input.lo, 8);
            let _ = writeln!(h, "        fc_half a{k} = __builtin_convertvector(({x} & {live}) | ({lo} & ~{live}), fc_half);");
            let _ = writeln!(h, "        fc_half m{k} = __builtin_convertvector({live}, fc_half);");
        }
        let indices = (0..16).map(|j| j.to_string()).collect::<Vec<_>>().join(", ");
        // GCC/Clang shufflevector permits a result with a different lane count.
        let _ = writeln!(h, "        fc_vec16 x = __builtin_shufflevector(a0, a1, {indices});");
        let _ = writeln!(h, "        fc_vec16 live = __builtin_shufflevector(m0, m1, {indices});");
        for (j, stage) in plan.stages[start..].iter().enumerate() {
            let p = format!("p{j}");
            let lo = splat(stage.input.lo, 16);
            let _ = writeln!(h, "        fc_vec16 {p} = (x & live) | ({lo} & ~live); (void){p};");
            let e = expression(&stage.lambda.body, stage.lambda.params[0], &p, 16).expect("validated narrow expression");
            match stage.op {
                Each::Map => { let _ = writeln!(h, "        x = {e};"); }
                Each::Filter => { let _ = writeln!(h, "        live &= {e};"); }
                _ => unreachable!(),
            }
        }
        let horizontal = (0..16).map(|j| format!("(int64_t)accum[{j}]")).collect::<Vec<_>>().join(" + ");
        let _ = writeln!(h, "        accum += x & live;\n    }}\n    return {horizontal};\n}}\n#endif");
        self.statics.push_str(&h);
        self.line(guard);
        self.line(format!("if ({ta}->len - {i} >= 16 && __builtin_cpu_supports(\"avx512f\") && __builtin_cpu_supports(\"avx512dq\")) {{ /* proven narrow vector pipeline */"));
        self.indent += 1;
        let count = self.tmp();
        self.line(format!("size_t {count} = {ta}->len - {i};"));
        self.line(format!("{count} -= {count} % 16;"));
        self.line(format!("{sum} += (int32_t){name}(((const int64_t *){ta}->data) + {i}, {count});"));
        self.line(format!("{i} += {count};"));
        self.indent -= 1;
        self.line("}");
        self.line("#endif");
    }

    /// Private target-specific helpers use a scalar ABI and consume only
    /// complete batches. The caller retains its original count proof.
    fn wide_prefix(&mut self, plan: &fastc_check::semantic::PipelineReduce<'_>,
        ta: &str, i: &str, sum: &str, ct: &str, lanes: usize) {
        let (prefix, target, feature, extra) = if lanes == 8 {
            ("fc_max", "avx512f,avx512dq", "__builtin_cpu_supports(\"avx512f\") && __builtin_cpu_supports(\"avx512dq\")", " && defined(FC_SIMD_MAX)")
        } else {
            ("fc_wide", "avx2", "__builtin_cpu_supports(\"avx2\")", "")
        };
        let name = format!("{prefix}_{}", self.statics.len());
        let guard = format!("#if defined(FC_SYMBOLIC) && defined(FC_SIMD) && defined(FC_SIMD_WIDE){extra} && defined(__x86_64__) && (defined(__GNUC__) || defined(__clang__))");
        let vec = format!("fc_vec{lanes}");
        let bytes = lanes * 8;
        let mut helper = format!("{guard}\nstatic __attribute__((target(\"{target}\"), noinline, unused)) int64_t {name}(const int64_t *data, size_t n) {{\n");
        let _ = writeln!(helper, "    typedef int64_t {vec} __attribute__((vector_size({bytes})));");
        let _ = writeln!(helper, "    {vec} accum = {{0}};\n    size_t j = 0;");
        helper.push_str("#ifdef FC_SIMD_UNROLL\n");
        let _ = writeln!(helper, "    {vec} accum2 = {{0}};");
        let step = lanes * 2;
        let _ = writeln!(helper, "    for (; n - j >= {step}; j += {step}) {{ /* independent vector accumulators */");
        batch(plan, lanes, "j", "accum", &mut helper);
        batch(plan, lanes, &format!("j + {lanes}"), "accum2", &mut helper);
        helper.push_str("    }\n    accum += accum2;\n#endif\n");
        let _ = writeln!(helper, "    for (; n - j >= {lanes}; j += {lanes}) {{");
        batch(plan, lanes, "j", "accum", &mut helper);
        let horizontal = (0..lanes).map(|j| format!("accum[{j}]")).collect::<Vec<_>>().join(" + ");
        let _ = writeln!(helper, "    }}\n    return {horizontal};\n}}\n#endif");
        self.statics.push_str(&helper);
        self.line(&guard);
        self.line(format!("if ({ta}->len - {i} >= {lanes} && {feature}) {{ /* dispatched {target} pipeline */"));
        self.indent += 1;
        let count = self.tmp();
        self.line(format!("size_t {count} = {ta}->len - {i};"));
        self.line(format!("{count} -= {count} % {lanes};"));
        self.line(format!("{sum} += ({ct}){name}(((const int64_t *){ta}->data) + {i}, {count});"));
        self.line(format!("{i} += {count};"));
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
        if ct == "int32_t" {
            self.narrow_prefix(plan, ta, i, sum);
        }
        self.wide_prefix(plan, ta, i, sum, ct, 8);
        self.wide_prefix(plan, ta, i, sum, ct, 4);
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
        let replacements = fastc_check::semantic::vector_replacements(plan);
        for (stage, replace) in plan.stages.iter().zip(replacements) {
            let p = self.tmp();
            let lo = splat(stage.input.lo, 2);
            if !replace {
                self.line("#ifdef FC_SIMD_MASK");
                self.line(format!("fc_vec2 {p} = {x}; (void){p}; /* proven total physical lane */"));
                self.line("#else");
            }
            self.line(format!("fc_vec2 {p} = ({x} & {live}) | ({lo} & ~{live}); (void){p};"));
            if !replace {
                self.line("#endif");
            }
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
