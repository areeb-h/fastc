# Symbolic default candidate

Enable the existing FC_SYMBOLIC guarded reductions by default in CLI native compilation, retaining FASTC_SYMBOLIC=0 as canonical fallback. No changes to proof conditions or runtime algorithms. Test unset, enabled and disabled modes against the existing virtual pipeline workload in release and sanitizer modes. This does not promote other pipeline layout or SIMD flags. Prior measured gains are workload-specific; default promotion requires local targeted and broader regression validation. Research branch only.
