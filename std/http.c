/* The std.http shim (ADR 0046; ADR 0042, section 8): the C library's
 * clock, for timeouts and the Date header, and the worker processes of
 * serve_workers (ADR 0048). */
#include <ctype.h>
#include <errno.h>
#include <fcntl.h>
#include <sched.h>
#include <signal.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <strings.h>
#include <sys/mman.h>
#include <sys/stat.h>
#include <sys/types.h>
#include <sys/wait.h>
#include <time.h>
#include <sys/resource.h>
#include <sys/socket.h>
#include <sys/uio.h>
#include <unistd.h>
#ifdef __linux__
#include <sys/prctl.h>
#include <sys/syscall.h>
#endif
/* The runtime, for its UTF-8 check (the one `to_str` uses) and panics.
 * Shims come before it in the generated C; it is guarded. */
#include "fastc/rt.h"

/* Milliseconds from a monotonic clock, for measuring timeouts. */
static inline __attribute__((unused)) int64_t fastc_http_now_ms(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (int64_t)ts.tv_sec * 1000 + ts.tv_nsec / 1000000;
}

/* Microseconds from the same clock, for the poll spin. */
static inline __attribute__((unused)) int64_t fastc_http_now_us(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (int64_t)ts.tv_sec * 1000000 + ts.tv_nsec / 1000;
}

/* Lets another process waiting for this core run, between the polls of
 * a worker's spin. */
static inline __attribute__((unused)) void fastc_http_yield(void) {
    sched_yield();
}

/* A time in seconds since 1970 as an IMF-fixdate, "Sun, 06 Nov 1994
 * 08:49:37 GMT": always 29 bytes, written into a buffer at least that long. */
static inline __attribute__((unused)) void fastc_http_date_of(int64_t when, void *buf, size_t n) {
    static const char days[7][4] = { "Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat" };
    static const char months[12][4] = { "Jan", "Feb", "Mar", "Apr", "May", "Jun",
                                        "Jul", "Aug", "Sep", "Oct", "Nov", "Dec" };
    time_t at = (time_t)when;
    struct tm t;
    char text[80]; /* room for any int fields; a real date is 29 bytes */
    if (n < 29 || !gmtime_r(&at, &t)) return;
    snprintf(text, sizeof text, "%s, %02d %s %04d %02d:%02d:%02d GMT", days[t.tm_wday], t.tm_mday,
             months[t.tm_mon], t.tm_year + 1900, t.tm_hour, t.tm_min, t.tm_sec);
    memcpy(buf, text, 29);
}

/* The current time as an IMF-fixdate. */
static inline __attribute__((unused)) void fastc_http_date(void *buf, size_t n) {
    fastc_http_date_of((int64_t)time(NULL), buf, n);
}

/* Limits on a request, read by std/http.fc as constants. */
#define FASTC_HTTP_HEAD_LIMIT 16384
#define FASTC_HTTP_HEADER_LIMIT 100
#define FASTC_HTTP_BODY_LIMIT 1048576
/* Empty lines skipped before a request line. */
#define FASTC_HTTP_BLANK_LIMIT 4
/* Bytes of requests read but not yet answered, and of answers not yet
 * sent, that one worker holds for all its connections together. A
 * connection with more to read once they are reached is answered 503
 * and closed; each connection alone stays under the limits above. */
#define FASTC_HTTP_BUFFER_BUDGET 67108864
/* Connections one worker serves at most, whatever its descriptor limit. */
#define FASTC_HTTP_CONNECTION_CEILING 65536

/* The request `fastc_http_scan` last read, as byte ranges of its input:
 * pieces 0 to 2 are the method, path and query, then a name and a value
 * for each header. One process runs one thread, so this is global, as
 * std.net's events are. */
typedef struct { size_t start, end; } FastcHttpSpan;
static struct {
    FastcHttpSpan piece[3 + 2 * FASTC_HTTP_HEADER_LIMIT];
    int headers;
    size_t head_end, body_start, body_end;
    bool close;
    bool http10; /* an HTTP/1.0 request, which must be told it may keep the connection */
    bool expects; /* an HTTP/1.1 request with Expect: 100-continue */
    bool awaits; /* such a request whose head is read, and none of its body */
} fastc_http_req __attribute__((unused));

/* The head copied out with a NUL after it, for fastc to read as a cstr. */
static char fastc_http_piece_buf[FASTC_HTTP_HEAD_LIMIT + 4] __attribute__((unused));

/* Byte classes, one table lookup each: a method or header name byte
 * (RFC 9110 `tchar`), and a byte refused in a header value (controls
 * other than tab, and DEL). */
enum { FASTC_HTTP_TCHAR = 1, FASTC_HTTP_BAD_VALUE = 2 };
#define FASTC_HTTP_T(c) [c] = FASTC_HTTP_TCHAR
static const unsigned char fastc_http_class[256] __attribute__((unused)) = {
    [0 ... 8] = FASTC_HTTP_BAD_VALUE, [10 ... 31] = FASTC_HTTP_BAD_VALUE, [127] = FASTC_HTTP_BAD_VALUE,
    ['0' ... '9'] = FASTC_HTTP_TCHAR, ['A' ... 'Z'] = FASTC_HTTP_TCHAR, ['a' ... 'z'] = FASTC_HTTP_TCHAR,
    FASTC_HTTP_T('!'), FASTC_HTTP_T('#'), FASTC_HTTP_T('$'), FASTC_HTTP_T('%'), FASTC_HTTP_T('&'),
    FASTC_HTTP_T('\''), FASTC_HTTP_T('*'), FASTC_HTTP_T('+'), FASTC_HTTP_T('-'), FASTC_HTTP_T('.'),
    FASTC_HTTP_T('^'), FASTC_HTTP_T('_'), FASTC_HTTP_T('`'), FASTC_HTTP_T('|'), FASTC_HTTP_T('~'),
};
#undef FASTC_HTTP_T

static inline __attribute__((unused)) bool fastc_http_token(const unsigned char *p, size_t n) {
    if (n == 0) return false;
    for (size_t i = 0; i < n; i++)
        if (!(fastc_http_class[p[i]] & FASTC_HTTP_TCHAR)) return false;
    return true;
}

/* Whether `p[0..n)` is the lowercase literal `word`, ignoring ASCII case. */
#define fastc_http_is(p, n, word) fastc_http_is_n(p, n, word, sizeof(word) - 1)
static inline __attribute__((unused)) bool fastc_http_is_n(const unsigned char *p, size_t n, const char *word, size_t w) {
    if (n != w) return false;
    for (size_t i = 0; i < n; i++) {
        unsigned char c = p[i];
        if (c >= 'A' && c <= 'Z') c += 32;
        if (c != (unsigned char)word[i]) return false;
    }
    return true;
}

static inline __attribute__((unused)) bool fastc_http_ows(unsigned char b) {
    return b == ' ' || b == '\t';
}

