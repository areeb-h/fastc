# Ownership transfer default candidate

Enable the existing restricted fresh immutable integer-array return transfer in CLI defaults. No expansion to parameter returns or arbitrary aliases. The canonical emitter API and explicit FASTC_OWNERSHIP_TRANSFER=0 remain unchanged. Test default output in native release and sanitizer modes, and compare generated C with explicit on/off. Existing lowering removes one retain/release pair per eligible return; runtime speedup is not yet measured. Research branch only; targeted and broader regression validation pending.
