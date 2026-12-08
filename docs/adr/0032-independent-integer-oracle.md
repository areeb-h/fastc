# ADR 0032: Independent integer pipeline oracle

Status: proposed test infrastructure; no language semantics or production
execution changes. R0 of semantic resource planning.

Use a test-only algebra of input values, integer expressions, filters, maps
and ordered additive reductions. Evaluate with independent i128 arithmetic,
explicit i64 bounds and Euclidean positive modulo. Materialize each stage
before the next; evaluate expression operands in order. Record first failed
operation with operands and stage. Do not import parser, checker, HIR, C
emitter or runtime. Source renderer is separate from evaluation. Rust test
code is not a second production engine.

Deterministic generated inputs cover every remainder length 0..33, signed
and unsigned physical boundaries, full-width extremes, empty and all-rejected
inputs, chained filters/maps and positive/negative seeds. Batch successful
cases into bounded-size programs; failures run individually with prior stdout
sentinel, expected exit 101 and expected arithmetic diagnostic. Include
stage-major vs element-major counterexamples and intermediate overflow even
when final algebraic result fits. Exact expected operation and source line
where generated source makes it unambiguous. No use of unoptimized compiler
output as the oracle.

Compare baseline, symbolic scalar, predication, SSE2, AVX2, AVX512,
layout/tuned direct kernels, and mixed precision research configuration
in debug/release under existing GCC/Clang gate. Explicitly pin flags.
Keep generated source on failure and report reproducible seed/case index.
Use existing timeout harness. Keep generated programs small enough for
reasonable gate latency. Count scenarios separately from execution variants.

This first increment covers a restricted integer subset. It is not a proof of
all Fastc semantics, nor does it address allocation failure, arbitrary
effects, floating point or ownership. Add proof engagement/rejection tests
and sabotage evidence before graduation. No optimization defaults change.

### R0 independent oracle checkpoint

586515b specifies stage-major test semantics; 56f1007 implements separate i128 integer expression and collection model; 6ab9e4d generates 272 success cases (seven storage domains times 34 lengths plus 34 modulo cases), nine explicit execution configurations in debug/release, and six failure cases in three configurations in debug/release; c651f65 registers tests in existing GCC/Clang gate. Nominal 4896 success comparisons and 36 failing-process comparisons per C compiler. Independent stage materialization, deterministic PRNG, first failure operands/source line and preceding stdout sentinel. Generated artifacts retained on failure. No production compiler or defaults changed. Gate not executed here; verify runtime/compile time and diagnostic spelling locally. Coverage restricted to generated integer pipelines, no allocation-failure or general effects/ownership oracle yet. Next full gate, then proof rejection/engagement and sabotage evidence before graduation.
