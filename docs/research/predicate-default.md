# Predicated reduction default candidate

Promote existing bounded scalar predication without changing eligibility or enabling SIMD. Existing golden predicated_pipeline_reference checks independent Rust results for lengths 0..33, extreme rejected values and signed pipelines across scalar/vector configurations. New targeted test checks default, off and on in release and debug with SIMD disabled. Validation and isolated performance measurement pending. Canonical profile remains off.
