# ADR 0030: Direct narrow loads

Experimental, under existing FASTC_PIPELINE_LAYOUT and symbolic/SIMD/wide/max
settings. No new flag: disabling SIMD gives the narrow scalar reference.
Do not require FASTC_SIMD_NARROW (the slower mixed precision experiment).

Initially support signed/unsigned 8- and 16-bit physical local arrays.
Prove all integer subexpressions fit i32 for the entire physical type
domain, ignoring filter refinement. Filters are total; rejected lanes
remain rejected by ANDing live masks. All lanes can execute maps without
substitution because the full physical interval is independently proven.
Reject unsupported operations and any failed proof. Only enter in the
existing bounded nonnegative i32 accumulation arm. Use exact signed or
unsigned widening from sixteen stored values to sixteen signed i32
lanes, memcpy loads, private scalar ABI AVX512F/DQ/BW target helper and
runtime feature guard. Complete batches only; scalar tail and materialized
fallback retain physical layout. Widen horizontal sum to i64; seed once.
No i64 helper may read a narrow array. No changes to public ABI or
defaults. i32/u32 physical storage support deferred.

Test all four eligible layouts, signed boundaries, tail lengths, rejected
lanes and wide intermediate rejection. Compare narrow scalar, narrow SIMD
and full-width SIMD on identical local workload; record descriptor,
assembly, timings and memory separately. User explain-c at a9c66b7
confirmed i16 allocation, checked writes and correct scalar/materialized
loads for pipeline_layout.fc (8 MB logical payload vs 32 MB).
