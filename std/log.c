/* The std.log shim (ADR 0063; ADR 0042, section 8): which levels are on,
 * from FASTC_LOG, and each event as one line on stderr, JSON
 * (`fastc.log/1`) or text when stderr is a terminal.
 *
 * Nothing is allocated per event (section 12). The compiler formats an
 * event's message and fields with the runtime's formatter into `text`, a
 * fixed buffer; each is escaped and cut into `line`, in the worker's
 * buffer behind the lines that wait there, and the finished line joins
 * them. The buffers are allocated once,
 * at the first call, outside the runtime's allocator. The queue is
 * written when no request is running, at the end of a request, when it
 * fills, at an `error` event, at a panic and at exit (section 11). */
#include <errno.h>
#include <limits.h>
#include <poll.h>
#include <signal.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <time.h>
#include <unistd.h>
#include <pthread.h>
#ifdef __linux__
#include <sys/random.h>
#endif
/* The runtime, for FcBuf, the formatter's types and the panic hook.
 * Shims come before it in the generated C; it is guarded. */
#include "fastc/rt.h"

#define FASTC_LOG_MODULES 32
/* Room for an event's fixed keys and its fields at their escaped
 * longest; past FASTC_LOG_MAX_EVENT its fields are dropped. */
#define FASTC_LOG_LINE 65536
#define FASTC_LOG_CLOSING 64

static const char *const fastc_log_names[] = { "debug", "info", "warn", "error", "off" };

static struct {
    bool ready;
    /* This process writes its queue when SIGTERM stops it. */
    bool term_handled;
    bool text;
    /* stderr is a pipe, socket or terminal: tested before each write. */
    bool polled;
    int level;
    int count;
    char modules[FASTC_LOG_MODULES][64];
    int levels[FASTC_LOG_MODULES];
    /* The limits of section 11. */
    size_t max_field, max_event, buffer;
    /* The event being written, in the queue's room after its last line, so
     * that a finished line is where it waits; and where its fields start. */
    char *line;
    size_t used, fields;
    bool truncated, over;
    int level_now;
    /* The worker's buffer: finished lines waiting to be written. */
    char *queue;
    size_t queued;
    /* Lines dropped since the last one written. */
    unsigned long long dropped;
    /* What the compiler formats a message or a field into. */
    FcBuf scratch;
} fastc_log;

/* The defaults a project's fastc.toml compiles in, from its [log]
 * table, checked by the compiler; the environment overrides each when
 * the program runs (ADR 0063, "Slice 4 as implemented"). */
#ifndef FASTC_LOG_CONF_LEVEL
#define FASTC_LOG_CONF_LEVEL ""
#endif
#ifndef FASTC_LOG_CONF_FORMAT
#define FASTC_LOG_CONF_FORMAT "auto"
#endif
#ifndef FASTC_LOG_CONF_MAX_EVENT
#define FASTC_LOG_CONF_MAX_EVENT 8192
#endif
#ifndef FASTC_LOG_CONF_MAX_FIELD
#define FASTC_LOG_CONF_MAX_FIELD 2048
#endif
#ifndef FASTC_LOG_CONF_BUFFER
#define FASTC_LOG_CONF_BUFFER 65536
#endif

static int fastc_log_level_named(const char *s, size_t n) {
    for (int i = 0; i < 5; i++) {
        if (strlen(fastc_log_names[i]) == n && strncmp(fastc_log_names[i], s, n) == 0) return i;
    }
    return -1;
}

/* A limit from the environment, or its default when unset; one out of
 * range is reported and the default kept. */
static size_t fastc_log_limit(const char *name, size_t fallback, size_t least, size_t most) {
    const char *v = getenv(name);
    if (!v) return fallback;
    char *end;
    unsigned long long n = strtoull(v, &end, 10);
    if (*v == '\0' || *end != '\0' || n < least || n > most) {
        fprintf(stderr, "fastc.log: ignoring %s=%s: write a number of bytes from %zu to %zu\n", name, v, least, most);
        return fallback;
    }
    return (size_t)n;
}

static void fastc_log_exit(void);

/* FASTC_LOG=warn,billing=debug: a level for every module, then a level
 * for each module named. Anything else is reported once and ignored.
 * Each setting the environment doesn't give is fastc.toml's, or the
 * default. The sink's kind is found here, once. */
