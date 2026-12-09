#include "abi.h"
#define main scanner_generated_main
#include "scanner.generated.c"
#undef main

uint32_t fc_abi_version(void) { return FC_ABI_VERSION; }

/* Host must initialize the Fastc runtime before calling and finish it
 * after all calls. This adapter is not a production export mechanism. */
int32_t fc_abi_keyword(const uint8_t *input, size_t length, int64_t *result) {
    if (!result || (!input && length)) return FC_ABI_INVALID;
    if (length > 4096) return FC_ABI_LIMIT;
    /* Restrict to ASCII so constructing FcStr cannot violate UTF-8. */
    for (size_t i = 0; i < length; ++i)
        if (input[i] > 127) return FC_ABI_INVALID;
    FcStr *s = fc_str_new(length ? (const char *)input : "", length);
    int64_t value = keyword_fn(s);
    fc_str_release(s);
    *result = value;
    return FC_ABI_OK;
}

/* Experimental only: pinned scanner keyword function is a literal match
 * returning a scalar. Never pass this view to arbitrary generated code. */
int32_t fc_abi_keyword_view(const uint8_t *input, size_t length, int64_t *result) {
    if (!result || (!input && length)) return FC_ABI_INVALID;
    if (length > 4096) return FC_ABI_LIMIT;
    for (size_t i = 0; i < length; ++i)
        if (input[i] > 127) return FC_ABI_INVALID;
    FcStr view = { { -1 }, length, length ? (const char *)input : "", 0 };
    *result = keyword_fn(&view);
    return FC_ABI_OK;
}
void fc_abi_init(void) { fc_rt_init(true); }
int fc_abi_finish(void) { return fc_rt_finish(0); }