/* Whether `p[0..n)` can be a Host (RFC 9110 section 7.2): a name or an
 * address, an IPv6 one in brackets, then `:` and a port perhaps. Empty
 * is allowed, for a target without a host. */
static inline __attribute__((unused)) bool fastc_http_host(const unsigned char *p, size_t n) {
    size_t i = 0;
    if (n > 0 && p[0] == '[') {
        for (i = 1; i < n && p[i] != ']'; i++)
            if (!isxdigit(p[i]) && p[i] != ':' && p[i] != '.') return false;
        if (i >= n || i == 1) return false;
        i++;
    } else {
        for (; i < n && p[i] != ':'; i++) {
            if (p[i] == '%') {
                if (n - i < 3 || !isxdigit(p[i + 1]) || !isxdigit(p[i + 2])) return false;
                i += 2;
            } else if (p[i] >= 128 || !(isalnum(p[i]) || strchr("-._~!$&'()*+,;=", p[i]))) {
                return false;
            }
        }
    }
    if (i < n && p[i++] != ':') return false;
    for (; i < n; i++)
        if (p[i] < '0' || p[i] > '9') return false;
    return true;
}

/* Whether the connection closes after this request (RFC 9112 section
 * 9.3): the Connection headers are one list, however many there are, and
 * `close` in it closes; without it HTTP/1.1 stays open and HTTP/1.0
 * only when it lists keep-alive. */
static inline __attribute__((unused)) bool fastc_http_closes(const unsigned char *d, bool http10) {
    bool keep = false;
    for (int k = 0; k < fastc_http_req.headers; k++) {
        FastcHttpSpan name = fastc_http_req.piece[3 + 2 * k], value = fastc_http_req.piece[4 + 2 * k];
        if (!fastc_http_is(d + name.start, name.end - name.start, "connection")) continue;
        size_t at = value.start;
        while (at <= value.end) {
            size_t stop = at;
            while (stop < value.end && d[stop] != ',') stop++;
            size_t a = at, b = stop;
            while (a < b && fastc_http_ows(d[a])) a++;
            while (b > a && fastc_http_ows(d[b - 1])) b--;
            if (fastc_http_is(d + a, b - a, "close")) return true;
            if (fastc_http_is(d + a, b - a, "keep-alive")) keep = true;
            at = stop + 1;
        }
    }
    return http10 && !keep;
}

/* Whether each worker has started reading requests, in memory the
 * supervisor shares, and this worker's place in it (-1 outside one). A
 * worker that dies before that is broken at startup; one that dies after
 * was ended by a request, and is always started again. */
static volatile int *fastc_http_ready __attribute__((unused));
static int fastc_http_slot __attribute__((unused)) = -1;
/* This process's place among the workers, -1 in the parent. */
static int fastc_http_worker __attribute__((unused)) = -1;

static inline __attribute__((unused)) int fastc_http_worker_slot(void) {
    return fastc_http_worker;
}

/* Reads one request from the front of `data` (RFC 9112): the bytes it
 * used, 0 if more input is needed, or minus the status to refuse it with.
 * The checks and their order are std/http.fc's `parse` contract. */