static void fastc_log_setup(void) {
    fastc_log.ready = true;
    fastc_log.level = 1;
    const char *format = getenv("FASTC_LOG_FORMAT");
    if (!format) format = FASTC_LOG_CONF_FORMAT;
    fastc_log.text = strcmp(format, "auto") == 0 ? isatty(2) : strcmp(format, "text") == 0;
    const char *spec = getenv("FASTC_LOG");
    if (!spec) spec = FASTC_LOG_CONF_LEVEL;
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
    fastc_log.max_event = fastc_log_limit("FASTC_LOG_MAX_EVENT", FASTC_LOG_CONF_MAX_EVENT, 512, FASTC_LOG_LINE / 8);
    size_t field = FASTC_LOG_CONF_MAX_FIELD < fastc_log.max_event ? FASTC_LOG_CONF_MAX_FIELD : fastc_log.max_event;
    fastc_log.max_field = fastc_log_limit("FASTC_LOG_MAX_FIELD", field, 16, fastc_log.max_event);
    size_t buffer = FASTC_LOG_CONF_BUFFER > fastc_log.max_event ? FASTC_LOG_CONF_BUFFER : fastc_log.max_event;
    fastc_log.buffer = fastc_log_limit("FASTC_LOG_BUFFER", buffer, fastc_log.max_event, (size_t)64 << 20);
    struct stat st;
    fastc_log.polled = fstat(2, &st) != 0 || S_ISFIFO(st.st_mode) || S_ISSOCK(st.st_mode) || isatty(2);
}

/* The buffers, made at the first line written: a program whose calls
 * are all below their level allocates nothing for logging. They come
 * from the runtime's heap, so allocation counts include them, and live
 * until exit, so debug builds' leak check doesn't track them. */
/* Where fastc_log_flush_within is, for a signal handler: 1 while it
 * writes, the first `fastc_log_written` bytes of the queue gone, and 2
 * while it moves the rest to the front, when the queue mustn't be read. */
static volatile sig_atomic_t fastc_log_flushing;
static volatile size_t fastc_log_written;

/* A forked process starts with an empty queue: its parent still owns
 * and writes the lines in it, and counts what it dropped. */
static void fastc_log_forked(void) {
    fastc_log.queued = 0;
    fastc_log.dropped = 0;
    fastc_log.term_handled = false;
}

static void fastc_log_buffers(void) {
    pthread_atfork(NULL, NULL, fastc_log_forked);
    /* Past the queue's limit, room for the line being written. */
    fastc_log.queue = fc_alloc(fc_heap, fastc_log.buffer + FASTC_LOG_LINE);
    char *text = fc_alloc(fc_heap, fastc_log.max_field + 8);
    if (!fastc_log.queue || !text) fc_panic(__FILE__, __LINE__, "std.log: no memory for its buffer");
    fastc_log.scratch = (FcBuf){ .ptr = text, .cap = fastc_log.max_field + 8, .fixed = true };
    atexit(fastc_log_exit);
}

static inline __attribute__((unused)) bool fastc_log_enabled(int level, const char *module) {
    if (!fastc_log.ready) fastc_log_setup();
    int floor = fastc_log.level;
    for (int i = 0; i < fastc_log.count; i++) {
        if (strcmp(fastc_log.modules[i], module) == 0) floor = fastc_log.levels[i];
    }
    return level >= floor;
}

/* The buffer the compiler formats the next message or field into. */
static inline __attribute__((unused)) FcBuf *fastc_log_text(void) {
    if (!fastc_log.queue) fastc_log_buffers();
    fastc_log.scratch.len = 0;
    fastc_log.scratch.cut = false;
    return &fastc_log.scratch;
}

/* Inlined, so bytes whose number is known when compiled, a literal's or
 * an ID's, are stored without a call to memcpy. */
static inline __attribute__((always_inline)) void fastc_log_add_literal(const char *s, size_t n) {
    if (fastc_log.used + n > FASTC_LOG_LINE - FASTC_LOG_CLOSING) {
        fastc_log.over = true;
        return;
    }
    memcpy(fastc_log.line + fastc_log.used, s, n);
    fastc_log.used += n;
}

/* Up to 16 bytes, the keys and numbers most calls add, go as two words
 * that may overlap, without a call to memcpy. */
static void fastc_log_add(const char *s, size_t n) {
    if (fastc_log.used + n > FASTC_LOG_LINE - FASTC_LOG_CLOSING) {
        fastc_log.over = true;
        return;
    }
    char *to = fastc_log.line + fastc_log.used;
    fastc_log.used += n;
    if (n > 16) {
        memcpy(to, s, n);
    } else if (n >= 8) {
        uint64_t head, tail;
        memcpy(&head, s, 8);
        memcpy(&tail, s + n - 8, 8);
        memcpy(to, &head, 8);
        memcpy(to + n - 8, &tail, 8);
    } else if (n >= 4) {
        uint32_t head, tail;
        memcpy(&head, s, 4);
        memcpy(&tail, s + n - 4, 4);
        memcpy(to, &head, 4);
        memcpy(to + n - 4, &tail, 4);
    } else if (n) {
        to[0] = s[0];
        to[n / 2] = s[n / 2];
        to[n - 1] = s[n - 1];
    }
}

