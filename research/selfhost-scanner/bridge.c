/* Test-only adapter into generated static functions; not a supported FFI ABI. */
#define main scanner_generated_main
#include "scanner.generated.c"
#undef main
#include <stdlib.h>

void scanner_init(int debug) { fc_rt_init(debug != 0); }
int scanner_finish(void) { return fc_rt_finish(0); }
void *scanner_text(const char *bytes, size_t len) { return fc_str_new(bytes, len); }
void scanner_text_free(void *text) { fc_str_release(text); }
int64_t scanner_keyword(void *text, int span) {
    return span ? keyword_span_fn(text, 0, fc_str_byte_count(text)) : keyword_fn(text);
}
size_t scanner_tokens(void *text, int64_t *out, size_t capacity, int span) {
    FcArr *tokens = scan_fn(text, span == 0);
    if (tokens->len > capacity) abort();
    ScanToken_t *data = tokens->data;
    for (size_t i = 0; i < tokens->len; i++) {
        out[i * 3] = data[i].kind_;
        out[i * 3 + 1] = data[i].start_;
        out[i * 3 + 2] = data[i].end_;
    }
    size_t len = tokens->len;
    fc_arr_release(tokens);
    return len;
}
uint64_t scanner_digest(void *text, int span) {
    FcArr *tokens = scan_fn(text, span == 0);
    ScanToken_t *data = tokens->data;
    uint64_t digest = 0;
    for (size_t i = 0; i < tokens->len; i++) {
        digest = digest * 31 + (uint64_t)data[i].kind_;
        digest = digest * 31 + (uint64_t)data[i].start_;
        digest = digest * 31 + (uint64_t)data[i].end_;
    }
    fc_arr_release(tokens);
    return digest;
}
uint64_t scanner_keywords(void **words, size_t len, int span) {
    uint64_t digest = 0;
    for (size_t i = 0; i < len; i++) digest = digest * 31 + (uint64_t)scanner_keyword(words[i], span);
    return digest;
}
/* Installed only for the separate allocation-count run, never timing runs. */
static FcAlloc allocation_parent;
static uint64_t allocation_calls, allocation_bytes;
static void *count_alloc(void *ctx, void *old, size_t old_size, size_t new_size) {
    (void)ctx;
    if (new_size) { allocation_calls++; allocation_bytes += new_size; }
    return allocation_parent.fn(allocation_parent.ctx, old, old_size, new_size);
}
void scanner_count_start(void) {
    allocation_parent = fc_rt_al;
    allocation_calls = allocation_bytes = 0;
    fc_rt_al = (FcAlloc){ count_alloc, NULL };
}
uint64_t scanner_count_calls(void) { return allocation_calls; }
uint64_t scanner_count_bytes(void) { return allocation_bytes; }
void scanner_count_stop(void) { fc_rt_al = allocation_parent; }
