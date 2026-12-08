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