static void fastc_log_put(const char *s) { fastc_log_add(s, strlen(s)); }

/* A string literal, its length known when compiled. */
#define FASTC_LOG_LIT(s) fastc_log_add_literal(s, sizeof(s) - 1)

/* `v` in `width` digits, zero-padded. Inlined, for a width known when
 * compiled. */
static inline __attribute__((always_inline)) void fastc_log_digits(unsigned v, int width) {
    char d[24];
    for (int i = width - 1; i >= 0; i--) {
        d[i] = (char)('0' + v % 10);
        v /= 10;
    }
    fastc_log_add_literal(d, (size_t)width);
}

/* Whether no byte of `w` is a control character, DEL, `"` or `\`, or
 * the lead byte 0xc2, 0xd8 or 0xe2 of a character that may need escaping
 * (see fastc_log_unicode_control): most text is checked eight bytes at a
 * time. A word it flags is checked byte by byte. */
static inline bool fastc_log_plain8(uint64_t w) {
    const uint64_t ones = 0x0101010101010101ULL, highs = 0x8080808080808080ULL;
    uint64_t quote = (w ^ 0x22 * ones), slash = (w ^ 0x5c * ones), del = (w ^ 0x7f * ones);
    if (!(w & highs)) {
        /* ASCII, the usual text: with its high bit set, a byte keeps it
         * after a subtraction unless it was smaller. */
        return (((w | highs) - 0x20 * ones) & ((quote | highs) - ones) & ((slash | highs) - ones) & ((del | highs) - ones) & highs) == highs;
    }
    uint64_t control = (w - 0x20 * ones) & ~w & highs;
    uint64_t c2 = (w ^ 0xc2 * ones), d8 = (w ^ 0xd8 * ones), e2 = (w ^ 0xe2 * ones);
    quote = (quote - ones) & ~quote & highs;
    slash = (slash - ones) & ~slash & highs;
    del = (del - ones) & ~del & highs;
    c2 = (c2 - ones) & ~c2 & highs;
    d8 = (d8 - ones) & ~d8 & highs;
    e2 = (e2 - ones) & ~e2 & highs;
    return !(control | quote | slash | del | c2 | d8 | e2);
}

/* The last `n` bytes of a text, fewer than eight, as a word filled up with
 * spaces, which need no escaping: names of modules, routes and fields are
 * mostly this short. */
static inline uint64_t fastc_log_tail(const char *s, size_t n) {
    uint64_t w = 0x2020202020202020ULL;
    char *at = (char *)&w;
    if (n & 4) { memcpy(at, s, 4); at += 4; s += 4; }
    if (n & 2) { memcpy(at, s, 2); at += 2; s += 2; }
    if (n & 1) *at = *s;
    return w;
}

/* The length of the UTF-8 sequence at `s` (`n` bytes left) when it is a
 * character that can start a line or reorder text where the log is read,
 * with the character in `*cp`; 0 otherwise. These are the C1 controls
 * (U+0080 to U+009F, NEL among them), the line and paragraph separators
 * U+2028 and U+2029, and the bidirectional marks, embeddings, overrides
 * and isolates (U+061C, U+200E, U+200F, U+202A to U+202E, U+2066 to
 * U+2069). */
static size_t fastc_log_unicode_control(const unsigned char *s, size_t n, unsigned *cp) {
    if (n >= 2 && s[0] == 0xc2 && s[1] >= 0x80 && s[1] <= 0x9f) {
        *cp = s[1];
        return 2;
    }
    if (n >= 2 && s[0] == 0xd8 && s[1] == 0x9c) {
        *cp = 0x061c;
        return 2;
    }
    if (n >= 3 && s[0] == 0xe2 && (s[1] == 0x80 || s[1] == 0x81) && s[2] >= 0x80 && s[2] <= 0xbf) {
        unsigned c = 0x2000 | (unsigned)(s[1] & 0x3f) << 6 | (unsigned)(s[2] & 0x3f);
        if (c == 0x200e || c == 0x200f || (c >= 0x2028 && c <= 0x202e) || (c >= 0x2066 && c <= 0x2069)) {
            *cp = c;
            return 3;
        }
    }
    return 0;
}