static inline __attribute__((unused)) int64_t fastc_http_scan(const void *data, size_t n) {
    const unsigned char *d = data;
    if (fastc_http_slot >= 0) fastc_http_ready[fastc_http_slot] = 1;
    fastc_http_req.headers = 0;
    fastc_http_req.http10 = false;
    fastc_http_req.expects = false;
    fastc_http_req.awaits = false;
    /* A few blank lines before a request are skipped (section 2.2);
     * more are refused. */
    size_t start = 0;
    while (start + 1 < n && d[start] == '\r' && d[start + 1] == '\n') {
        if (start == 2 * FASTC_HTTP_BLANK_LIMIT) return -400;
        start += 2;
    }
    /* The head ends at the first empty line; a bare LF is refused, so
     * every line below ends in CRLF. */
    size_t limit = start + FASTC_HTTP_HEAD_LIMIT, end = 0, i = start;
    bool found = false;
    while (i < n) {
        const unsigned char *lf = memchr(d + i, '\n', n - i);
        if (!lf) break;
        i = (size_t)(lf - d);
        if (i > limit) return -431;
        if (i == start || d[i - 1] != '\r') return -400;
        if (i >= start + 3 && d[i - 2] == '\n' && d[i - 3] == '\r') {
            end = i - 3;
            found = true;
            break;
        }
        if (i == limit) return -431;
        i++;
    }
    if (!found) return n > limit ? -431 : 0;
    if (fc_utf8_invalid_at(d + start, end - start) >= 0) return -400;
    /* The request line: exactly three parts split by single spaces. */
    const unsigned char *eol = memchr(d + start, '\r', end - start);
    size_t line_end = eol ? (size_t)(eol - d) : end;
    while (line_end < end && d[line_end + 1] != '\n') {
        eol = memchr(d + line_end + 1, '\r', end - line_end - 1);
        line_end = eol ? (size_t)(eol - d) : end;
    }
    size_t sp1 = start;
    while (sp1 < line_end && d[sp1] != ' ') sp1++;
    size_t sp2 = sp1 + 1;
    while (sp2 < line_end && d[sp2] != ' ') sp2++;
    if (sp1 >= line_end || sp2 >= line_end || memchr(d + sp2 + 1, ' ', line_end - sp2 - 1)) return -400;
    if (!fastc_http_token(d + start, sp1 - start)) return -400;
    size_t target = sp1 + 1;
    if (sp2 == target || d[target] != '/') return -400;
    for (size_t k = target; k < sp2; k++)
        if (d[k] <= 32 || d[k] == 127) return -400;
    size_t vlen = line_end - sp2 - 1;
    bool http10 = vlen == 8 && memcmp(d + sp2 + 1, "HTTP/1.0", 8) == 0;
    fastc_http_req.http10 = http10;
    if (!http10 && !(vlen == 8 && memcmp(d + sp2 + 1, "HTTP/1.1", 8) == 0)) return -400;
    const unsigned char *q = memchr(d + target, '?', sp2 - target);
    size_t qat = q ? (size_t)(q - d) : sp2;
    fastc_http_req.piece[0] = (FastcHttpSpan){ start, sp1 };
    fastc_http_req.piece[1] = (FastcHttpSpan){ target, qat };
    fastc_http_req.piece[2] = (FastcHttpSpan){ q ? qat + 1 : sp2, sp2 };
    /* Header lines: each ends where a CRLF starts. */
    int lines = 0;
    for (size_t k = line_end; k < end; k++) {
        const unsigned char *cr = memchr(d + k, '\r', end - k);
        if (!cr) break;
        k = (size_t)(cr - d);
        if (d[k + 1] == '\n') lines++;
    }
    if (lines > FASTC_HTTP_HEADER_LIMIT) return -431;
    size_t at = line_end + 2;
    while (lines-- > 0) {
        size_t stop = at;
        for (;;) {
            const unsigned char *cr = memchr(d + stop, '\r', end - stop);
            stop = cr ? (size_t)(cr - d) : end;
            if (stop >= end || d[stop + 1] == '\n') break;
            stop++;
        }
        if (fastc_http_ows(d[at])) return -400;
        const unsigned char *colon = memchr(d + at, ':', stop - at);
        if (!colon) return -400;
        size_t c = (size_t)(colon - d), a = c + 1, b = stop;
        while (a < b && fastc_http_ows(d[a])) a++;
        while (b > a && fastc_http_ows(d[b - 1])) b--;
        if (!fastc_http_token(d + at, c - at)) return -400;
        for (size_t k = a; k < b; k++)
            if (fastc_http_class[d[k]] & FASTC_HTTP_BAD_VALUE) return -400;
        int h = fastc_http_req.headers++;
        fastc_http_req.piece[3 + 2 * h] = (FastcHttpSpan){ at, c };
        fastc_http_req.piece[4 + 2 * h] = (FastcHttpSpan){ a, b };
        at = stop + 2;
    }
    /* The body's length from Content-Length; Transfer-Encoding isn't
     * supported, and with a Content-Length too it is refused outright. */
    int64_t length = -1;
    int hosts = 0;
    for (int k = 0; k < fastc_http_req.headers; k++) {
        FastcHttpSpan name = fastc_http_req.piece[3 + 2 * k], value = fastc_http_req.piece[4 + 2 * k];
        const unsigned char *nm = d + name.start;
        size_t nl = name.end - name.start, vl = value.end - value.start;
        if (fastc_http_is(nm, nl, "transfer-encoding")) {
            for (int j = 0; j < fastc_http_req.headers; j++) {
                FastcHttpSpan other = fastc_http_req.piece[3 + 2 * j];
                if (fastc_http_is(d + other.start, other.end - other.start, "content-length")) return -400;
            }
            return -501;
        }
        /* One Host, in HTTP/1.1 always (RFC 9112 section 3.2): with two,
         * a proxy and this server may each believe another one. */
        if (fastc_http_is(nm, nl, "host") && (++hosts > 1 || !fastc_http_host(d + value.start, vl))) return -400;
        if (fastc_http_is(nm, nl, "content-length")) {
            if (vl == 0 || vl > 18) return -400;
            int64_t v = 0;
            for (size_t k2 = value.start; k2 < value.end; k2++) {
                if (d[k2] < '0' || d[k2] > '9') return -400;
                v = v * 10 + (d[k2] - '0');
            }
            if (length >= 0 && v != length) return -400;
            length = v;
        }
    }
    if (length > FASTC_HTTP_BODY_LIMIT) return -413;
    /* No expectation but 100-continue, which HTTP/1.0 ignores (RFC 9110,
     * section 10.1.1). */
    for (int k = 0; k < fastc_http_req.headers; k++) {
        FastcHttpSpan name = fastc_http_req.piece[3 + 2 * k], value = fastc_http_req.piece[4 + 2 * k];
        if (!http10 && fastc_http_is(d + name.start, name.end - name.start, "expect")) {
            if (!fastc_http_is(d + value.start, value.end - value.start, "100-continue") || fastc_http_req.expects)
                return -417;
            fastc_http_req.expects = true;
        }
    }
    if (hosts == 0 && !http10) return -400;
    size_t framed = length < 0 ? 0 : (size_t)length, body = end + 4;
    if (n - body < framed) {
        fastc_http_req.awaits = fastc_http_req.expects && n == body;
        return 0;
    }
    fastc_http_req.head_end = end;
    fastc_http_req.body_start = body;
    fastc_http_req.body_end = body + framed;
    fastc_http_req.close = fastc_http_closes(d, http10);
    return (int64_t)(body + framed);
}

static inline __attribute__((unused)) int fastc_http_headers(void) {
    return fastc_http_req.headers;
}

/* The head of the last scan of `data`, from the request line to the last
 * header, with header names in lowercase: fastc makes it one string and
 * slices the pieces from it. */
static inline __attribute__((unused)) const char *fastc_http_head_text(const void *data, size_t n) {
    size_t start = fastc_http_req.piece[0].start, end = fastc_http_req.head_end;
    if (end > n || end - start > FASTC_HTTP_HEAD_LIMIT) return "";
    char *out = fastc_http_piece_buf;
    if (end > start) memcpy(out, (const char *)data + start, end - start);
    out[end - start] = '\0';
    for (int k = 0; k < fastc_http_req.headers; k++) {
        FastcHttpSpan name = fastc_http_req.piece[3 + 2 * k];
        for (size_t b = name.start; b < name.end; b++)
            if (out[b - start] >= 'A' && out[b - start] <= 'Z') out[b - start] += 32;
    }
    return out;
}

/* Where piece `i` starts and ends in that head text. */
static inline __attribute__((unused)) int64_t fastc_http_piece_start(int i) {
    if (i < 0 || i >= 3 + 2 * fastc_http_req.headers) return 0;
    return (int64_t)(fastc_http_req.piece[i].start - fastc_http_req.piece[0].start);
}

static inline __attribute__((unused)) int64_t fastc_http_piece_end(int i) {
    if (i < 0 || i >= 3 + 2 * fastc_http_req.headers) return 0;
    return (int64_t)(fastc_http_req.piece[i].end - fastc_http_req.piece[0].start);
}

static inline __attribute__((unused)) int64_t fastc_http_body_start(void) {
    return (int64_t)fastc_http_req.body_start;
}

static inline __attribute__((unused)) int64_t fastc_http_body_end(void) {
    return (int64_t)fastc_http_req.body_end;
}

/* Whether the last scan found a whole head expecting 100-continue and
 * none of its body yet: the client waits for 100 Continue to send it. */
static inline __attribute__((unused)) bool fastc_http_awaits(void) {
    return fastc_http_req.awaits;
}

static inline __attribute__((unused)) bool fastc_http_close(void) {
    return fastc_http_req.close;
}

/* The response head being built, kept for the process's life. */
static struct {
    char *p;
    size_t len, cap;
    int64_t body;
    bool close;
} fastc_http_head __attribute__((unused));

static inline __attribute__((unused)) void fastc_http_append(const char *s, size_t n) {
    if (fastc_http_head.cap - fastc_http_head.len < n) {
        size_t cap = fastc_http_head.cap ? fastc_http_head.cap : 256;
        while (cap - fastc_http_head.len < n) cap *= 2;
        char *p = realloc(fastc_http_head.p, cap);
        if (!p) fc_panic(__FILE__, __LINE__, "out of memory building a response head");
        fastc_http_head.p = p;
        fastc_http_head.cap = cap;
    }
    memcpy(fastc_http_head.p + fastc_http_head.len, s, n);
    fastc_http_head.len += n;
}

