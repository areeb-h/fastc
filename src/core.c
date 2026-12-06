#include "fastc/core.h"
#include "fastc/result.h"

#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static _Noreturn void die(void) {
    fflush(stderr);
    abort();
}

void fc_panic_at(const char *file, int line, const char *fmt, ...) {
    fflush(stdout);
    fprintf(stderr, "panic at %s:%d: ", file, line);
    va_list ap;
    va_start(ap, fmt);
    vfprintf(stderr, fmt, ap);
    va_end(ap);
    fputc('\n', stderr);
    die();
}

void fc_ensure_failed(const char *file, int line, const char *cond, const char *fmt, ...) {
    fflush(stdout);
    fprintf(stderr, "panic at %s:%d: ensure(%s) failed", file, line, cond);
    if (strcmp(fmt, ": ") != 0) { /* a message was given */
        va_list ap;
        va_start(ap, fmt);
        vfprintf(stderr, fmt, ap);
        va_end(ap);
    }
    fputc('\n', stderr);
    die();
}

void fc_panic_bounds(const char *file, int line, usize index, usize len) {
    if ((isize)index < 0)
        fc_panic_at(file, line, "index %td is negative (len %zu)", (isize)index, len);
    fc_panic_at(file, line, "index %zu out of bounds (len %zu)", index, len);
}

void fc_panic_range(const char *file, int line, usize lo, usize hi, usize len) {
    fc_panic_at(file, line, "range [%zu, %zu) out of bounds (len %zu)", lo, hi, len);
}

void fc_panic_unwrap(const char *file, int line, Error err) {
    fc_panic_at(file, line, "unwrap() on %s: %s (error created at %s:%d)",
                error_name(err.code), err.msg ? err.msg : "(no message)",
                err.file ? err.file : "?", (int)err.line);
}

usize fc_mul_size(usize a, usize b) {
    usize r;
    if (__builtin_mul_overflow(a, b, &r)) panic("size overflow: %zu * %zu", a, b);
    return r;
}

const char *error_name(i32 code) {
    switch (code) {
    case ERR_NONE:      return "ERR_NONE";
    case ERR_INVALID:   return "ERR_INVALID";
    case ERR_PARSE:     return "ERR_PARSE";
    case ERR_OVERFLOW:  return "ERR_OVERFLOW";
    case ERR_NOT_FOUND: return "ERR_NOT_FOUND";
    case ERR_IO:        return "ERR_IO";
    default:            return code >= ERR_USER ? "user error" : "unknown error";
    }
}

void fc_drop_malloc(void *ptr_to_ptr) {
    free(*(void **)ptr_to_ptr);
    *(void **)ptr_to_ptr = NULL;
}