/* `n` bytes of `s` with control characters escaped, so no value can
 * start a new line or reorder the text around it; quoted when `quoted`,
 * with quotes and backslashes escaped as JSON's, so none can end the
 * string. Text over the field
 * limit, or cut by the formatter's buffer, is cut at a UTF-8 boundary
 * and the event marked. */
static void fastc_log_escaped_n(const char *s, size_t n, bool quoted) {
    if (n > fastc_log.max_field) {
        n = fastc_log.max_field;
        while (n > 0 && ((unsigned char)s[n] & 0xc0) == 0x80) n--;
        fastc_log.truncated = true;
    }
    if (quoted) FASTC_LOG_LIT("\"");
    size_t plain = 0;
    for (size_t i = 0; i < n; i++) {
        uint64_t w;
        while (i + 8 <= n && (memcpy(&w, s + i, 8), fastc_log_plain8(w))) i += 8;
        if (i >= n || (n - i < 8 && fastc_log_plain8(fastc_log_tail(s + i, n - i)))) break;
        unsigned char c = (unsigned char)s[i];
        bool quote = quoted && (c == '"' || c == '\\');
        unsigned cp = c;
        size_t len = c >= 0x80 ? fastc_log_unicode_control((const unsigned char *)s + i, n - i, &cp) : 1;
        if (len > 1) {
            char buf[8];
            fastc_log_add(s + plain, i - plain);
            snprintf(buf, sizeof buf, "\\u%04x", cp);
            fastc_log_add(buf, 6);
            plain = i + len;
            i += len - 1;
            continue;
        }
        if (!quote && c >= 0x20 && c != 0x7f) continue;
        fastc_log_add(s + plain, i - plain);
        char buf[8];
        if (quote) {
            buf[0] = '\\';
            buf[1] = (char)c;
            fastc_log_add(buf, 2);
        } else {
            snprintf(buf, sizeof buf, "\\u%04x", c);
            fastc_log_add(buf, 6);
        }
        plain = i + 1;
    }
    fastc_log_add(s + plain, n - plain);
    if (quoted) FASTC_LOG_LIT("\"");
}

static void fastc_log_escaped(const char *s, bool quoted) { fastc_log_escaped_n(s, strlen(s), quoted); }

/* What the formatter wrote, escaped; marked when its buffer cut it. */
static void fastc_log_formatted(const FcBuf *b, bool quoted) {
    if (b->cut) fastc_log.truncated = true;
    fastc_log_escaped_n(b->ptr, b->len, quoted);
}

/* How much of the `n` queued bytes at `q` to write at once to a pipe or
 * socket: whole lines, at most PIPE_BUF bytes, which a pipe writes
 * without interleaving another worker's. A line longer than that goes
 * alone, and only it can be interleaved. */
static size_t fastc_log_whole_lines(const char *q, size_t n) {
    if (n <= PIPE_BUF) return n;
    for (size_t i = PIPE_BUF; i > 0; i--) {
        if (q[i - 1] == '\n') return i;
    }
    const char *end = memchr(q, '\n', n);
    return end ? (size_t)(end - q) + 1 : n;
}

/* Writes what the queue holds that the sink takes within `wait_ms`: 0
 * while the program runs, so it never waits for a reader, and a bounded
 * wait at exit and at a panic, the last chance to write. A pipe, socket
 * or terminal that can't take more keeps the rest for the next write; a
 * file or /dev/null is written until done. A partial write keeps the
 * rest, so lines are never cut. */
static void fastc_log_flush_within(int wait_ms) {
    fastc_log_written = 0;
    fastc_log_flushing = 1;
    __atomic_signal_fence(__ATOMIC_SEQ_CST);
    size_t done = 0;
    while (done < fastc_log.queued) {
        size_t chunk = fastc_log.queued - done;
        if (fastc_log.polled) {
            struct pollfd p = { .fd = 2, .events = POLLOUT };
            if (poll(&p, 1, wait_ms) != 1 || !(p.revents & POLLOUT)) break;
            chunk = fastc_log_whole_lines(fastc_log.queue + done, chunk);
        }
        ssize_t n = write(2, fastc_log.queue + done, chunk);
        if (n < 0 && errno == EINTR) continue;
        if (n <= 0) break;
        done += (size_t)n;
        fastc_log_written = done;
    }
    fastc_log_flushing = 2;
    __atomic_signal_fence(__ATOMIC_SEQ_CST);
    memmove(fastc_log.queue, fastc_log.queue + done, fastc_log.queued - done);
    fastc_log.queued -= done;
    __atomic_signal_fence(__ATOMIC_SEQ_CST);
    fastc_log_flushing = 0;
}