/* Appends `v`, at least 0, in decimal. */
static inline __attribute__((unused)) void fastc_http_append_int(int64_t v) {
    char digits[20];
    size_t n = 0;
    do {
        digits[sizeof digits - ++n] = (char)('0' + v % 10);
        v /= 10;
    } while (v > 0);
    fastc_http_append(digits + sizeof digits - n, n);
}

/* Starts a head: the status line, with `body` bytes, -1 for an answer
 * that says no length, and `close` saved
 * for the lines `fastc_http_head_end` adds. */
static inline __attribute__((unused)) void fastc_http_begin(int status, const char *reason, int64_t body, bool close) {
    fastc_http_head.len = 0;
    fastc_http_head.body = body;
    fastc_http_head.close = close;
    fastc_http_append("HTTP/1.1 ", 9);
    fastc_http_append_int(status);
    fastc_http_append(" ", 1);
    fastc_http_append(reason, strlen(reason));
    fastc_http_append("\r\n", 2);
}

/* Connections one worker serves at once: its file descriptor limit, less
 * a margin for the listener, the poller, logs, files and databases, and
 * at most FASTC_HTTP_CONNECTION_CEILING. */
static inline __attribute__((unused)) int64_t fastc_http_max_connections(void) {
    struct rlimit rl;
    if (getrlimit(RLIMIT_NOFILE, &rl) != 0 || rl.rlim_cur == RLIM_INFINITY || rl.rlim_cur > FASTC_HTTP_CONNECTION_CEILING + 64)
        return FASTC_HTTP_CONNECTION_CEILING;
    int64_t n = (int64_t)rl.rlim_cur - 64;
    return n < 16 ? 16 : n;
}

/* Says on stderr that a response was replaced with a 500 because one of
 * its headers can't be sent (a control character, often from the
 * request), or it has both a file and a body. The header's value is not
 * written: it may be the client's. */
static inline __attribute__((unused)) void fastc_http_unsendable(void) {
    static const char line[] = "std.http: a response can't be sent (a control character in a header, a header name the server writes itself such as content-length or connection, a cookie whose name or text a Set-Cookie line can't hold, a status that isn't 200 to 999, or both a file and a body), so the answer is 500\n";
    ssize_t ignored = write(2, line, sizeof line - 1);
    (void)ignored;
}

/* Whether `name` is a header the server writes itself, framing the
 * response and managing the connection (RFC 9112, sections 6 and 9;
 * RFC 9110, section 7.6.1): one a handler adds could contradict it. */
static inline __attribute__((unused)) bool fastc_http_server_owned(const unsigned char *p, size_t n) {
    return fastc_http_is(p, n, "content-length") || fastc_http_is(p, n, "transfer-encoding") ||
           fastc_http_is(p, n, "connection") || fastc_http_is(p, n, "keep-alive") ||
           fastc_http_is(p, n, "upgrade") || fastc_http_is(p, n, "te") || fastc_http_is(p, n, "trailer");
}

/* Adds a header line; false, adding nothing, if it can't be sent: a name
 * that isn't a token or is one the server writes, or a value with a
 * control character. */
static inline __attribute__((unused)) bool fastc_http_header(const char *name, const char *value) {
    size_t nl = strlen(name), vl = strlen(value);
    if (!fastc_http_token((const unsigned char *)name, nl)) return false;
    if (fastc_http_server_owned((const unsigned char *)name, nl)) return false;
    /* A field value holds no control character but HTAB (RFC 9110,
     * section 5.5). */
    for (size_t i = 0; i < vl; i++) {
        unsigned char c = (unsigned char)value[i];
        if ((c < 32 && c != '\t') || c == 127) return false;
    }
    fastc_http_append(name, nl);
    fastc_http_append(": ", 2);
    fastc_http_append(value, vl);
    fastc_http_append("\r\n", 2);
    return true;
}

/* Ends the head with Content-Length, unless it says none, Date and a Connection header when
 * one is needed, and gives its size: `close` when the connection ends,
 * and `keep-alive` when an HTTP/1.0 request's connection doesn't, since
 * such a client otherwise waits for the close (RFC 9112, section 9.3). The date is formatted once a second. */
static inline __attribute__((unused)) int64_t fastc_http_head_end(void) {
    static char date[29];
    static time_t date_at = -1;
    time_t now = time(NULL);
    if (now != date_at) {
        fastc_http_date(date, sizeof date);
        date_at = now;
    }
    if (fastc_http_head.body >= 0) {
        fastc_http_append("content-length: ", 16);
        fastc_http_append_int(fastc_http_head.body);
        fastc_http_append("\r\n", 2);
    }
    fastc_http_append("date: ", 6);
    fastc_http_append(date, sizeof date);
    fastc_http_append("\r\n", 2);
    if (fastc_http_head.close) fastc_http_append("connection: close\r\n", 19);
    else if (fastc_http_req.http10) fastc_http_append("connection: keep-alive\r\n", 24);
    fastc_http_append("\r\n", 2);
    return (int64_t)fastc_http_head.len;
}

/* The finished head into the front of `buf`, then as much of `body` as
 * the rest of `buf` holds: all of it, or none for a HEAD response. */
static inline __attribute__((unused)) void fastc_http_take_response(void *buf, size_t n, const void *body, size_t body_n) {
    size_t head = fastc_http_head.len;
    if (n < head) abort();
    if (head) memcpy(buf, fastc_http_head.p, head);
    size_t rest = n - head < body_n ? n - head : body_n;
    if (rest) memcpy((char *)buf + head, body, rest);
}

/* The cores this process may run on: its affinity mask on Linux, so
 * `taskset` is respected; otherwise the cores online. */
/* The reason phrase of `status` (RFC 9110). */
static inline __attribute__((unused)) const char *fastc_http_reason(int status) {
    switch (status) {
    case 100: return "Continue";
    case 200: return "OK";
    case 201: return "Created";
    case 202: return "Accepted";
    case 204: return "No Content";
    case 206: return "Partial Content";
    case 301: return "Moved Permanently";
    case 302: return "Found";
    case 303: return "See Other";
    case 304: return "Not Modified";
    case 307: return "Temporary Redirect";
    case 308: return "Permanent Redirect";
    case 400: return "Bad Request";
    case 401: return "Unauthorized";
    case 403: return "Forbidden";
    case 404: return "Not Found";
    case 405: return "Method Not Allowed";
    case 409: return "Conflict";
    case 410: return "Gone";
    case 411: return "Length Required";
    case 412: return "Precondition Failed";
    case 413: return "Content Too Large";
    case 415: return "Unsupported Media Type";
    case 416: return "Range Not Satisfiable";
    case 417: return "Expectation Failed";
    case 422: return "Unprocessable Content";
    case 429: return "Too Many Requests";
    case 431: return "Request Header Fields Too Large";
    case 500: return "Internal Server Error";
    case 501: return "Not Implemented";
    case 502: return "Bad Gateway";
    case 503: return "Service Unavailable";
    case 504: return "Gateway Timeout";
    default: return "Unknown";
    }
}

