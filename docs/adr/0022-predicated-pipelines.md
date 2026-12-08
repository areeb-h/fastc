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