/* `v` in decimal at `out`, `width` digits at least; returns the end. */
static char *fastc_log_decimal(char *out, unsigned long long v, int width) {
    char d[24];
    int n = 0;
    do d[n++] = (char)('0' + v % 10); while ((v /= 10) || n < width);
    while (n) *out++ = d[--n];
    return out;
}

/* The count of lines dropped since the last one written, as a line of
 * its own, formatted without stdio or the C library's time functions so
 * a signal handler may call it. */
static void fastc_log_write_dropped(void) {
    struct timespec ts;
    clock_gettime(CLOCK_REALTIME, &ts);
    long long days = ts.tv_sec / 86400, secs = ts.tv_sec % 86400;
    /* The civil date of a day count (H. Hinnant's days_from_civil, inverted). */
    long long z = days + 719468, era = z / 146097, doe = z - era * 146097;
    long long yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    long long doy = doe - (365 * yoe + yoe / 4 - yoe / 100), mp = (5 * doy + 2) / 153;
    long long day = doy - (153 * mp + 2) / 5 + 1, month = mp < 10 ? mp + 3 : mp - 9;
    long long year = yoe + era * 400 + (month <= 2);
    char line[200], *at = line;
#define FASTC_LOG_PUT(s) for (const char *c = (s); *c; c++) *at++ = *c
    if (fastc_log.text) {
        at = fastc_log_decimal(at, (unsigned long long)(secs / 3600), 2);
        *at++ = ':';
        at = fastc_log_decimal(at, (unsigned long long)(secs / 60 % 60), 2);
        *at++ = ':';
        at = fastc_log_decimal(at, (unsigned long long)(secs % 60), 2);
        *at++ = '.';
        at = fastc_log_decimal(at, (unsigned long long)(ts.tv_nsec / 1000000), 3);
        FASTC_LOG_PUT(" WARN  std.log  ");
        at = fastc_log_decimal(at, fastc_log.dropped, 1);
        FASTC_LOG_PUT(" line(s) dropped  dropped=");
        at = fastc_log_decimal(at, fastc_log.dropped, 1);
    } else {
        FASTC_LOG_PUT("{\"ts\":\"");
        at = fastc_log_decimal(at, (unsigned long long)year, 4);
        *at++ = '-';
        at = fastc_log_decimal(at, (unsigned long long)month, 2);
        *at++ = '-';
        at = fastc_log_decimal(at, (unsigned long long)day, 2);
        *at++ = 'T';
        at = fastc_log_decimal(at, (unsigned long long)(secs / 3600), 2);
        *at++ = ':';
        at = fastc_log_decimal(at, (unsigned long long)(secs / 60 % 60), 2);
        *at++ = ':';
        at = fastc_log_decimal(at, (unsigned long long)(secs % 60), 2);
        *at++ = '.';
        at = fastc_log_decimal(at, (unsigned long long)(ts.tv_nsec / 1000), 6);
        FASTC_LOG_PUT("Z\",\"level\":\"warn\",\"event\":\"log.dropped\",\"msg\":\"");
        at = fastc_log_decimal(at, fastc_log.dropped, 1);
        FASTC_LOG_PUT(" line(s) dropped\",\"module\":\"std.log\",\"at\":\"<std>/log.c\",\"fields\":{\"dropped\":");
        at = fastc_log_decimal(at, fastc_log.dropped, 1);
        *at++ = '}';
        *at++ = '}';
    }
#undef FASTC_LOG_PUT
    *at++ = '\n';
    size_t n = (size_t)(at - line);
    if (write(2, line, n) == (ssize_t)n) fastc_log.dropped = 0;
}

/* SIGTERM in a worker: what's queued is written, from where a flush it
 * interrupted got to, and the count of lines dropped; then the signal
 * stops the process as it would have. Lines are whole: fastc_log_queue
 * counts a line in `queued` only once it's whole, and they're written
 * as flushes write them, since every worker is stopped at once. A
 * signal during the moment a flush moves the queue loses what's in it. */
static void fastc_log_on_term(int sig) {
    if (fastc_log_flushing != 2 && fastc_log.queue) {
        size_t done = fastc_log_flushing == 1 ? fastc_log_written : 0;
        while (done < fastc_log.queued) {
            size_t chunk = fastc_log_whole_lines(fastc_log.queue + done, fastc_log.queued - done);
            ssize_t n = write(2, fastc_log.queue + done, chunk);
            if (n <= 0) break;
            done += (size_t)n;
        }
    }
    if (fastc_log.dropped) fastc_log_write_dropped();
    signal(sig, SIG_DFL);
    raise(sig);
}