static inline __attribute__((unused)) int fastc_http_cores(void) {
#ifdef __linux__
    unsigned long mask[16] = { 0 };
    long got = syscall(SYS_sched_getaffinity, 0, sizeof mask, mask);
    if (got > 0) {
        int n = 0;
        for (size_t i = 0; i < (size_t)got / sizeof mask[0]; i++) n += __builtin_popcountl(mask[i]);
        if (n > 0) return n;
    }
#endif
    long n = sysconf(_SC_NPROCESSORS_ONLN);
    return n > 0 ? (int)n : 1;
}

/* Set by SIGTERM or SIGINT in the supervising parent. */
static volatile sig_atomic_t fastc_http_stopping __attribute__((unused));

static __attribute__((unused)) void fastc_http_on_stop(int sig) {
    (void)sig;
    fastc_http_stopping = 1;
}

/* Restarts and how a worker's exit counts toward giving up. A worker
 * that had served and exits within FASTC_HTTP_STEADY_MS of starting, as
 * the one before it in its slot did, waits before it is started again:
 * FASTC_HTTP_BACKOFF_MS for the second such exit in a row, twice as long
 * for each one after, up to FASTC_HTTP_BACKOFF_MAX_MS. The other workers
 * go on serving meanwhile. Each slot logs its exits at most once each
 * FASTC_HTTP_LOG_MS, with a count of those it left out. */
#define FASTC_HTTP_RESTART_MS 200
#define FASTC_HTTP_EARLY_MS 1000
#define FASTC_HTTP_EARLY_LIMIT 3
#define FASTC_HTTP_STEADY_MS 10000
#define FASTC_HTTP_BACKOFF_MS 100
#define FASTC_HTTP_BACKOFF_MAX_MS 1000
#define FASTC_HTTP_LOG_MS 1000

typedef struct {
    pid_t pid;
    int64_t started_ms;
    int early; /* exits within FASTC_HTTP_EARLY_MS of starting, in a row */
    int quick; /* exits within FASTC_HTTP_STEADY_MS of starting, in a row */
    int64_t restart_at; /* when to start the slot again, once its worker exited */
    int64_t logged_ms; /* when the slot's last exit was logged */
    int unlogged; /* exits since then that were not */
} FastcHttpWorker;

/* The wait before starting again a worker that has exited within
 * FASTC_HTTP_STEADY_MS of starting `quick` times in a row. */
static inline __attribute__((unused)) int fastc_http_backoff_ms(int quick) {
    if (quick < 2) return 0;
    int64_t ms = FASTC_HTTP_BACKOFF_MS;
    for (int i = 2; i < quick && ms < FASTC_HTTP_BACKOFF_MAX_MS; i++) ms *= 2;
    return ms < FASTC_HTTP_BACKOFF_MAX_MS ? (int)ms : FASTC_HTTP_BACKOFF_MAX_MS;
}

static inline __attribute__((unused)) void fastc_http_sleep_ms(int ms) {
    struct timespec ts = { ms / 1000, (long)(ms % 1000) * 1000000L };
    while (nanosleep(&ts, &ts) < 0 && errno == EINTR && !fastc_http_stopping) {}
}

/* Starts one worker. In the child it returns 0, and the child goes back
 * to fastc to run setup and serve; in the parent, the child's pid, or -1. */
static inline __attribute__((unused)) pid_t fastc_http_fork(FastcHttpWorker *w, int slot) {
    fflush(NULL); /* or buffered output would be printed by each child too */
    if (fastc_http_ready) fastc_http_ready[slot] = 0;
    pid_t parent = getpid();
    pid_t pid = fork();
    if (pid == 0) {
        fastc_http_worker = slot;
        if (fastc_http_ready) fastc_http_slot = slot;
        signal(SIGTERM, SIG_DFL);
        signal(SIGINT, SIG_DFL);
#ifdef __linux__
        /* A worker outliving a killed parent would hold the port. If the
         * parent died before the signal was set, the worker now has
         * another parent. Comparing with 1 instead would stop every
         * worker of a parent that is PID 1, as in a container. */
        prctl(PR_SET_PDEATHSIG, SIGTERM);
        if (getppid() != parent) _exit(0);
#endif
        return 0;
    }
    if (pid > 0) {
        w->pid = pid;
        w->started_ms = fastc_http_now_ms();
    }
    return pid;
}

/* Stops every worker: SIGTERM, then SIGKILL for any still running after
 * five seconds. */
static inline __attribute__((unused)) void fastc_http_stop_all(FastcHttpWorker *ws, int n) {
    for (int i = 0; i < n; i++)
        if (ws[i].pid > 0) kill(ws[i].pid, SIGTERM);
    int64_t deadline = fastc_http_now_ms() + 5000;
    for (int i = 0; i < n; i++) {
        while (ws[i].pid > 0) {
            pid_t got = waitpid(ws[i].pid, NULL, WNOHANG);
            if (got == ws[i].pid || (got < 0 && errno != EINTR)) {
                ws[i].pid = 0;
            } else if (fastc_http_now_ms() >= deadline) {
                kill(ws[i].pid, SIGKILL);
                waitpid(ws[i].pid, NULL, 0);
                ws[i].pid = 0;
            } else {
                struct timespec ts = { 0, 10000000L };
                nanosleep(&ts, NULL);
            }
        }
    }
}

static inline __attribute__((unused)) void fastc_http_report(pid_t pid, int status, int delay_ms, int unlogged) {
    if (WIFSIGNALED(status))
        fprintf(stderr, "std.http: worker %d was killed by signal %d; starting another", (int)pid, WTERMSIG(status));
    else
        fprintf(stderr, "std.http: worker %d exited with status %d; starting another", (int)pid, WEXITSTATUS(status));
    if (delay_ms > 0) fprintf(stderr, " in %d ms", delay_ms);
    if (unlogged > 0) fprintf(stderr, " (%d earlier exits in its slot not logged)", unlogged);
    fputc('\n', stderr);
}

/* Runs `n` workers and replaces any that exit. Returns 1 in a worker,
 * which then serves; in the parent, 0 once SIGTERM or SIGINT stopped the
 * workers, -1 when a worker couldn't be started (errno is kept), and -2
 * when workers kept exiting within a second of starting. */
