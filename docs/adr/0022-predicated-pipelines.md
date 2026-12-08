# ADR 0022: Predicated native pipelines

Status: experimental. FC_SYMBOLIC remains opt-in. FASTC_PREDICATE=1
additionally enables predication (default off); invalid nonempty values
are errors. No target-specific ISA or fast-math flags.

Only the existing bounded native accumulation arms may predicate a
pipeline. Their nonnegative seed and output/count proof already implies
every subset sum fits the selected width, even after reassociation.
Require at least one filter. Maintain a boolean live mask, combine
filter results with bitwise boolean AND. Before each map, substitute
the proven stage input lower endpoint for inactive elements. This
preserves the interval assumptions used for native arithmetic lowering.
Predicates are total on all signed integer inputs. Inactive lanes remain
inactive even if later predicates accept their placeholder. Accumulate
the selected value or zero; cast only the selected nonnegative value.
The ordered checked reducer must not use predication. Both physical
array and virtual-range loops share the same element lowering. No
change to mathematical summaries or allocation policy.

This produces a vectorization candidate, not guaranteed SIMD.
Compare predication off/on while holding symbolic mode on, validate
output and diagnostics, inspect the actual hot-loop machine code.
Retain scalar path via preprocessing. Explicit SIMD intrinsics only
after measured evidence establishes the need and target dispatch design.

### Predication implementation checkpoint

Validated polynomial baseline at 0fa5207; measured polynomial 42.86x and virtual 9.27x at 503cb07. ADR 0022 c0afffa specifies predication only in bounded native reductions. 857f23f adds FASTC_PREDICATE=0/1, default off, effective inside FC_SYMBOLIC, with strict invalid-value rejection and C flags in cache key. cf895fb emits an active mask, replaces inactive operands with stage.input.lo, and masks final contribution before narrowing. Existing checked loops unchanged. 9e8fc4e tests 34 lengths with extreme rejected inputs and mixed selectivity, three flag configurations, debug/release and invalid setting. 53c3a50 adds physical-array benchmark with 4M deterministic pseudorandom values and eight reductions (32M visits); independent Python sequential oracle computed 2700289920. 5ce47f8 adds bench/predicate.sh comparing predication off/on with symbolic enabled in both, retaining raw timing samples and disassembly. All compiler changes await full local gate; no actual SIMD or speedup claim yet. Next: gate, BENCH_RUNS=30 bash bench/predicate.sh, inspect actual hot loop for packed arithmetic; only then decide explicit vector lowering. No ISA requirement or changed defaults. Allocation exhaustion equivalence remains unresolved.