static void fastc_log_flush(void) { fastc_log_flush_within(0); }

/* How long exit and a panic wait for a reader before giving up. */
#define FASTC_LOG_LAST_WAIT_MS 1000

/* Queues the finished line, writing first if it doesn't fit; one that
 * still doesn't fit is dropped whole and counted. */
static bool fastc_log_queue(void) {
    if (fastc_log.queued + fastc_log.used > fastc_log.buffer) fastc_log_flush();
    if (fastc_log.queued + fastc_log.used > fastc_log.buffer) {
        fastc_log.dropped++;
        return false;
    }
    /* It is there already, unless a flush moved the queue or a fork
     * emptied it since the line was begun. */
    char *end = fastc_log.queue + fastc_log.queued;
    if (fastc_log.line != end) memmove(end, fastc_log.line, fastc_log.used);
    /* The line is counted only once it's whole, for fastc_log_on_term. */
    __atomic_signal_fence(__ATOMIC_SEQ_CST);
    fastc_log.queued += fastc_log.used;
    return true;
}

/* The request a worker is answering (ADR 0063 section 7): set and
 * cleared only by std.http, and written on every line while it runs. A
 * worker runs one request at a time; when requests run as tasks that
 * suspend (ADR 0107 C2), the task runtime (task.h) keeps each task's
 * copy and swaps it in while the task runs. */
#define FASTC_LOG_CONTEXT 1
/* The longest route label kept, in bytes; a longer one is cut at the
 * last whole UTF-8 character that fits. */
#define FASTC_LOG_ROUTE_MAX 255
static struct {
    bool on;
    char request_id[33];
    char trace_id[33];
    char span_id[17];
    char parent_span_id[17];
    /* A copy: what C is given is lent for the call only (ADR 0042). */
    char route[FASTC_LOG_ROUTE_MAX + 1];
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
    if (!fastc_log.term_handled) {
        /* Once per worker, unless the program handles SIGTERM itself. */
        struct sigaction now;
        if (sigaction(SIGTERM, NULL, &now) == 0 && now.sa_handler == SIG_DFL) signal(SIGTERM, fastc_log_on_term);
        fastc_log.term_handled = true;
    }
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
    memcpy(fastc_ctx.route, "unmatched", sizeof "unmatched");
    fc_panic_hook = fastc_log_panicked;
}

/* The route answering, like `GET /tasks/{id}`: its label, copied. */
static inline __attribute__((unused)) void fastc_log_request_route(const char *route) {
    size_t n = strlen(route);
    if (n > FASTC_LOG_ROUTE_MAX) {
        n = FASTC_LOG_ROUTE_MAX;
        while (n > 0 && ((unsigned char)route[n] & 0xC0) == 0x80) {
            n--;
        }
    }
    memcpy(fastc_ctx.route, route, n);
    fastc_ctx.route[n] = '\0';
}

/* The request ID while a request runs, otherwise "". */
static inline __attribute__((unused)) const char *fastc_log_request_id(void) {
    return fastc_ctx.on ? fastc_ctx.request_id : "";
}

/* Ends a request. Its lines wait in the queue for fastc_log_idle, so a
 * busy worker writes many requests' lines at once. */
static inline __attribute__((unused)) void fastc_log_request_end(void) {
    fastc_ctx.on = false;
    fc_panic_hook = NULL;
}

/* The worker has nothing to do: what's queued is written before it
 * waits for more. */
static inline __attribute__((unused)) void fastc_log_idle(void) {
    if (fastc_log.queued) fastc_log_flush();
}

/* One or two names as fastc_log_escaped writes them, quoted, between the
 * fixed parts around them; `two` and what follows it may be NULL. A
 * program's events, call sites and routes come back line after line, so
 * the last text of each `kind` is kept, and most lines copy it whole. It
 * is found by the names' own text, not where they are: a panic's are made
 * on the stack. Names too long to keep, or cut, are written anew. */
