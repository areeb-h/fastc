/* The std.log shim (ADR 0063; ADR 0042, section 8): which levels are on,
 * from FASTC_LOG, and each event written as one line on stderr, JSON
 * (`fastc.log/1`) or text when stderr is a terminal. */
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>
#include <pthread.h>
#ifdef __linux__
#include <sys/random.h>
#endif
/* The runtime, for the panic hook. Shims come before it in the generated
 * C; it is guarded. */
#include "fastc/rt.h"

#define FASTC_LOG_MODULES 32
#define FASTC_LOG_LINE 65536

static const char *const fastc_log_names[] = { "debug", "info", "warn", "error", "off" };

static struct {
    bool ready;
    bool text;
    int level;
    int count;
    char modules[FASTC_LOG_MODULES][64];
    int levels[FASTC_LOG_MODULES];
    char line[FASTC_LOG_LINE];
    size_t used;
    /* Where the fields start, kept if the event is over its limit. */
    size_t fields;
    bool truncated;
    bool over;
} fastc_log;

static int fastc_log_level_named(const char *s, size_t n) {
    for (int i = 0; i < 5; i++) {
        if (strlen(fastc_log_names[i]) == n && strncmp(fastc_log_names[i], s, n) == 0) return i;
    }
    return -1;
}

/* FASTC_LOG=warn,billing=debug: a level for every module, then a level
 * for each module named. Anything else is reported once and ignored. */
static void fastc_log_setup(void) {
    fastc_log.ready = true;
    fastc_log.level = 1;
    const char *format = getenv("FASTC_LOG_FORMAT");
    fastc_log.text = format ? strcmp(format, "text") == 0 : isatty(2);
    const char *spec = getenv("FASTC_LOG");
    for (const char *at = spec; at && *at;) {
        const char *end = strchr(at, ',');
        size_t n = end ? (size_t)(end - at) : strlen(at);
        const char *eq = memchr(at, '=', n);
        int level = eq ? fastc_log_level_named(eq + 1, n - (size_t)(eq + 1 - at)) : fastc_log_level_named(at, n);
        size_t name = eq ? (size_t)(eq - at) : 0;
        if (level < 0 || name >= sizeof fastc_log.modules[0] || (eq && name == 0) || (eq && fastc_log.count == FASTC_LOG_MODULES)) {
            fprintf(stderr, "fastc.log: ignoring `%.*s` in FASTC_LOG: write a level (debug, info, warn, error, off), or module=level\n", (int)n, at);
        } else if (eq) {
            memcpy(fastc_log.modules[fastc_log.count], at, name);
            fastc_log.modules[fastc_log.count][name] = '\0';
            fastc_log.levels[fastc_log.count++] = level;
        } else {
            fastc_log.level = level;
        }
        at = end ? end + 1 : NULL;
    }
}

static inline __attribute__((unused)) bool fastc_log_enabled(int level, const char *module) {
    if (!fastc_log.ready) fastc_log_setup();
    int floor = fastc_log.level;
    for (int i = 0; i < fastc_log.count; i++) {
        if (strcmp(fastc_log.modules[i], module) == 0) floor = fastc_log.levels[i];
    }
    return level >= floor;
}

/* The ADR's default limits: the longest string written, in bytes before
 * escaping, and the longest event, past which its fields are dropped.
 * The buffer holds the fixed keys at their longest with room to spare. */
#define FASTC_LOG_MAX_FIELD 2048
#define FASTC_LOG_MAX_EVENT 8192
#define FASTC_LOG_CLOSING 32

static void fastc_log_add(const char *s, size_t n) {
    if (fastc_log.used + n > FASTC_LOG_LINE - FASTC_LOG_CLOSING) {
        fastc_log.over = true;
        return;
    }
    memcpy(fastc_log.line + fastc_log.used, s, n);
    fastc_log.used += n;
}

static void fastc_log_put(const char *s) { fastc_log_add(s, strlen(s)); }

/* `s` with control characters escaped, so no value can start a new
 * line; quoted when `quoted`, with quotes and backslashes escaped as
 * JSON's, so none can end the string. A string over the limit is cut at
 * a UTF-8 boundary and the event marked. */
static void fastc_log_escaped(const char *s, bool quoted) {
    size_t n = strlen(s);
    if (n > FASTC_LOG_MAX_FIELD) {
        n = FASTC_LOG_MAX_FIELD;
        while (n > 0 && ((unsigned char)s[n] & 0xc0) == 0x80) n--;
        fastc_log.truncated = true;
    }
    if (quoted) fastc_log_add("\"", 1);
    for (size_t i = 0; i < n; i++) {
        unsigned char c = (unsigned char)s[i];
        char buf[8];
        if (quoted && (c == '"' || c == '\\')) {
            buf[0] = '\\';
            buf[1] = (char)c;
            fastc_log_add(buf, 2);
        } else if (c < 0x20 || c == 0x7f) {
            snprintf(buf, sizeof buf, "\\u%04x", c);
            fastc_log_add(buf, 6);
        } else {
            fastc_log_add((const char *)&s[i], 1);
        }
    }
    if (quoted) fastc_log_add("\"", 1);
}