static inline __attribute__((unused)) int fastc_http_supervise(int n) {
    FastcHttpWorker *ws = calloc((size_t)n, sizeof *ws);
    if (!ws) return -1;
    /* Without the shared flags, every early exit counts, as before. */
    void *flags = mmap(NULL, (size_t)n * sizeof(int), PROT_READ | PROT_WRITE, MAP_SHARED | MAP_ANONYMOUS, -1, 0);
    fastc_http_ready = flags == MAP_FAILED ? NULL : flags;
    struct sigaction sa;
    memset(&sa, 0, sizeof sa);
    sa.sa_handler = fastc_http_on_stop;
    sigemptyset(&sa.sa_mask);
    struct sigaction old_term, old_int;
    sigaction(SIGTERM, &sa, &old_term);
    sigaction(SIGINT, &sa, &old_int);
    int result = 0;
    for (int i = 0; i < n && result == 0; i++) {
        pid_t pid = fastc_http_fork(&ws[i], i);
        if (pid == 0) { free(ws); return 1; }
        if (pid < 0) result = -1;
    }
    while (result == 0 && !fastc_http_stopping) {
        /* Start the workers whose wait is over, and find the next wait. */
        int64_t now = fastc_http_now_ms(), next = -1;
        for (int i = 0; i < n && result == 0; i++) {
            if (ws[i].pid != 0 || ws[i].restart_at == 0) continue;
            if (ws[i].restart_at <= now) {
                ws[i].restart_at = 0;
                pid_t again = fastc_http_fork(&ws[i], i);
                if (again == 0) { free(ws); return 1; }
                if (again < 0) result = -1;
            } else if (next < 0 || ws[i].restart_at < next) {
                next = ws[i].restart_at;
            }
        }
        if (result != 0) break;
        int status;
        pid_t pid = waitpid(-1, &status, next < 0 ? 0 : WNOHANG);
        if (pid == 0 || (pid < 0 && errno == ECHILD && next >= 0)) {
            /* A worker waits to be started, perhaps the only one: look
             * again soon. */
            int64_t left = next - fastc_http_now_ms();
            fastc_http_sleep_ms(left < 1 ? 1 : left > 20 ? 20 : (int)left);
            continue;
        }
        if (pid < 0) {
            if (errno == EINTR) continue;
            result = -1;
            break;
        }
        int i = 0;
        while (i < n && ws[i].pid != pid) i++;
        if (i == n) continue; /* not a worker: a child of the program's own */
        ws[i].pid = 0;
        now = fastc_http_now_ms();
        bool served = fastc_http_ready && fastc_http_ready[i];
        int64_t lived = now - ws[i].started_ms;
        ws[i].early = !served && lived < FASTC_HTTP_EARLY_MS ? ws[i].early + 1 : 0;
        if (ws[i].early >= FASTC_HTTP_EARLY_LIMIT) {
            fprintf(stderr, "std.http: worker %d exited within a second of starting, %d times in a row; stopping\n",
                    (int)pid, FASTC_HTTP_EARLY_LIMIT);
            result = -2;
            break;
        }
        ws[i].quick = served && lived < FASTC_HTTP_STEADY_MS ? ws[i].quick + 1 : served ? 1 : 0;
        int delay = served ? fastc_http_backoff_ms(ws[i].quick) : FASTC_HTTP_RESTART_MS;
        if (ws[i].logged_ms == 0 || now - ws[i].logged_ms >= FASTC_HTTP_LOG_MS) {
            fastc_http_report(pid, status, delay, ws[i].unlogged);
            ws[i].logged_ms = now;
            ws[i].unlogged = 0;
        } else {
            ws[i].unlogged++;
        }
        ws[i].restart_at = now + delay;
        if (ws[i].restart_at == 0) ws[i].restart_at = 1;
    }
    int saved = errno;
    fastc_http_stop_all(ws, n);
    free(ws);
    if (fastc_http_ready) munmap((void *)fastc_http_ready, (size_t)n * sizeof(int));
    fastc_http_ready = NULL;
    sigaction(SIGTERM, &old_term, NULL);
    sigaction(SIGINT, &old_int, NULL);
    fastc_http_stopping = 0;
    errno = saved;
    return result;
}

/* errno, for the error a failed fork gives. */
static inline __attribute__((unused)) int fastc_http_errno(void) {
    return errno;
}

/* A panic while a request is answered (ADR 0121). Before a handler runs
 * or resumes, std.http arms the request's connection when nothing else
 * waits to be sent on it, and disarms it once the answer is queued. A
 * panic or a stack overflow calls fastc_http_on_panic first
 * (fc_panic_notify): it sends a 500 without waiting, closes the sending
 * side, and reads off a little unread input so closing doesn't reset the
 * answer; then the process ends as before. Async-signal-safe: send,
 * shutdown and recv only. The one thread running Fastc code arms and
 * disarms; the handler, on that thread, only reads. */
static volatile sig_atomic_t fastc_http_panic_fd __attribute__((unused)) = -1;
static volatile sig_atomic_t fastc_http_panic_head __attribute__((unused));

/* What the answer to the request being answered varies on: "" until a
 * guarded route was chosen for it, "-" when that names no header (ADR
 * 0061 section 6). std.http's loop sets it before each step of a request,
 * so it is always that request's. Names that don't fit are "*", any. */
static char fastc_http_varied[512] __attribute__((unused));

static inline __attribute__((unused)) void fastc_http_vary_on(const char *names) {
    size_t n = strlen(names);
    if (n >= sizeof fastc_http_varied) {
        names = "*";
        n = 1;
    }
    memcpy(fastc_http_varied, names, n + 1);
    __atomic_signal_fence(__ATOMIC_SEQ_CST); /* fastc_http_on_panic reads it */
}

static inline __attribute__((unused)) const char *fastc_http_varies(void) {
    return fastc_http_varied;
}

static __attribute__((unused)) void fastc_http_on_panic(void) {
    static const char start[] = "HTTP/1.1 500 Internal Server Error\r\ncontent-type: text/plain; charset=utf-8\r\n";
    static const char unstored[] = "cache-control: no-store\r\n", vary[] = "vary: ", line[] = "\r\n";
    static const char end[] = "content-length: 26\r\nconnection: close\r\n\r\n500 Internal Server Error\n";
    static char answer[sizeof start + sizeof unstored + sizeof vary + sizeof fastc_http_varied + sizeof line + sizeof end];
    static char sink[4096];
    int fd = fastc_http_panic_fd, saved = errno;
    fastc_http_panic_fd = -1;
    if (fd < 0) return;
#ifdef MSG_NOSIGNAL
    int flags = MSG_DONTWAIT | MSG_NOSIGNAL;
#else
    int flags = MSG_DONTWAIT; /* macOS: the socket has SO_NOSIGPIPE */
#endif
    const struct { const char *text; size_t n; } parts[] = {
        {start, sizeof start - 1},
        {unstored, fastc_http_varied[0] ? sizeof unstored - 1 : 0},
        {vary, fastc_http_varied[0] && fastc_http_varied[0] != '-' ? sizeof vary - 1 : 0},
        {fastc_http_varied, strlen(fastc_http_varied)},
        {line, sizeof line - 1},
        {end, sizeof end - 1 - (fastc_http_panic_head ? 26 : 0)}, /* a HEAD answer has no body */
    };
    size_t n = 0;
    for (size_t i = 0; i < sizeof parts / sizeof parts[0]; i++) {
        if ((i == 3 || i == 4) && !parts[2].n) continue;
        memcpy(answer + n, parts[i].text, parts[i].n);
        n += parts[i].n;
    }
    const char *p = answer;
    while (n) {
        ssize_t w = send(fd, p, n, flags);
        if (w > 0) {
            p += w;
            n -= (size_t)w;
        } else if (!(w < 0 && errno == EINTR)) {
            break;
        }
    }
    shutdown(fd, SHUT_WR);
    for (int i = 0; i < 16 && recv(fd, sink, sizeof sink, MSG_DONTWAIT) > 0; i++) {}
    errno = saved;
}

