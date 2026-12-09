# Bounded native artifact lock waiting

Each contended artifact lock has a 120-second wait budget, with exponential sleep from 1 to 32 ms. Uncontended acquisition does not sleep. Timeout fails closed; no lock stealing or unlocked build fallback. This bounds lock waiting only, not native compiler execution or filesystem stalls. The fixed deadline is provisional and intentionally not configurable yet. A Unix regression test exercises immediate timeout and acquisition after release. Complete toolchain identity remains unresolved.