/* The request a worker is answering (ADR 0063 section 7): set and
 * cleared only by std.http, and written on every line while it runs. A
 * worker answers one request at a time. */
static struct {
    bool on;
    char request_id[33];
    char trace_id[33];
    char span_id[17];
    char parent_span_id[17];
    char route[256];
} fastc_ctx;

/* Random bytes for IDs, drawn 4 KiB at a time: one system call per 170
 * requests. A forked worker empties what it inherited, so no two
 * processes write the same ID. */
static struct {
    unsigned char bytes[4096];
    size_t left;
    bool watched;
} fastc_log_pool;

static void fastc_log_pool_forked(void) { fastc_log_pool.left = 0; }

static void fastc_log_pool_fill(void) {
    if (!fastc_log_pool.watched) {
        pthread_atfork(NULL, NULL, fastc_log_pool_forked);
        fastc_log_pool.watched = true;
    }
    size_t got = 0;
#ifdef __linux__
    while (got < sizeof fastc_log_pool.bytes) {
        ssize_t r = getrandom(fastc_log_pool.bytes + got, sizeof fastc_log_pool.bytes - got, 0);
        if (r <= 0) break;
        got += (size_t)r;
    }
#endif
    if (got < sizeof fastc_log_pool.bytes) {
        FILE *f = fopen("/dev/urandom", "rb");
        if (!f || fread(fastc_log_pool.bytes, 1, sizeof fastc_log_pool.bytes, f) != sizeof fastc_log_pool.bytes) {
            fc_panic(__FILE__, __LINE__, "std.log: no random source for a request ID");
        }
        fclose(f);
    }
    fastc_log_pool.left = sizeof fastc_log_pool.bytes;
}

/* `n` random bytes as lowercase hex in `out`, which holds 2n + 1. Each
 * byte is used once. */
static void fastc_log_random_hex(char *out, size_t n) {
    static const char digits[] = "0123456789abcdef";
    if (fastc_log_pool.left < n) fastc_log_pool_fill();
    const unsigned char *b = fastc_log_pool.bytes + sizeof fastc_log_pool.bytes - fastc_log_pool.left;
    for (size_t i = 0; i < n; i++) {
        out[2 * i] = digits[b[i] >> 4];
        out[2 * i + 1] = digits[b[i] & 15];
    }
    out[2 * n] = '\0';
    memset((void *)b, 0, n);
    fastc_log_pool.left -= n;
}

/* Whether `s` is `n` lowercase hex digits, not all zero. */
static bool fastc_log_hex_id(const char *s, size_t n) {
    bool nonzero = false;
    for (size_t i = 0; i < n; i++) {
        char c = s[i];
        if (!((c >= '0' && c <= '9') || (c >= 'a' && c <= 'f'))) return false;
        nonzero |= c != '0';
    }
    return nonzero;
}

static void fastc_log_panicked(const char *file, int line, const char *message);

/* Starts a request: a new request ID and span, and the trace of a valid
 * W3C `traceparent` (`00-<32 hex>-<16 hex>-<2 hex>`) or a new one. */
static inline __attribute__((unused)) void fastc_log_request_begin(const char *traceparent) {
    fastc_ctx.on = true;
    fastc_log_random_hex(fastc_ctx.request_id, 16);
    fastc_log_random_hex(fastc_ctx.span_id, 8);
    const char *t = traceparent;
    if (strlen(t) == 55 && strncmp(t, "00-", 3) == 0 && t[35] == '-' && t[52] == '-'
        && fastc_log_hex_id(t + 3, 32) && fastc_log_hex_id(t + 36, 16)) {
        memcpy(fastc_ctx.trace_id, t + 3, 32);
        fastc_ctx.trace_id[32] = '\0';
        memcpy(fastc_ctx.parent_span_id, t + 36, 16);
        fastc_ctx.parent_span_id[16] = '\0';
    } else {
        fastc_log_random_hex(fastc_ctx.trace_id, 16);
        fastc_ctx.parent_span_id[0] = '\0';
    }
    strcpy(fastc_ctx.route, "unmatched");
    fc_panic_hook = fastc_log_panicked;
}

/* The pattern of the route answering, like `GET /tasks/{id}`. */
static inline __attribute__((unused)) void fastc_log_request_route(const char *route) {
    snprintf(fastc_ctx.route, sizeof fastc_ctx.route, "%s", route);
}

/* The request ID while a request runs, otherwise "". */
static inline __attribute__((unused)) const char *fastc_log_request_id(void) {
    return fastc_ctx.on ? fastc_ctx.request_id : "";
}

static inline __attribute__((unused)) void fastc_log_request_end(void) {
    fastc_ctx.on = false;
    fc_panic_hook = NULL;
}

