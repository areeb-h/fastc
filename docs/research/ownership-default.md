# Ownership transfer default candidate

Historical: retired by ADR 0067 O3 (2026-12-13). `FASTC_OWNERSHIP_TRANSFER` and its lowering are removed; moves at the last use (`FASTC_OWNERSHIP_MOVE`) replace them.

Enable the existing restricted fresh immutable integer-array return transfer in CLI defaults. No expansion to parameter returns or arbitrary aliases. The canonical emitter API and explicit FASTC_OWNERSHIP_TRANSFER=0 remain unchanged. Test default output in native release and sanitizer modes, and compare generated C with explicit on/off. Existing lowering removes one retain/release pair per eligible return; runtime speedup is not yet measured. Research branch only; targeted and broader regression validation pending. ADR 0067 (accepted) replaces this restricted transfer with path-sensitive last-use transfer in its slice O3.
