/* Error handling, C style: a status code, the value through a pointer,
 * the error's details through another. */
#include <inttypes.h>
#include <stdbool.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

enum { OK, PARSE_ERROR, TOO_BIG };
typedef struct { int64_t line; const char *text; int64_t value; } Err;

static bool to_int(const char *s, int64_t *out) {
    const char *p = s;
    bool neg = false;
    if (*p == '-' || *p == '+') neg = *p++ == '-';
    if (!*p) return false;
    int64_t v = 0;
    for (; *p; p++) {
        if (*p < '0' || *p > '9') return false;
        if (__builtin_mul_overflow(v, 10, &v) || __builtin_sub_overflow(v, *p - '0', &v)) return false;
    }
    if (!neg && v == INT64_MIN) return false;
    *out = neg ? v : -v;
    return true;
}

static int parse(int64_t line, const char *s, int64_t *out, Err *err) {
    if (!to_int(s, out)) { err->line = line; err->text = s; return PARSE_ERROR; }
    return OK;
}

static int limited(int64_t n, int64_t *out, Err *err) {
    if (n > 900000) { err->value = n; return TOO_BIG; }
    *out = n;
    return OK;
}

static int score(int64_t line, const char *s, int64_t *out, Err *err) {
    int64_t n, m;
    int rc = parse(line, s, &n, err);
    if (rc) return rc;
    rc = limited(n, &m, err);
    if (rc) return rc;
    *out = m % 1000;
    return OK;
}

static int step(int64_t line, const char *s, int64_t *out, Err *err) {
    int64_t v;
    int rc = score(line, s, &v, err);
    if (rc) return rc;
    *out = v + 1;
    return OK;
}

int main(void) {
    enum { N = 200000 };
    char **xs = malloc(N * sizeof *xs);
    for (int64_t i = 0; i < N; i++) {
        char buf[32];
        if (i % 10 == 7) snprintf(buf, sizeof buf, "x%" PRId64, i);
        else snprintf(buf, sizeof buf, "%" PRId64, i * 7919 % 1000000);
        xs[i] = strdup(buf);
    }
    int64_t sum = 0, bad = 0, big = 0;
    for (int r = 0; r < 50; r++) {
        for (int64_t i = 0; i < N; i++) {
            int64_t v;
            Err e;
            int rc = step(i, xs[i], &v, &e);
            if (rc == PARSE_ERROR) bad++;
            else if (rc == TOO_BIG) big++;
            else sum += v;
        }
    }
    printf("%" PRId64 " %" PRId64 " %" PRId64 "\n", sum, bad, big);
    for (int64_t i = 0; i < N; i++) free(xs[i]);
    free(xs);
    return 0;
}
