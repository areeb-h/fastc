# ADR 0026: Vector mask elision

Experimental FASTC_SIMD_MASK=1, default off. Applies only to explicit
vector pipelines already proven total on active lanes and bounded for
nonnegative accumulation. The final live mask is never removed.

Track a conservative interval for every physical lane, starting at the
original source interval. Filters are total on all i64 values, so need
no replacement and never refine the physical interval. For each map,
try the existing map_bound on the physical interval. If successful,
evaluate unchanged and propagate the resulting interval. Otherwise
replace inactive inputs with the proven active input lower endpoint;
evaluate using the active input interval and propagate its output
interval to all lanes. Active lane values are unchanged. Inactive lanes
cannot be revived because each filter ANDs its result with live.
The existing active output/count proof bounds all nonnegative
contributions, independent of inactive outputs.

Use one shared semantic plan for two/four/eight lane lowering. Preserve
old lowering with compile-time experiment switch, do not modify scalar
or checked paths. Test both elided and retained substitutions, extreme
rejected values, negative intermediate values, odd tails, and all
supported vector widths. Compare output and native instruction mix;
no performance claim or default promotion before validation.

### Mask elision implementation checkpoint

ADR 0026 a3f8b11 defines separate physical-lane interval propagation and permanent active mask. 7be4392 adds vector_replacements in semantic.rs, starting FULL for physical i64 arrays; filters never narrow physical lanes, maps use map_bound over physical interval when possible, otherwise substitute stage.input.lo for inactive lanes and propagate the proven active output interval. 57b4d8a emits independent FC_SIMD_MASK branches only at stages whose substitutions can be elided, for two/four/eight lanes. Final live mask retained. c0f14a1 adds FASTC_SIMD_MASK default off and invalid-value rejection. 032c51d extends oracle to all three widths with mask elision; 91176b3 adds signed intermediate and later rejection pipeline, 34 lengths, extreme rejected inputs, independent Rust sums. 6d93edf adds bench/simd_mask.sh holding symbolic and all vector widths on, predication off; earlier benchmark scripts pin mask off. No compilation or benchmark execution here. Next local gate and BENCH_RUNS=30 bash bench/simd_mask.sh; inspect both hot loops for redundant masked affine addition elimination. Subsequent independent accumulators and narrow lanes remain planned. No default promotion or relaxed arithmetic semantics.

### Mask elision gate and benchmark checkpoint

User gate at 321c7eee9fb1576a5d42d2b5943e76a9939bea05 passed 10/10 stages in 43s; native 530/530, sanitizer 528/528, GCC/Clang golden 25/25 each, unit suites 10/3/8. Growth arrays 2.0–2.2x, maps 3.2–4.8x, strings 3.1x. GCC 13.3.0 on WSL2 Linux 6.18.58.1 x86_64, 30 alternating runs, symbolic and all vector widths enabled, predication disabled. Both modes produced independent oracle 2700289920. Mask off min/median/max us 18425/18982.5/24202; on 18043/18729.5/22110. Median ratio 1.01351x, reduction 1.3328%, 253 us absolute. Small observed improvement, not a statistically established effect; raw samples/disassembly user-local target/mask-simd-bench/run.LcsZhzFt. Includes construction/startup. Need inspect helper instruction differences, particularly repeated masked affine add; do not claim removed machine instructions yet. Next independent accumulators and narrow lanes. No default changes. Documentation only.
