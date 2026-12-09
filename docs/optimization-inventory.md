# Optimization inventory

Current CLI defaults inspected at 99d372e; empty overrides rejected at f90dca3. Defaults are not proof of release readiness.

| Switch | Auto | Disposition |
|---|---|---|
| FASTC_SYMBOLIC | on | Combined oracle validation |
| FASTC_PREDICATE | on | Reassess profitability; historical null result |
| FASTC_SIMD | on | Validate baseline and fallback |
| FASTC_SIMD_WIDE | on | Validate AVX2 dispatch and fallback |
| FASTC_SIMD_MAX | on | Research candidate; full gate and portability validation pending |
| FASTC_SIMD_MASK | off | Require matched profitability |
| FASTC_SIMD_UNROLL | off | Require matched profitability |
| FASTC_SIMD_NARROW | off | Historical regression; do not promote |
| FASTC_SIMD_DIRECT_TUNE | off | Candidate after matched measurements |
| FASTC_PIPELINE_LAYOUT | on | Combined oracle and layout audit |
| FASTC_OWNERSHIP_TRANSFER | on | Cleanup and aliasing audit |
| FASTC_STRING_MATCH | on | Lifetime and classifier audit |

Canonical profile disables optional transformations and rejects explicit enables. Audit parent-disabled configurations against existing fallback contract before changing dependency behavior. Historical oracle configurations deliberately exercise disabled parents.

## Validation checkpoints

- 91f4d30: user quick gate 10/10, 83 seconds; runtime 560, sanitized 558; GCC and Clang workspace tests passed; exhaustive success oracle excluded.
- 6ee7b82: user dev gate 67 library tests and Clippy, 0.213 seconds warm.
- 4482712 and 99d372e: user dev gate 82 unit tests and Clippy passed. Runtime cache version/PATH identity change has not yet received integration validation.
- Full current-revision gate, combined default/canonical differential evidence, and release performance measurements remain outstanding.

## Public interface policy

`FASTC_OPT_PROFILE` and the switches above are internal research controls, not supported application tuning knobs. Ordinary builds select proven transformations automatically. Retain reference execution for differential testing. Do not graduate experimental passes without correctness and profitability evidence. Hiding controls from help is transitional; production isolation remains outstanding.

- cade9e4: combined predicated pipeline reference test passed on user host in 17.77 seconds. This establishes output parity for tested configurations, not actual ISA engagement or portability. AVX-512 is now a research default candidate; retain canonical and explicit research overrides until release certification.