static inline __attribute__((unused)) void fastc_http_panic_arm(int fd, bool head) {
    fastc_http_panic_head = head;
    fastc_http_panic_fd = fd;
    fc_panic_notify = fastc_http_on_panic;
}

static inline __attribute__((unused)) void fastc_http_panic_disarm(void) {
    fastc_http_panic_fd = -1;
}

/* Ends a worker whose server stopped. Output is flushed first. */
static inline __attribute__((unused)) void fastc_http_worker_exit(int code) {
    fflush(NULL);
    _exit(code);
}

/* Why the last `fastc_http_open_file` or `fastc_http_open_under` gave
 * -1: true when the worker had no descriptor left, which is answered 503,
 * not 404, as the file may well be there. */
static int fastc_http_open_failed __attribute__((unused));

static inline __attribute__((unused)) bool fastc_http_open_busy(void) {
    return fastc_http_open_failed == EMFILE || fastc_http_open_failed == ENFILE;
}

static inline __attribute__((unused)) int fastc_http_open_fail(void) {
    fastc_http_open_failed = errno;
    return -1;
}

/* `fd` if it is open on a regular file, or -1, closing it: a FIFO or a
 * device is never read, as it could block the worker. The file was opened
 * without waiting (O_NONBLOCK, for whatever was at the path); a regular
 * file is then read as usual. */
static inline __attribute__((unused)) int fastc_http_regular(int fd) {
    struct stat st;
    if (fd < 0) return fastc_http_open_fail();
    if (fstat(fd, &st) != 0 || !S_ISREG(st.st_mode)) {
        fastc_http_open_failed = ENOENT;
        close(fd);
        return -1;
    }
    int flags = fcntl(fd, F_GETFL);
    if (flags >= 0) fcntl(fd, F_SETFL, flags & ~O_NONBLOCK);
    fastc_http_open_failed = 0;
    return fd;
}

/* The regular file at `path` opened for reading, or -1. Opening doesn't
 * wait, whatever is at the path. */
static inline __attribute__((unused)) int fastc_http_open_file(const char *path) {
    return fastc_http_regular(open(path, O_RDONLY | O_NONBLOCK | O_CLOEXEC | O_NOCTTY));
}

/* The regular file at `rest`, names split by `/`, under folder `dir`,
 * opened for reading, or -1. Each name is opened in the folder before it
 * without following a symbolic link, so the file is under `dir` however
 * the folder changes meanwhile; `dir` itself may be a link. */
static inline __attribute__((unused)) int fastc_http_open_under(const char *dir, const char *rest) {
    int at = open(dir, O_RDONLY | O_DIRECTORY | O_CLOEXEC);
    if (at < 0) return fastc_http_open_fail();
    char name[256];
    const char *p = rest;
    for (;;) {
        const char *slash = strchr(p, '/');
        size_t n = slash ? (size_t)(slash - p) : strlen(p);
        bool dots = n <= 2 && p[0] == '.' && (n == 1 || p[1] == '.');
        if (n == 0 || n >= sizeof name || dots) {
            close(at);
            fastc_http_open_failed = ENOENT;
            return -1;
        }
        memcpy(name, p, n);
        name[n] = '\0';
        int flags = O_RDONLY | O_NOFOLLOW | O_NONBLOCK | O_CLOEXEC | O_NOCTTY | (slash ? O_DIRECTORY : 0);
        int next = openat(at, name, flags);
        int saved = errno;
        close(at);
        errno = saved;
        if (next < 0) return fastc_http_open_fail();
        if (!slash) return fastc_http_regular(next);
        at = next;
        p = slash + 1;
    }
}

/* What `fstat` says of the file open on `fd`: its size in bytes for
 * `what` 0, when it last changed in seconds since 1970 for 1, its device
 * for 2 and its inode for 3; -1 when `fstat` fails. */
static inline __attribute__((unused)) int64_t fastc_http_stat(int fd, int what) {
    struct stat st;
    if (fstat(fd, &st) != 0) return -1;
    switch (what) {
    case 0: return (int64_t)st.st_size;
    case 1: return (int64_t)st.st_mtime;
    case 2: return (int64_t)st.st_dev;
    default: return (int64_t)st.st_ino;
    }
}

/* `fastc_http_stat` of a file std/http.fc holds as an `OpenFile`. */
static inline __attribute__((unused)) int64_t fastc_http_file_stat(int fd, int what) {
    return fastc_http_stat(fd, what);
}

/* The files `file` and `files` opened that no connection has taken yet,
 * each by a number that names one opening only. An answer names its file
 * by that number (`FileBody.opened`), so the connection sending it takes
 * the descriptor opened for it rather than open the file again. Those
 * not taken when the handler that opened them has answered are closed,
 * and at most FASTC_HTTP_KEPT are kept, the oldest closed first, so an
 * answer that isn't sent, as a 304 or one a test reads, holds no
 * descriptor for long; one sent after its file was closed opens it again. */
#define FASTC_HTTP_KEPT 16
static struct {
    int64_t id;
    int fd;
} fastc_http_kept[FASTC_HTTP_KEPT] __attribute__((unused));
static int64_t fastc_http_kept_next __attribute__((unused)) = 1;

/* Keeps `fd`, giving its number. */
static inline __attribute__((unused)) int64_t fastc_http_keep(int fd) {
    int at = 0;
    for (int i = 0; i < FASTC_HTTP_KEPT; i++) {
        if (fastc_http_kept[i].id == 0) {
            at = i;
            break;
        }
        if (fastc_http_kept[i].id < fastc_http_kept[at].id) at = i;
    }
    if (fastc_http_kept[at].id != 0) close(fastc_http_kept[at].fd);
    fastc_http_kept[at].id = fastc_http_kept_next;
    fastc_http_kept[at].fd = fd;
    return fastc_http_kept_next++;
}

