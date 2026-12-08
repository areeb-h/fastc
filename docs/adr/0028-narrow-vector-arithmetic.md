# ADR 0028: Mixed precision vector arithmetic

Experimental FASTC_SIMD_NARROW=1. Initially AVX-512 helpers only, and
only in the caller's existing bounded i32 accumulation arm. Preserve
the physical i64 array ABI. Process sixteen elements as two eight-lane
i64 vectors through a leading sequence of total filters. At a proven
transition before the first map, replace inactive lanes with the active
interval lower endpoint, convert both vectors and their masks exactly
to i32, and combine into sixteen i32 lanes. Later maps and predicates
must have every integer intermediate and literal independently proven
within signed i32, using the active interval and mandatory safe operand
substitution at each stage. No speculative narrowing of arbitrary i64
values. Reject unsupported expressions, missing leading filters, or
unproved widths. Keep final mask and bounded i32 vector accumulation.
Horizontal sum uses widened i64 arithmetic. Existing whole-sum proof
includes seed, so all subset sums fit signed i32. Consume full sixteen
element groups, then existing eight/four/two/scalar tails. Target
AVX512F/DQ runtime checks and scalar ABI as ADR 0025. No change to
storage, language integer semantics, ordered checked arm, or defaults.

Compare narrow off/on with other flags pinned. Test extreme rejected
i64 inputs that alias valid i32 values, signed intermediates, all tail
residues, and rejection of intermediate overflow even when final
result fits. Validate GCC/Clang, sanitizers and actual packed dword
instructions. No performance claim until measured. Storage narrowing,
AVX2 narrow support and independent narrow accumulators are separate.

### Mixed precision SIMD implementation checkpoint

239cf66 specifies a full-width filter prefix, exact inactive-lane replacement and conversion, sixteen i32 lanes under existing bounded i32 accumulation guard. 8bc4224 adds recursive narrow_vector_start proof of every integer literal/subexpression and stage input, not only final outputs; rejects wide intermediate arithmetic and unsupported maps. 47f2485 emits private AVX512F/DQ helpers loading two eight-lane i64 vectors, applying leading total filters, sanitizing before conversion, combining exact i32 halves and masks via compiler vector builtins, using mandatory safe substitutions for later stages and widening horizontal sum to i64. Consume full sixteen-element groups then existing vector and scalar tails. Only bounded i32 arm eligible, physical array remains i64. 678fcc3 adds FASTC_SIMD_NARROW default off; b3625f8 adds extreme rejected inputs that alias valid i32 values if truncated and mixed precision configurations to oracle. 924ba52 adds proof unit cases, including rejection of wide intermediate and comparison literal even if final result fits. e12754e adds bench/simd_narrow.sh; earlier scripts pin narrow off. No compilation or timing performed here. Next local gate and BENCH_RUNS=30 bash bench/simd_narrow.sh; inspect packed dword instructions and conversion costs. Narrow helper does not use unrolling or mask elision internally; those remain active on fallback. AVX2 narrow execution, narrow physical storage, virtual SIMD, and optimization graduation outstanding. No defaults changed.

### Mixed precision validation and negative performance result

User gate at 291485bc0a27be7dec877cefd9b3fd9112116924 passed 10/10 stages in 50s, native 530/530, sanitizer 528/528, GCC/Clang golden 25/25 each, compiler suites 11/3/8. Growth arrays 1.5–2.2x, maps 3.2–5.1x, strings 3.1–3.2x. WSL2 Linux 6.18.58.1 x86_64 GCC 13.3.0, 30 alternating runs, all previous vector flags including mask/unroll enabled, predication disabled. Both modes matched independent oracle 2700289920. Narrow off min/median/max us 17507/18533/21944; on 20562/21254/24243. Median ratio 0.87198x; latency increase 14.6819%, 2721 us absolute. Negative observed result: do not graduate current mixed precision strategy. User-local samples and disassembly target/narrow-simd-bench/run.xOKixIUt. Includes construction/startup. Conversion and packing overhead are plausible causes, not verified; narrow helper also lacks internal mask elision/unrolling, so this is a whole-strategy comparison, not isolated arithmetic width. Preserve recursive width proofs for direct narrow storage research. Inspect generated helper; next prioritize physical storage and direct narrow loads with sound representation/escape proof, then matched benchmarks and graduation. No production/default changes in this checkpoint.
