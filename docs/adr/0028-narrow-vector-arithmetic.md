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