/* The request's keys, after the fixed ones. */
static void fastc_log_context(void) {
    if (!fastc_ctx.on) return;
    fastc_log_put(",\"request_id\":\"");
    fastc_log_put(fastc_ctx.request_id);
    fastc_log_put("\",\"trace_id\":\"");
    fastc_log_put(fastc_ctx.trace_id);
    fastc_log_put("\",\"span_id\":\"");
    fastc_log_put(fastc_ctx.span_id);
    if (fastc_ctx.parent_span_id[0]) {
        fastc_log_put("\",\"parent_span_id\":\"");
        fastc_log_put(fastc_ctx.parent_span_id);
    }
    fastc_log_put("\",\"route\":");
    fastc_log_escaped(fastc_ctx.route, true);
}

/* Starts an event's line: the time, level, event, message, module and
 * call site. Fields follow, then fastc_log_end writes it. */
static inline __attribute__((unused)) void fastc_log_begin(int level, const char *event, const char *module, const char *at, const char *message) {
    struct timespec ts;
    clock_gettime(CLOCK_REALTIME, &ts);
    struct tm tm;
    gmtime_r(&ts.tv_sec, &tm);
    char when[96];
    fastc_log.used = 0;
    fastc_log.truncated = false;
    fastc_log.over = false;
    if (fastc_log.text) {
        snprintf(when, sizeof when, "%02d:%02d:%02d.%03ld ", tm.tm_hour, tm.tm_min, tm.tm_sec, ts.tv_nsec / 1000000);
        static const char *const shown[] = { "DEBUG ", "INFO  ", "WARN  ", "ERROR " };
        fastc_log_put(when);
        fastc_log_put(shown[level]);
        fastc_log_escaped(module, false);
        fastc_log_put("  ");
        fastc_log_escaped(message, false);
    } else {
        snprintf(when, sizeof when, "%04d-%02d-%02dT%02d:%02d:%02d.%06ldZ", tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday,
            tm.tm_hour, tm.tm_min, tm.tm_sec, ts.tv_nsec / 1000);
        fastc_log_put("{\"ts\":\"");
        fastc_log_put(when);
        fastc_log_put("\",\"level\":\"");
        fastc_log_put(fastc_log_names[level]);
        fastc_log_put("\",\"event\":");
        fastc_log_escaped(event, true);
        fastc_log_put(",\"msg\":");
        fastc_log_escaped(message, true);
        fastc_log_put(",\"module\":");
        fastc_log_escaped(module, true);
        fastc_log_put(",\"at\":");
        fastc_log_escaped(at, true);
        fastc_log_context();
        fastc_log_put(",\"fields\":{");
    }
    fastc_log.fields = fastc_log.used;
}

/* A field: `kind` 0 is a number or boolean written as it is, 1 a string,
 * 2 a float, a string when it isn't finite. */
static inline __attribute__((unused)) void fastc_log_field(int first, const char *key, int kind, const char *text) {
    bool raw = kind == 0 || (kind == 2 && !strpbrk(text, "in"));
    if (fastc_log.text) {
        fastc_log_put(first ? "  " : " ");
        fastc_log_escaped(key, false);
        fastc_log_put("=");
        fastc_log_escaped(text, !raw);
        return;
    }
    if (!first) fastc_log_put(",");
    fastc_log_escaped(key, true);
    fastc_log_put(":");
    if (raw) fastc_log_put(text); else fastc_log_escaped(text, true);
}

/* Closes the line and writes it whole. An event over its limit keeps its
 * fixed keys and drops its fields. */
static inline __attribute__((unused)) void fastc_log_end(void) {
    if (fastc_log.over || fastc_log.used > FASTC_LOG_MAX_EVENT) {
        fastc_log.used = fastc_log.fields;
        fastc_log.truncated = true;
    }
    if (fastc_log.text && fastc_ctx.on) {
        fastc_log_put("  request_id=");
        fastc_log_put(fastc_ctx.request_id);
        fastc_log_put(" route=");
        fastc_log_escaped(fastc_ctx.route, true);
    }
    const char *closing = fastc_log.text ? (fastc_log.truncated ? "  truncated=true\n" : "\n")
        : (fastc_log.truncated ? "},\"truncated\":true}\n" : "}}\n");
    memcpy(fastc_log.line + fastc_log.used, closing, strlen(closing));
    fastc_log.used += strlen(closing);
    for (size_t done = 0; done < fastc_log.used;) {
        ssize_t n = write(2, fastc_log.line + done, fastc_log.used - done);
        if (n <= 0) break;
        done += (size_t)n;
    }
}

/* A panic while a request runs: an `error` event, `panic`, with the
 * request's context, the call site and the message (section 9). */
static void fastc_log_panicked(const char *file, int line, const char *message) {
    if (!fastc_log.ready) fastc_log_setup();
    const char *slash = strrchr(file, '/');
    const char *base = slash ? slash + 1 : file;
    char at[300], module[64];
    snprintf(at, sizeof at, "%s:%d", base, line);
    snprintf(module, sizeof module, "%.*s", (int)strcspn(base, "."), base);
    fastc_log_begin(3, "panic", module, at, message);
    fastc_log_end();
}