enum { FASTC_LOG_EVENT, FASTC_LOG_SITE, FASTC_LOG_ROUTE, FASTC_LOG_KEPT };
static void fastc_log_names_between(int kind, const char *before, const char *one, const char *between, const char *two, const char *after) {
    static struct { size_t len; char one[64], two[64], text[256]; } kept[FASTC_LOG_KEPT];
    if (kept[kind].len && strcmp(kept[kind].one, one) == 0 && (!two || strcmp(kept[kind].two, two) == 0)) {
        fastc_log_add(kept[kind].text, kept[kind].len);
        return;
    }
    size_t from = fastc_log.used, n = strlen(one), m = two ? strlen(two) : 0;
    fastc_log_put(before);
    fastc_log_escaped_n(one, n, true);
    if (two) {
        fastc_log_put(between);
        fastc_log_escaped_n(two, m, true);
        fastc_log_put(after);
    }
    size_t len = fastc_log.used - from, most = fastc_log.max_field;
    if (n < sizeof kept[kind].one && m < sizeof kept[kind].two && n <= most && m <= most && len <= sizeof kept[kind].text && !fastc_log.over) {
        memcpy(kept[kind].one, one, n + 1);
        if (two) memcpy(kept[kind].two, two, m + 1);
        memcpy(kept[kind].text, fastc_log.line + from, len);
        kept[kind].len = len;
    }
}

/* A field's key: a name or a path of names, which are ASCII letters,
 * digits, `_` and `.`, so nothing in it needs escaping. */
static void fastc_log_key(const char *key) {
    size_t n = strlen(key);
    if (n > fastc_log.max_field) {
        fastc_log_escaped_n(key, n, true);
        return;
    }
    FASTC_LOG_LIT("\"");
    fastc_log_add(key, n);
    FASTC_LOG_LIT("\"");
}

/* The request's keys, after the fixed ones. */
static void fastc_log_context(void) {
    if (!fastc_ctx.on) return;
    FASTC_LOG_LIT(",\"request_id\":\"");
    fastc_log_add_literal(fastc_ctx.request_id, 32);
    FASTC_LOG_LIT("\",\"trace_id\":\"");
    fastc_log_add_literal(fastc_ctx.trace_id, 32);
    FASTC_LOG_LIT("\",\"span_id\":\"");
    fastc_log_add_literal(fastc_ctx.span_id, 16);
    if (fastc_ctx.parent_span_id[0]) {
        FASTC_LOG_LIT("\",\"parent_span_id\":\"");
        fastc_log_add_literal(fastc_ctx.parent_span_id, 16);
    }
    fastc_log_names_between(FASTC_LOG_ROUTE, "\",\"route\":", fastc_ctx.route, NULL, NULL, NULL);
}

/* Starts an event's line: the time, level, event, the message the
 * compiler formatted into `message`, module, call site and the request's
 * context. Fields follow, then fastc_log_end queues it. */
static inline __attribute__((unused)) void fastc_log_begin(int level, const char *event, const char *module, const char *at, const FcBuf *message) {
    struct timespec ts;
    clock_gettime(CLOCK_REALTIME, &ts);
    /* The date and time to the second, formatted once a second. */
    static time_t second = -1;
    static char date[64], clock[16];
    static size_t dated;
    if (ts.tv_sec != second) {
        struct tm tm;
        gmtime_r(&ts.tv_sec, &tm);
        snprintf(date, sizeof date, "%04d-%02d-%02dT%02d:%02d:%02d", tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday, tm.tm_hour, tm.tm_min, tm.tm_sec);
        snprintf(clock, sizeof clock, "%02d:%02d:%02d", tm.tm_hour, tm.tm_min, tm.tm_sec);
        dated = strlen(date);
        second = ts.tv_sec;
    }
    char when[96];
    if (!fastc_log.queue) fastc_log_buffers();
    fastc_log.line = fastc_log.queue + fastc_log.queued;
    fastc_log.used = 0;
    fastc_log.truncated = false;
    fastc_log.over = false;
    if (fastc_log.text) {
        snprintf(when, sizeof when, "%s.%03ld ", clock, ts.tv_nsec / 1000000);
        static const char *const shown[] = { "DEBUG ", "INFO  ", "WARN  ", "ERROR " };
        fastc_log_put(when);
        fastc_log_put(shown[level]);
        fastc_log_escaped(module, false);
        fastc_log_put("  ");
        fastc_log_formatted(message, false);
    } else {
        FASTC_LOG_LIT("{\"ts\":\"");
        /* A year of four digits, as all but a broken clock's have. */
        if (dated == 19) fastc_log_add_literal(date, 19); else fastc_log_add(date, dated);
        FASTC_LOG_LIT(".");
        fastc_log_digits((unsigned)(ts.tv_nsec / 1000), 6);
        fastc_log_names_between(FASTC_LOG_EVENT, "Z\",\"level\":", fastc_log_names[level], ",\"event\":", event, ",\"msg\":");
        fastc_log_formatted(message, true);
        fastc_log_names_between(FASTC_LOG_SITE, ",\"module\":", module, ",\"at\":", at, "");
        fastc_log_context();
        FASTC_LOG_LIT(",\"fields\":{");
    }
    fastc_log.fields = fastc_log.used;
    fastc_log.level_now = level;
}