/* The descriptor kept as `id`, no longer kept, or -1 once it was closed. */
static inline __attribute__((unused)) int fastc_http_take(int64_t id) {
    for (int i = 0; i < FASTC_HTTP_KEPT; i++) {
        if (id > 0 && fastc_http_kept[i].id == id) {
            fastc_http_kept[i].id = 0;
            return fastc_http_kept[i].fd;
        }
    }
    return -1;
}

/* The number the next file kept gets. */
static inline __attribute__((unused)) int64_t fastc_http_kept_mark(void) {
    return fastc_http_kept_next;
}

/* Closes the files kept since `mark`, which no connection took. */
static inline __attribute__((unused)) void fastc_http_release_kept(int64_t mark) {
    for (int i = 0; i < FASTC_HTTP_KEPT; i++) {
        if (fastc_http_kept[i].id >= mark && fastc_http_kept[i].id != 0) {
            close(fastc_http_kept[i].fd);
            fastc_http_kept[i].id = 0;
        }
    }
}

/* `fastc_http_open_file` and `fastc_http_open_under` again, for a file
 * std/http.fc holds as an `OpenFile` once it is open. */
static inline __attribute__((unused)) int fastc_http_reopen_file(const char *path) {
    return fastc_http_open_file(path);
}

static inline __attribute__((unused)) int fastc_http_reopen_under(const char *dir, const char *rest) {
    return fastc_http_open_under(dir, rest);
}

/* Reads exactly the `n` bytes of the file open on `fd` from byte `at`
 * into `buf`: false when it can't, as when the file shrank. */
static inline __attribute__((unused)) bool fastc_http_read_fd(int fd, void *buf, size_t n, int64_t at) {
    size_t got = 0;
    if (at < 0) return false;
    while (got < n) {
        ssize_t r = pread(fd, (char *)buf + got, n - got, (off_t)(at + (int64_t)got));
        if (r > 0) got += (size_t)r;
        else if (!(r < 0 && errno == EINTR)) return false;
    }
    return true;
}

/* What `fastc_http_send_file` gives when the file ended before the bytes
 * asked for: it shrank after its length was sent in the head. */
#define FASTC_HTTP_FILE_ENDED (-2)

/* Sends `head`, the bytes queued before a file, then up to `n` bytes of
 * the file open on `fd` from byte `at`, to socket `sock`, in one call and
 * without waiting: the bytes sent, `head`'s first, 0 when the socket's
 * buffer is full, -1 when the socket has failed, or FASTC_HTTP_FILE_ENDED
 * when the file holds no byte at `at` (it shrank). Sending them together
 * keeps a small file in the head's packet. The file's bytes pass through
 * a buffer on the stack, and what the socket doesn't take is read again
 * next time, so no connection holds any of the file. The file's own
 * offset is left alone, so one descriptor can be sent to several
 * connections at once. sendfile(2) isn't used: the socket would keep the
 * file's pages, not their bytes, until they are sent, so a file cut short
 * meanwhile would send zeros it never held. */
static inline __attribute__((unused)) int64_t fastc_http_send_file(int sock, const void *head, size_t head_n, int fd, int64_t at, int64_t n) {
    char buf[65536];
    if (n <= 0 || at < 0) return 0;
    size_t want = n > (int64_t)sizeof buf ? sizeof buf : (size_t)n;
    ssize_t got;
    do {
        got = pread(fd, buf, want, (off_t)at);
    } while (got < 0 && errno == EINTR);
    if (got <= 0) return FASTC_HTTP_FILE_ENDED;
    struct iovec parts[2];
    int count = 0;
    if (head_n) {
        parts[count].iov_base = (void *)head;
        parts[count].iov_len = head_n;
        count++;
    }
    parts[count].iov_base = buf;
    parts[count].iov_len = (size_t)got;
    count++;
    struct msghdr msg;
    memset(&msg, 0, sizeof msg);
    msg.msg_iov = parts;
    msg.msg_iovlen = count;
#ifdef MSG_NOSIGNAL
    const int flags = MSG_NOSIGNAL;
#else
    const int flags = 0; /* macOS: the socket has SO_NOSIGPIPE */
#endif
    for (;;) {
        ssize_t w = sendmsg(sock, &msg, flags);
        if (w >= 0) return (int64_t)w;
        if (errno == EINTR) continue;
        if (errno == EAGAIN || errno == EWOULDBLOCK) return 0;
        return -1;
    }
}

static inline __attribute__((unused)) int fastc_http_hex_digit(unsigned char b) {
    if (b >= '0' && b <= '9') return b - '0';
    if (b >= 'a' && b <= 'f') return b - 'a' + 10;
    if (b >= 'A' && b <= 'F') return b - 'A' + 10;
    return -1;
}

/* `%2F` and the rest of `s` decoded into `out`, and `+` as a space when
 * `plus`; a `%` not followed by two hex digits stays as it is. Returns the
 * decoded length, which is at most `n`. */
static inline __attribute__((unused)) int64_t fastc_http_percent_decode(const void *s, size_t n, bool plus, void *out, size_t out_n) {
    const unsigned char *in = s;
    unsigned char *o = out;
    size_t k = 0;
    for (size_t i = 0; i < n && k < out_n; k++) {
        int hi = i + 2 < n ? fastc_http_hex_digit(in[i + 1]) : -1;
        int lo = i + 2 < n ? fastc_http_hex_digit(in[i + 2]) : -1;
        if (in[i] == '%' && hi >= 0 && lo >= 0) {
            o[k] = (unsigned char)(hi * 16 + lo);
            i += 3;
        } else {
            o[k] = plus && in[i] == '+' ? ' ' : in[i];
            i += 1;
        }
    }
    return (int64_t)k;
}

/* The media type a file is served with, by the extension of `path`. */
static inline __attribute__((unused)) const char *fastc_http_content_type(const char *path) {
    static const char *const types[][2] = {
        {"html", "text/html; charset=utf-8"}, {"css", "text/css; charset=utf-8"},
        {"js", "text/javascript; charset=utf-8"}, {"mjs", "text/javascript; charset=utf-8"},
        {"json", "application/json"}, {"txt", "text/plain; charset=utf-8"},
        {"svg", "image/svg+xml"}, {"png", "image/png"}, {"jpg", "image/jpeg"},
        {"jpeg", "image/jpeg"}, {"gif", "image/gif"}, {"webp", "image/webp"},
        {"ico", "image/x-icon"}, {"wasm", "application/wasm"}, {"pdf", "application/pdf"},
        {"woff2", "font/woff2"},
    };
    const char *dot = strrchr(path, '.');
    const char *ext = dot ? dot + 1 : path;
    for (size_t i = 0; i < sizeof types / sizeof types[0]; i++) {
        if (strcasecmp(ext, types[i][0]) == 0) return types[i][1];
    }
    return "application/octet-stream";
}
