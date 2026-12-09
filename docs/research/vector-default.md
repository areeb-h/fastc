# Portable vector default candidate

Enable existing guarded baseline vector and CPU-dispatched AVX2 lowering by default. Generated wide helpers use target attributes and runtime CPU feature checks; baseline vector code is guarded by target architecture and SSE2/NEON macros. Existing scalar fallback and semantic guards are unchanged. AVX-512, mask elision, unrolling, mixed precision and direct tuning remain opt-in. No new hardware performance claim; targeted and broad regression validation pending. Scanner comparison explicitly disables these flags.