/* A field of type `t`, formatted into `text`: a number or boolean is
 * written as it is, a float that isn't finite and anything else as a
 * string. */
static inline __attribute__((unused)) void fastc_log_field(int first, const char *key, const FcType *t, const FcBuf *text) {
    bool raw = t->kind == FC_T_INT || t->kind == FC_T_FIXED || t->kind == FC_T_BOOL
        || (t->kind == FC_T_FLOAT && !memchr(text->ptr, 'n', text->len));
    if (fastc_log.text) {
        fastc_log_put(first ? "  " : " ");
        fastc_log_escaped(key, false);
        fastc_log_put("=");
        fastc_log_formatted(text, !raw);
        return;
    }
    if (!first) FASTC_LOG_LIT(",");
    fastc_log_key(key);
    FASTC_LOG_LIT(":");
    if (raw) fastc_log_add(text->ptr, text->len); else fastc_log_formatted(text, true);
}

/* Closes the line and queues it. An event over its limit keeps its fixed
 * keys and drops its fields. Lines dropped before it are counted on it. */
static inline __attribute__((unused)) void fastc_log_end(void) {
    if (fastc_log.over || fastc_log.used > fastc_log.max_event) {
        fastc_log.used = fastc_log.fields;
        fastc_log.truncated = true;
        fastc_log.over = false;
    }
    if (fastc_log.text && fastc_ctx.on) {
        FASTC_LOG_LIT("  request_id=");
        fastc_log_add(fastc_ctx.request_id, 32);
        FASTC_LOG_LIT(" route=");
        fastc_log_escaped(fastc_ctx.route, true);
    }
    /* The closing goes in the room kept for it, past where a value can
     * reach. */
    size_t room = FASTC_LOG_LINE - fastc_log.used;
    char *at = fastc_log.line + fastc_log.used;
    const char *cut = fastc_log.truncated ? (fastc_log.text ? "  truncated=true" : ",\"truncated\":true") : "";
    int n;
    if (fastc_log.dropped) {
        n = snprintf(at, room, fastc_log.text ? "%s  dropped=%llu\n" : "}%s,\"dropped\":%llu}\n", cut, fastc_log.dropped);
    } else if (fastc_log.truncated) {
        n = snprintf(at, room, fastc_log.text ? "%s\n" : "}%s}\n", cut);
    } else if (fastc_log.text) {
        at[0] = '\n';
        n = 1;
    } else {
        memcpy(at, "}}\n", 3);
        n = 3;
    }
    fastc_log.used += (size_t)n;
    /* The count the line carries leaves `dropped` once the line is
     * queued, so a SIGTERM in between counts it twice, never not at all. */
    unsigned long long carried = fastc_log.dropped;
    if (fastc_log_queue()) fastc_log.dropped -= carried;
    if (!fastc_ctx.on || fastc_log.level_now == 3) fastc_log_flush();
}

/* At exit: what's queued is written, and the count of lines dropped since
 * the last one. */
static void fastc_log_exit(void) {
    fastc_log_flush_within(FASTC_LOG_LAST_WAIT_MS);
    struct pollfd p = { .fd = 2, .events = POLLOUT };
    bool takes = !fastc_log.polled || (poll(&p, 1, FASTC_LOG_LAST_WAIT_MS) == 1 && (p.revents & POLLOUT));
    if (fastc_log.dropped && fastc_log.queued == 0 && takes) fastc_log_write_dropped();
}

/* A panic while a request runs: an `error` event, `panic`, with the
 * request's context, the call site and the message (section 9), written
 * with whatever was queued before it. */
static void fastc_log_panicked(const char *file, int line, const char *message) {
    if (!fastc_log.ready) fastc_log_setup();
    const char *slash = strrchr(file, '/');
    const char *base = slash ? slash + 1 : file;
    char at[300], module[64];
    snprintf(at, sizeof at, "%s:%d", base, line);
    snprintf(module, sizeof module, "%.*s", (int)strcspn(base, "."), base);
    FcBuf *text = fastc_log_text();
    fc_buf_add(text, message, strlen(message));
    fastc_log_begin(3, "panic", module, at, text);
    fastc_log_end();
    fastc_log_flush_within(FASTC_LOG_LAST_WAIT_MS);
}
