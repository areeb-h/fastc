/* std.postgres's shim (ADR 0084 PG1): connecting through libpq with the
 * policy of section 8, and a statement's result read one row at a time in
 * text format. std.sql's shim, pasted before this one, holds the
 * program's database table. */
#include <arpa/inet.h>
#include <errno.h>
#include <libpq-fe.h>
#include <fcntl.h>
#include <netinet/in.h>
#include <sys/socket.h>
#include <sys/un.h>
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <strings.h>
#include <unistd.h>

/* Why the last connect was refused before libpq was asked, or "". Never
 * holds the URL or any part of it: it may hold a password. */
static char fastc_pg_refusal_text[256];

static inline __attribute__((unused)) const char *fastc_pg_refusal(void) { return fastc_pg_refusal_text; }

static inline void fastc_pg_refuse(const char *why) {
    snprintf(fastc_pg_refusal_text, sizeof fastc_pg_refusal_text, "%s", why);
}

/* Whether the socket address `a` is this machine: 127.0.0.0/8, ::1 or
 * ::ffff:127.0.0.0/104. */
static inline int fastc_pg_loopback(int family, const void *a) {
    if (family == AF_INET) return (ntohl(((const struct in_addr *)a)->s_addr) >> 24) == 127;
    const struct in6_addr *b = (const struct in6_addr *)a;
    return IN6_IS_ADDR_LOOPBACK(b) || (IN6_IS_ADDR_V4MAPPED(b) && b->s6_addr[12] == 127);
}

/* `text` (n bytes) as a numeric IPv4 or IPv6 address written back in its
 * canonical form into `out`: 4 or 6 for its family, 0 if it isn't one. */
static inline int fastc_pg_numeric(const char *text, size_t n, char out[INET6_ADDRSTRLEN], unsigned char addr[16]) {
    char s[INET6_ADDRSTRLEN];
    if (n == 0 || n >= sizeof s) return 0;
    memcpy(s, text, n);
    s[n] = 0;
    if (inet_pton(AF_INET, s, addr) == 1) return inet_ntop(AF_INET, addr, out, INET6_ADDRSTRLEN) ? 4 : 0;
    if (inet_pton(AF_INET6, s, addr) == 1) return inet_ntop(AF_INET6, addr, out, INET6_ADDRSTRLEN) ? 6 : 0;
    return 0;
}

static void fastc_pg_notice(void *arg, const char *message) {
    (void)arg;
    (void)message;
}

/* Whether the connection's peer is this machine: a Unix socket or a
 * loopback address. Checked once connected, as well as the target
 * before connecting; the target is the decision. */
static inline int fastc_pg_peer_local(PGconn *c) {
    int fd = PQsocket(c);
    struct sockaddr_storage peer;
    socklen_t len = sizeof peer;
    if (fd < 0 || getpeername(fd, (struct sockaddr *)&peer, &len) != 0) return 0;
    if (peer.ss_family == AF_UNIX) return 1;
    if (peer.ss_family == AF_INET) return fastc_pg_loopback(AF_INET, &((const struct sockaddr_in *)&peer)->sin_addr);
    if (peer.ss_family == AF_INET6) return fastc_pg_loopback(AF_INET6, &((const struct sockaddr_in6 *)&peer)->sin6_addr);
    return 0;
}

/* A growing comma-separated list. */
typedef struct FcPgList {
    char *s;
    size_t n, cap;
    int count, failed;
} FcPgList;

static inline void fastc_pg_add(FcPgList *l, const char *p, size_t n) {
    if (l->failed) return;
    if (l->n + n + 2 > l->cap) {
        size_t cap = (l->n + n + 2) * 2;
        char *s = realloc(l->s, cap);
        if (!s) {
            l->failed = 1;
            return;
        }
        l->s = s;
        l->cap = cap;
    }
    if (l->count++ > 0) l->s[l->n++] = ',';
    memcpy(l->s + l->n, p, n);
    l->n += n;
    l->s[l->n] = 0;
}

/* How many items libpq reads in a comma-separated list (none when it's
 * empty), and item `i`'s start and length. */
static inline int fastc_pg_items(const char *s) {
    if (!s || !*s) return 0;
    int n = 1;
    for (; *s; s++) n += *s == ',';
    return n;
}

static inline const char *fastc_pg_item(const char *s, int i, size_t *n) {
    for (; i > 0; i--) s += strcspn(s, ",") + 1;
    *n = strcspn(s, ",");
    return s;
}

#define FASTC_PG_NOT_LOCAL \
    "`insecure_local` is for a Unix socket, localhost or a loopback address; the connection would go to another host " \
    "(from the URL, PGHOST or PGHOSTADDR), which is reached with sslmode=verify-full"

/* The hosts libpq will try, worked out from the host, hostaddr and port
 * lists the way libpq's connection options are (an item of hostaddr is
 * the address connected to, whatever host says; else a host that is
 * empty is the default Unix socket directory, one starting with `/` or
 * `@` a socket, and any other a name looked up), and written back into
 * `h`, `a` and `p` with one item per host, so that libpq connects to
 * exactly those. With `insecure_local` every host must be this machine: a
 * socket, a loopback address, or `localhost`, which is written as
 * 127.0.0.1 and ::1 so no lookup can send it elsewhere; any other name
 * is refused, since DNS answers for it. Without it, a socket is refused.
 * Gives NULL, or why the hosts are refused. */
static inline const char *fastc_pg_target(const char *host, const char *hostaddr, const char *port, int insecure_local,
                                          FcPgList *h, FcPgList *a, FcPgList *p) {
    int nh = fastc_pg_items(host), na = fastc_pg_items(hostaddr), np = fastc_pg_items(port);
    if (nh && na && nh != na) return "host and hostaddr list different numbers of hosts: write one hostaddr per host";
    int n = nh ? nh : na ? na : 1;
    if (np > 1 && np != n) return "port lists a different number of ports than there are hosts: write one port, or one per host";
    for (int i = 0; i < n; i++) {
        size_t hn = 0, an = 0, pn = 0;
        const char *hi = nh ? fastc_pg_item(host, i, &hn) : "";
        const char *ai = na ? fastc_pg_item(hostaddr, i, &an) : "";
        const char *pi = np ? fastc_pg_item(port, np > 1 ? i : 0, &pn) : "";
        char canon[INET6_ADDRSTRLEN];
        unsigned char bytes[16];
        int socket = an == 0 && (hn == 0 || hi[0] == '/' || hi[0] == '@');
        if (socket && !insecure_local)
            return "a Unix socket has no TLS: pass `insecure_local: true` to connect through one, or name a host to reach with sslmode=verify-full";
        if (!insecure_local || socket) {
            fastc_pg_add(h, hi, hn);
            fastc_pg_add(a, ai, an);
            fastc_pg_add(p, pi, pn);
            continue;
        }
        /* insecure_local over TCP: the address connected to must be a
         * loopback address libpq reads without a lookup. */
        const char *literal = an ? ai : hi;
        size_t ln = an ? an : hn;
        int family = fastc_pg_numeric(literal, ln, canon, bytes);
        if (family) {
            if (!fastc_pg_loopback(family == 4 ? AF_INET : AF_INET6, bytes))
                return FASTC_PG_NOT_LOCAL;
            fastc_pg_add(h, hi, hn);
            fastc_pg_add(a, canon, strlen(canon));
            fastc_pg_add(p, pi, pn);
        } else if (an) {
            return "`insecure_local` needs hostaddr to be a numeric loopback address, such as 127.0.0.1 or ::1";
        } else if (hn == 9 && strncasecmp(hi, "localhost", 9) == 0) {
            fastc_pg_add(h, hi, hn);
            fastc_pg_add(a, "127.0.0.1", 9);
            fastc_pg_add(p, pi, pn);
            fastc_pg_add(h, hi, hn);
            fastc_pg_add(a, "::1", 3);
            fastc_pg_add(p, pi, pn);
        } else {
            return FASTC_PG_NOT_LOCAL;
        }
    }
    return NULL;
}

/* The value of `key` in libpq's options `opts`, or NULL when it has none
 * (libpq takes an empty value as none too). */
static inline const char *fastc_pg_option(PQconninfoOption *opts, const char *key) {
    for (PQconninfoOption *o = opts; o && o->keyword; o++)
        if (strcmp(o->keyword, key) == 0) return o->val && *o->val ? o->val : NULL;
    return NULL;
}

/* Options connect sets itself (the target and the policy), so neither the
 * URL's nor the environment's values are passed on as they are. */
static inline int fastc_pg_owned(const char *key) {
    static const char *const owned[] = {"host", "hostaddr", "port", "service", "sslmode", "require_auth", "channel_binding",
                                        "gssencmode", "ssl_min_protocol_version", "client_encoding", NULL};
    for (int i = 0; owned[i]; i++)
        if (strcmp(key, owned[i]) == 0) return 1;
    return 0;
}

struct FcPgState;
static inline struct FcPgState *fastc_pg_state(PGconn *c, int create);

/* Connects to `url` (a URL or libpq's key=value text) by section 8's
 * policy, deciding where it connects before any byte is sent:
 *
 * - The options libpq would use are worked out first: the URL's, else
 *   the environment's (PGHOST, PGHOSTADDR, PGPORT, PGSSLMODE…) and
 *   libpq's defaults, from PQconndefaults. A service file (`service` in
 *   the URL or PGSERVICE) is refused: libpq can't be asked what one holds
 *   without connecting.
 * - The hosts are judged (fastc_pg_target) and every option is then
 *   passed to libpq explicitly, the hosts as numeric addresses where
 *   `insecure_local` needs them, so no environment variable, service
 *   file or name lookup can send the connection anywhere else.
 * - TLS `verify-full` unless `insecure_local`; SCRAM-SHA-256 only, so
 *   `password` and `md5` are refused, and with `insecure_local` also no
 *   authentication at all (a Unix socket's peer or trust); channel
 *   binding when the server offers it over TLS; no GSSAPI encryption in
 *   place of TLS; TLS 1.2 at least. The URL can't loosen these (it is
 *   refused) and the environment can only tighten them.
 *
 * Once connected, the socket is checked too, as a second line: TLS in
 * use without `insecure_local`, a peer on this machine with it. Gives 0
 * and the connection, 1 when the policy refused it (fastc_pg_refusal
 * says why), or 2 with a connection whose error libpq reports. */
static inline __attribute__((unused)) int fastc_pg_connect(const char *url, int insecure_local, PGconn **out) {
    *out = NULL;
    fastc_pg_refusal_text[0] = 0;
    char *err = NULL;
    PQconninfoOption *opts = PQconninfoParse(url, &err);
    if (!opts) {
        /* libpq's message can quote the text, so it isn't passed on. */
        if (err) PQfreemem(err);
        fastc_pg_refuse("the URL isn't one libpq reads: write postgresql://user@host/database?sslmode=verify-full, or key=value pairs");
        return 1;
    }
    const char *service = getenv("PGSERVICE");
    if (fastc_pg_option(opts, "service") || (service && *service)) {
        PQconninfoFree(opts);
        fastc_pg_refuse("connect doesn't read a service file (`service` or PGSERVICE), which can name another host and settings: write the host in the URL");
        return 1;
    }
    PQconninfoOption *defaults = PQconndefaults();
    if (!defaults) {
        PQconninfoFree(opts);
        fastc_pg_refuse("out of memory");
        return 1;
    }
    /* The URL's value, else the environment's or libpq's default. */
#define FASTC_PG_GIVEN(key) (fastc_pg_option(opts, key) ? fastc_pg_option(opts, key) : fastc_pg_option(defaults, key))
    const char *sslmode = fastc_pg_option(opts, "sslmode"), *auth = fastc_pg_option(opts, "require_auth");
    const char *binding = FASTC_PG_GIVEN("channel_binding"), *gss = fastc_pg_option(opts, "gssencmode");
    const char *tls_min = FASTC_PG_GIVEN("ssl_min_protocol_version");
    const char *why = NULL;
    char text[200];
    FcPgList h = {0}, a = {0}, p = {0};
    if (!insecure_local && sslmode && strcmp(sslmode, "verify-full") != 0) {
        snprintf(text, sizeof text, "sslmode=%.20s doesn't verify the server: write sslmode=verify-full, or leave it out", sslmode);
        why = text;
    } else if (auth && strcmp(auth, "scram-sha-256") != 0) {
        why = "require_auth is set by connect: SCRAM-SHA-256 only, so `password` and `md5` are refused; leave require_auth out";
    } else if (fastc_pg_option(opts, "channel_binding") && strcmp(fastc_pg_option(opts, "channel_binding"), "disable") == 0) {
        why = "channel_binding=disable is refused: leave channel_binding out, and the server's SCRAM-SHA-256-PLUS binds the login to its TLS";
    } else if (gss && strcmp(gss, "require") == 0) {
        why = "gssencmode=require is refused: connect encrypts with TLS (sslmode=verify-full), so leave gssencmode out";
    } else {
        why = fastc_pg_target(FASTC_PG_GIVEN("host"), FASTC_PG_GIVEN("hostaddr"), FASTC_PG_GIVEN("port"), insecure_local, &h, &a, &p);
    }
    if (!why && (h.failed || a.failed || p.failed)) why = "out of memory";
    int count = 0;
    for (PQconninfoOption *o = defaults; o->keyword; o++) count++;
    const char **keys = why ? NULL : calloc((size_t)count + 12, sizeof *keys);
    const char **vals = why ? NULL : calloc((size_t)count + 12, sizeof *vals);
    if (!why && (!keys || !vals)) why = "out of memory";
    if (why) {
        fastc_pg_refuse(why);
        free(keys);
        free(vals);
        free(h.s);
        free(a.s);
        free(p.s);
        PQconninfoFree(defaults);
        PQconninfoFree(opts);
        return 1;
    }
    int n = 0;
    /* Every other option the connection would use, passed explicitly. */
    for (PQconninfoOption *o = defaults; o->keyword; o++) {
        const char *v = FASTC_PG_GIVEN(o->keyword);
        if (!v || fastc_pg_owned(o->keyword)) continue;
        keys[n] = o->keyword;
        vals[n++] = v;
    }
    /* The hosts judged above, one item each. An empty list (one host, the
     * default socket) is libpq's none: PGHOST and PGHOSTADDR, read just
     * now, have no value either. */
    keys[n] = "host";
    vals[n++] = h.s ? h.s : "";
    keys[n] = "hostaddr";
    vals[n++] = a.s ? a.s : "";
    keys[n] = "port";
    vals[n++] = p.s ? p.s : "";
    /* The policy, set explicitly so the environment can't weaken it:
     * PGSSLMODE, PGREQUIREAUTH, PGCHANNELBINDING, PGGSSENCMODE and
     * PGSSLMINPROTOCOLVERSION only ever make it stricter. */
    keys[n] = "sslmode";
    vals[n++] = !insecure_local ? "verify-full" : FASTC_PG_GIVEN("sslmode") ? FASTC_PG_GIVEN("sslmode") : "prefer";
    keys[n] = "require_auth";
    vals[n++] = insecure_local ? "scram-sha-256,none" : "scram-sha-256";
    keys[n] = "channel_binding";
    vals[n++] = binding && strcmp(binding, "require") == 0 ? "require" : "prefer";
    keys[n] = "gssencmode";
    vals[n++] = "disable";
    keys[n] = "ssl_min_protocol_version";
    vals[n++] = tls_min && strcmp(tls_min, "TLSv1.3") == 0 ? "TLSv1.3" : "TLSv1.2";
    keys[n] = "client_encoding";
    vals[n++] = "UTF8";
    keys[n] = NULL;
    vals[n] = NULL;
#undef FASTC_PG_GIVEN
    *out = PQconnectdbParams(keys, vals, 0);
    free(keys);
    free(vals);
    free(h.s);
    free(a.s);
    free(p.s);
    PQconninfoFree(defaults);
    PQconninfoFree(opts);
    if (!*out) {
        fastc_pg_refuse("out of memory");
        return 1;
    }
    if (PQstatus(*out) != CONNECTION_OK) return 2;
    if (insecure_local ? !fastc_pg_peer_local(*out) : !PQsslInUse(*out)) {
        PQfinish(*out);
        *out = NULL;
        fastc_pg_refuse(insecure_local
            ? "`insecure_local` is for a Unix socket, localhost or a loopback address, and the connection reached another host"
            : "the connection doesn't use TLS: name a host to reach with sslmode=verify-full, or pass `insecure_local: true` for a Unix socket");
        return 1;
    }
    /* A server's NOTICE and WARNING messages aren't printed: the program
     * didn't write them, and they can quote a statement's values. */
    PQsetNoticeProcessor(*out, fastc_pg_notice, NULL);
    /* From the start, so that a process forked later knows it. */
    if (!fastc_pg_state(*out, 1)) {
        PQfinish(*out);
        *out = NULL;
        fastc_pg_refuse("out of memory");
        return 1;
    }
    return 0;
}

/* ---- Per-connection state: transaction blocks (ADR 0084 section 7) ----
 * Kept per connection in a list this process owns; fastc runs one
 * thread, so it isn't locked. */
#define FASTC_PG_DEPTH 64

typedef struct FcPgState {
    PGconn *conn;
    /* The process that opened it, and whether this one was forked since. */
    pid_t pid;
    int foreign;
    /* How many blocks are open, each one's owner token, the next token to
     * give, the depth a statement first failed at (0: none) and its
     * message. */
    int depth, aborted;
    int64_t owners[FASTC_PG_DEPTH];
    int64_t next_owner;
    char *first;
    /* For a nested block that set `lock_timeout` ([0]) or
     * `statement_timeout` ([1]), the enclosing block's value, put back
     * when it is released (ADR 0084 PG3c); NULL otherwise. */
    char *outer_limit[FASTC_PG_DEPTH][2];
    struct FcPgState *next;
} FcPgState;

static FcPgState *fastc_pg_states;

/* In a process forked since the connection was opened, such as one of
 * std.http's workers, the session is the other process's: this one's copy of
 * the socket goes nowhere from now on, so nothing here uses or ends it. */
static inline FcPgState *fastc_pg_ours(FcPgState *s) {
    if (s->pid == getpid()) return s;
    int nowhere = open("/dev/null", O_RDWR | O_CLOEXEC);
    if (PQsocket(s->conn) >= 0 && (nowhere < 0 || dup2(nowhere, PQsocket(s->conn)) < 0)) {
        fprintf(stderr, "std.postgres: a connection opened before this process was forked can't be let go\n");
        _exit(101);
    }
    if (nowhere >= 0) close(nowhere);
    s->pid = getpid();
    s->foreign = 1;
    return s;
}

static inline FcPgState *fastc_pg_state(PGconn *c, int create) {
    for (FcPgState *s = fastc_pg_states; s; s = s->next)
        if (s->conn == c) return fastc_pg_ours(s);
    if (!create) return NULL;
    FcPgState *s = calloc(1, sizeof *s);
    if (!s) return NULL;
    s->conn = c;
    s->pid = getpid();
    s->next = fastc_pg_states;
    fastc_pg_states = s;
    return s;
}

/* Whether it is another process's, which runs no statement here. */
static inline int fastc_pg_foreign(PGconn *c) {
    FcPgState *s = fastc_pg_state(c, 0);
    return s && s->foreign;
}

static inline __attribute__((unused)) void fastc_pg_close(PGconn *c) {
    if (!c) return;
    (void)fastc_pg_state(c, 0);
    for (FcPgState **at = &fastc_pg_states; *at; at = &(*at)->next) {
        if ((*at)->conn == c) {
            FcPgState *s = *at;
            *at = s->next;
            free(s->first);
            for (int d = 0; d < FASTC_PG_DEPTH; d++) {
                free(s->outer_limit[d][0]);
                free(s->outer_limit[d][1]);
            }
            free(s);
            break;
        }
    }
    PQfinish(c);
}

/* libpq's last message on the connection, its trailing newline removed. */
static inline __attribute__((unused)) const char *fastc_pg_conn_error(PGconn *c) {
    static char buf[512];
    FcPgState *s = c ? fastc_pg_state(c, 0) : NULL;
    if (s && s->foreign) return "the connection was opened before this process was forked: open it in each worker's setup";
    snprintf(buf, sizeof buf, "%s", c ? PQerrorMessage(c) : "no connection");
    size_t n = strlen(buf);
    while (n && (buf[n - 1] == '\n' || buf[n - 1] == ' ')) buf[--n] = 0;
    return buf;
}

/* ---- Parameters, sent in text format except bytea's ---- */

typedef struct {
    int n;
    char **values;
    int *lengths, *formats;
} FcPgParams;

static inline __attribute__((unused)) void fastc_pg_params_free(FcPgParams *p) {
    if (!p) return;
    for (int i = 0; i < p->n; i++) free(p->values[i]);
    free(p->values);
    free(p->lengths);
    free(p->formats);
    free(p);
}

static inline __attribute__((unused)) int fastc_pg_params(int n, FcPgParams **out) {
    FcPgParams *p = calloc(1, sizeof *p);
    *out = p;
    if (!p) return 1;
    p->n = n;
    p->values = calloc((size_t)(n ? n : 1), sizeof *p->values);
    p->lengths = calloc((size_t)(n ? n : 1), sizeof *p->lengths);
    p->formats = calloc((size_t)(n ? n : 1), sizeof *p->formats);
    return p->values && p->lengths && p->formats ? 0 : 1;
}

static inline int fastc_pg_put(FcPgParams *p, int i, const void *bytes, size_t len, int format) {
    if (i < 0 || i >= p->n) return 1;
    char *v = malloc(len + 1);
    if (!v) return 1;
    memcpy(v, bytes, len);
    v[len] = 0;
    free(p->values[i]);
    p->values[i] = v;
    p->lengths[i] = (int)len;
    p->formats[i] = format;
    return 0;
}

/* Text, sent in text format, which libpq ends at the first NUL whatever
 * its length says, and which PostgreSQL's text can't hold: 2 for text
 * with a NUL byte, rather than bind a shorter value. */
static inline __attribute__((unused)) int fastc_pg_param_text(FcPgParams *p, int i, const uint8_t *bytes, size_t len) {
    if (len && memchr(bytes, 0, len)) return 2;
    return fastc_pg_put(p, i, bytes, len, 0);
}

/* bytea, sent as its raw bytes in binary format. */
static inline __attribute__((unused)) int fastc_pg_param_bytes(FcPgParams *p, int i, const uint8_t *bytes, size_t len) {
    return fastc_pg_put(p, i, bytes, len, 1);
}

static inline __attribute__((unused)) int fastc_pg_param_int(FcPgParams *p, int i, int64_t v) {
    char buf[24];
    int n = snprintf(buf, sizeof buf, "%lld", (long long)v);
    return fastc_pg_put(p, i, buf, (size_t)n, 0);
}

/* As PostgreSQL reads a float: the shortest text that reads back the
 * same, and `Infinity`; NaN was refused before (std.sql's Range). */
static inline __attribute__((unused)) int fastc_pg_param_float(FcPgParams *p, int i, double v) {
    char buf[40];
    int n;
    if (isinf(v)) n = snprintf(buf, sizeof buf, "%s", v > 0 ? "Infinity" : "-Infinity");
    else {
        n = snprintf(buf, sizeof buf, "%.15g", v);
        if (strtod(buf, NULL) != v) n = snprintf(buf, sizeof buf, "%.17g", v);
    }
    return fastc_pg_put(p, i, buf, (size_t)n, 0);
}

/* ---- Results: a statement's rows, read one at a time ---- */

typedef struct {
    PGresult *res;
    int row, rows;
} FcPgResult;

static inline __attribute__((unused)) void fastc_pg_result_free(FcPgResult *r) {
    if (!r) return;
    PQclear(r->res);
    free(r);
}

static inline int fastc_pg_wrap(PGresult *res, FcPgResult **out) {
    *out = NULL;
    if (!res) return -1;
    FcPgResult *r = calloc(1, sizeof *r);
    if (!r) {
        PQclear(res);
        return -1;
    }
    r->res = res;
    r->row = -1;
    r->rows = PQntuples(res);
    *out = r;
    return (int)PQresultStatus(res);
}

/* Runs `text`, which may hold several statements, without parameters.
 * Gives libpq's result status, and the result before its first row; -1
 * when there was no result at all (the connection is gone or out of
 * memory: fastc_pg_conn_error says). */
static inline int fastc_pg_after(PGconn *c, int status, FcPgResult *r);
static inline int fastc_pg_in_block(PGconn *c);

/* Whether `text` holds a statement that begins, ends or splits a
 * transaction: BEGIN, START, COMMIT, END, ROLLBACK, ABORT, SAVEPOINT,
 * RELEASE or PREPARE TRANSACTION, first in any of its statements. The
 * text is split at semicolons outside quotes ('…', E'…', "…" and
 * $tag$…$tag$) and comments (-- and nested slash-star), as PostgreSQL
 * reads it. */
static inline int fastc_pg_controls_transaction(const char *t) {
    int start = 1;
    const char *p = t;
    while (*p) {
        if (*p == '-' && p[1] == '-') {
            while (*p && *p != '\n') p++;
            continue;
        }
        if (*p == '/' && p[1] == '*') {
            int depth = 0;
            do {
                if (*p == '/' && p[1] == '*') { depth++; p += 2; }
                else if (*p == '*' && p[1] == '/') { depth--; p += 2; }
                else p++;
            } while (*p && depth > 0);
            continue;
        }
        if (*p == ' ' || *p == '\t' || *p == '\r' || *p == '\n' || *p == '(') {
            p++;
            continue;
        }
        if (*p == ';') {
            start = 1;
            p++;
            continue;
        }
        if (start) {
            static const char *const words[] = {"BEGIN", "START", "COMMIT", "END", "ROLLBACK", "ABORT", "SAVEPOINT", "RELEASE", "PREPARE", NULL};
            size_t n = 0;
            while ((p[n] >= 'A' && p[n] <= 'Z') || (p[n] >= 'a' && p[n] <= 'z') || p[n] == '_') n++;
            for (int i = 0; words[i]; i++) {
                if (strlen(words[i]) != n || strncasecmp(p, words[i], n) != 0) continue;
                if (i < 8) return 1;
                /* PREPARE TRANSACTION, not PREPARE name AS … */
                const char *q = p + n;
                while (*q == ' ' || *q == '\t' || *q == '\r' || *q == '\n') q++;
                if (strncasecmp(q, "TRANSACTION", 11) == 0) return 1;
            }
            start = 0;
        }
        if (*p == '\'' || *p == '"') {
            char quote = *p;
            int escapes = quote == '\'' && p > t && (p[-1] == 'E' || p[-1] == 'e');
            for (p++; *p; p++) {
                if (escapes && *p == '\\' && p[1]) { p++; continue; }
                if (*p == quote) {
                    if (p[1] == quote) { p++; continue; }
                    break;
                }
            }
            if (*p) p++;
            continue;
        }
        if (*p == '$') {
            const char *q = p + 1;
            while ((*q >= 'A' && *q <= 'Z') || (*q >= 'a' && *q <= 'z') || (*q >= '0' && *q <= '9') || *q == '_') q++;
            if (*q == '$' && !(p[1] >= '0' && p[1] <= '9')) {
                size_t len = (size_t)(q - p + 1);
                const char *end;
                for (end = q + 1; *end && strncmp(end, p, len) != 0; end++) {}
                p = *end ? end + len : end;
                continue;
            }
        }
        p++;
    }
    return 0;
}

/* -3 without running it: inside a `transaction` block, SQL that would
 * begin, end or split its transaction. */
static inline __attribute__((unused)) int fastc_pg_exec(PGconn *c, const char *text, FcPgResult **out) {
    *out = NULL;
    if (fastc_pg_foreign(c)) return -1;
    if (fastc_pg_in_block(c) && fastc_pg_controls_transaction(text)) return -3;
    int status = fastc_pg_wrap(PQexec(c, text), out);
    return fastc_pg_after(c, status, *out);
}

/* Runs one statement with its parameters, as fastc_pg_exec answers. */
static inline __attribute__((unused)) int fastc_pg_run(PGconn *c, const char *text, FcPgParams *p, FcPgResult **out) {
    *out = NULL;
    if (fastc_pg_foreign(c)) return -1;
    if (fastc_pg_in_block(c) && fastc_pg_controls_transaction(text)) return -3;
    int status = fastc_pg_wrap(PQexecParams(c, text, p->n, NULL, (const char *const *)p->values, p->lengths, p->formats, 0), out);
    return fastc_pg_after(c, status, *out);
}

static inline __attribute__((unused)) int fastc_pg_ok(int status) {
    return status == PGRES_COMMAND_OK || status == PGRES_TUPLES_OK || status == PGRES_EMPTY_QUERY;
}

/* A failed result's SQLSTATE and primary message. The detail, which can
 * show a row's values, is never read (section 8). */
static inline __attribute__((unused)) const char *fastc_pg_sqlstate(FcPgResult *r) {
    const char *s = r ? PQresultErrorField(r->res, PG_DIAG_SQLSTATE) : NULL;
    return s ? s : "";
}

static inline __attribute__((unused)) const char *fastc_pg_message(FcPgResult *r) {
    const char *s = r ? PQresultErrorField(r->res, PG_DIAG_MESSAGE_PRIMARY) : NULL;
    return s ? s : (r ? PQresultErrorMessage(r->res) : "");
}

/* Moves to the next row: 1 when there is one. */
static inline __attribute__((unused)) int fastc_pg_next(FcPgResult *r) {
    if (r->row + 1 >= r->rows) return 0;
    r->row++;
    return 1;
}

static inline __attribute__((unused)) int fastc_pg_changed(FcPgResult *r) {
    const char *n = PQcmdTuples(r->res);
    return n && *n ? atoi(n) : 0;
}

static inline __attribute__((unused)) int fastc_pg_columns(FcPgResult *r) { return PQnfields(r->res); }

static inline __attribute__((unused)) const char *fastc_pg_column_name(FcPgResult *r, int c) {
    const char *n = PQfname(r->res, c);
    return n ? n : "";
}

static inline __attribute__((unused)) int fastc_pg_column_type(FcPgResult *r, int c) { return (int)PQftype(r->res, c); }

static inline __attribute__((unused)) int fastc_pg_null(FcPgResult *r, int c) { return PQgetisnull(r->res, r->row, c); }

static inline __attribute__((unused)) const char *fastc_pg_value(FcPgResult *r, int c) { return PQgetvalue(r->res, r->row, c); }

static inline __attribute__((unused)) int fastc_pg_value_length(FcPgResult *r, int c) { return PQgetlength(r->res, r->row, c); }

static inline __attribute__((unused)) void fastc_pg_value_copy(FcPgResult *r, int c, uint8_t *buf, size_t len) {
    memcpy(buf, PQgetvalue(r->res, r->row, c), len);
}

/* Whether an integer column's text is an int64. */
static inline __attribute__((unused)) int fastc_pg_int_ok(FcPgResult *r, int c) {
    const char *s = PQgetvalue(r->res, r->row, c);
    char *end;
    errno = 0;
    (void)strtoll(s, &end, 10);
    return *s && !*end && errno == 0;
}

static inline __attribute__((unused)) int64_t fastc_pg_int(FcPgResult *r, int c) {
    return (int64_t)strtoll(PQgetvalue(r->res, r->row, c), NULL, 10);
}

static inline __attribute__((unused)) double fastc_pg_float(FcPgResult *r, int c) {
    const char *s = PQgetvalue(r->res, r->row, c);
    if (strcmp(s, "Infinity") == 0) return INFINITY;
    if (strcmp(s, "-Infinity") == 0) return -INFINITY;
    if (strcmp(s, "NaN") == 0) return NAN;
    return strtod(s, NULL);
}

/* A bytea column, in text format `\x` and two hex digits a byte: its
 * length in bytes, or -1 when it isn't that form. */
static inline __attribute__((unused)) int fastc_pg_bytes_length(FcPgResult *r, int c) {
    const char *s = PQgetvalue(r->res, r->row, c);
    size_t n = strlen(s);
    if (n < 2 || s[0] != '\\' || s[1] != 'x' || n % 2) return -1;
    return (int)((n - 2) / 2);
}

static inline int fastc_pg_hex(char ch) {
    if (ch >= '0' && ch <= '9') return ch - '0';
    if (ch >= 'a' && ch <= 'f') return ch - 'a' + 10;
    if (ch >= 'A' && ch <= 'F') return ch - 'A' + 10;
    return -1;
}

static inline __attribute__((unused)) int fastc_pg_bytes_copy(FcPgResult *r, int c, uint8_t *buf, size_t len) {
    const char *s = PQgetvalue(r->res, r->row, c) + 2;
    for (size_t i = 0; i < len; i++) {
        int hi = fastc_pg_hex(s[2 * i]), lo = fastc_pg_hex(s[2 * i + 1]);
        if (hi < 0 || lo < 0) return 1;
        buf[i] = (uint8_t)(hi * 16 + lo);
    }
    return 0;
}

/* Whether the columns are exactly a record's fields (`names`, each ended
 * by a newline), as std.sqlite's fastc_sqlite_shape answers: 0 when they
 * are, else 4 × the place and the kind: 1 a field without a column, 2 a
 * field naming two columns, 3 a column without a field. */
static inline __attribute__((unused)) int fastc_pg_shape(FcPgResult *r, const char *names) {
    int columns = PQnfields(r->res);
    int field = 0;
    for (const char *p = names; *p; field++) {
        size_t n = strcspn(p, "\n");
        int found = 0;
        for (int c = 0; c < columns; c++) {
            const char *name = PQfname(r->res, c);
            if (strlen(name) == n && strncmp(name, p, n) == 0) found++;
        }
        if (found == 0) return field * 4 + 1;
        if (found > 1) return field * 4 + 2;
        p += n + (p[n] == '\n');
    }
    for (int c = 0; c < columns; c++) {
        const char *name = PQfname(r->res, c);
        int found = 0;
        for (const char *p = names; *p;) {
            size_t n = strcspn(p, "\n");
            if (strlen(name) == n && strncmp(name, p, n) == 0) found = 1;
            p += n + (p[n] == '\n');
        }
        if (!found) return c * 4 + 3;
    }
    return 0;
}

/* The column named `name`, looked for first at `guess`. */
static inline __attribute__((unused)) int fastc_pg_column_index(FcPgResult *r, const char *name, int guess) {
    int columns = PQnfields(r->res);
    if (guess >= 0 && guess < columns && strcmp(PQfname(r->res, guess), name) == 0) return guess;
    for (int c = 0; c < columns; c++)
        if (strcmp(PQfname(r->res, c), name) == 0) return c;
    return 0;
}

/* ---- Transaction blocks (ADR 0083 section 8, ADR 0084 section 7) ----
 * `transaction db as tx { … }` begins with fastc_pg_tx_begin, which gives
 * the block an owner token and a guard. `tx` is the connection's Db with
 * that token; while a block is open, a statement through any other handle
 * fails with InTransaction (fastc_pg_tx_check). The block ends with
 * fastc_pg_tx_commit, or, on any other way out, the guard's drop rolls
 * back. A block opened inside another, on its handle, is a savepoint.
 * The statements are the engine's (crates/data/src/postgres.rs,
 * `transaction` and `savepoint`; crates/data/tests/engines.rs checks this
 * file runs exactly those). */
typedef struct {
    PGconn *conn;
    int depth, open;
} FcPgGuard;

/* A statement's outcome inside a block. A failure aborts the block from
 * then on, as PostgreSQL does, remembering the first message. SQL the
 * program wrote itself in `exec` that ended the block's transaction
 * (COMMIT, ROLLBACK) leaves the connection outside one: the block is
 * aborted, so it ends with TransactionAborted instead of reporting what
 * the server no longer holds. */
static inline void fastc_pg_tx_fail(FcPgState *s, const char *message) {
    if (!s || s->depth == 0 || s->aborted) return;
    s->aborted = s->depth;
    free(s->first);
    s->first = strdup(message ? message : "");
}

/* A data exception's message (SQLSTATE class 22) as an error shows it:
 * each quoted part, which may be a bound value, blanked to "…", and the
 * bytes after `: 0x` left out, as without_values in postgres.fc does
 * (ADR 0084 section 8). NULL when memory ran out. */
static inline char *fastc_pg_without_values(const char *m) {
    const char *cut = strstr(m, ": 0x");
    size_t n = cut ? (size_t)(cut - m) : strlen(m);
    /* An opening quote becomes 5 bytes ("…" is 3), anything else 1 or 0. */
    if (n > (SIZE_MAX - 1) / 5) return NULL;
    char *out = malloc(n * 5 + 1);
    if (!out) return NULL;
    size_t o = 0;
    int quoted = 0;
    for (size_t i = 0; i < n; i++) {
        if (m[i] == '"') {
            if (!quoted) {
                memcpy(out + o, "\"\xe2\x80\xa6\"", 5);
                o += 5;
            }
            quoted = !quoted;
        } else if (!quoted) {
            out[o++] = m[i];
        }
    }
    out[o] = 0;
    return out;
}

static inline int fastc_pg_in_block(PGconn *c) {
    FcPgState *s = fastc_pg_state(c, 0);
    return s && s->depth > 0;
}

static inline int fastc_pg_after(PGconn *c, int status, FcPgResult *r) {
    FcPgState *s = fastc_pg_state(c, 0);
    if (!s || s->depth == 0) return status;
    if (status != PGRES_COMMAND_OK && status != PGRES_TUPLES_OK && status != PGRES_EMPTY_QUERY) {
        const char *m = r ? PQresultErrorField(r->res, PG_DIAG_MESSAGE_PRIMARY) : NULL;
        const char *state = r ? PQresultErrorField(r->res, PG_DIAG_SQLSTATE) : NULL;
        if (m && state && strncmp(state, "22", 2) == 0) {
            char *blank = fastc_pg_without_values(m);
            fastc_pg_tx_fail(s, blank ? blank : "a data exception");
            free(blank);
        } else {
            fastc_pg_tx_fail(s, m ? m : "the connection was lost");
        }
    } else if (PQtransactionStatus(c) != PQTRANS_INTRANS) {
        fastc_pg_tx_fail(s, "the SQL ended the block's transaction: a `transaction` block begins, keeps and undoes it, not BEGIN, COMMIT or ROLLBACK");
    }
    return status;
}

/* Whether a statement may run through a handle with token `owner` (0: the
 * connection's own handle): 0 yes; 1 no, a block is open and the handle
 * isn't the innermost's; 2 no, a statement in the block already failed
 * (fastc_pg_tx_first names it); 3 no, the handle's block has ended. */
static inline __attribute__((unused)) int fastc_pg_tx_check(PGconn *c, int64_t owner) {
    FcPgState *s = fastc_pg_state(c, 0);
    int depth = s ? s->depth : 0;
    if (owner == 0) return depth == 0 ? 0 : 1;
    if (depth > 0 && s->owners[depth - 1] == owner) return s->aborted ? 2 : 0;
    for (int i = 0; i < depth; i++)
        if (s->owners[i] == owner) return 1;
    return 3;
}

/* The first failure in the open block, or what a failed COMMIT or RELEASE
 * left. */
static inline __attribute__((unused)) const char *fastc_pg_tx_first(PGconn *c) {
    FcPgState *s = fastc_pg_state(c, 0);
    return s && s->first ? s->first : "";
}

/* Runs one of the block's own statements; 0 when it succeeded. */
static inline int fastc_pg_internal(PGconn *c, const char *sql, PGresult **keep) {
    PGresult *res = PQexec(c, sql);
    int ok = res && PQresultStatus(res) == PGRES_COMMAND_OK;
    if (keep) *keep = res;
    else PQclear(res);
    return ok ? 0 : 1;
}

static const char *const fastc_pg_limit_names[2] = {"lock_timeout", "statement_timeout"};

/* Forgets the enclosing values block `depth` kept. */
static inline void fastc_pg_tx_forget(FcPgState *s, int depth) {
    for (int i = 0; i < 2; i++) {
        free(s->outer_limit[depth - 1][i]);
        s->outer_limit[depth - 1][i] = NULL;
    }
}

/* Sets limit `i` to `ms` milliseconds for the rest of the innermost
 * block, which is depth `depth`: `SET LOCAL`, which ends with the
 * transaction. A nested block first keeps the enclosing value, which a
 * RELEASE would otherwise leave changed. 0 when it succeeded, else 1 with
 * the failed result in `res`. */
static inline int fastc_pg_tx_limit(FcPgState *s, int depth, int i, int ms, PGresult **res) {
    char sql[96];
    *res = NULL;
    if (depth > 1) {
        snprintf(sql, sizeof sql, "SELECT current_setting('%s')", fastc_pg_limit_names[i]);
        PGresult *r = PQexec(s->conn, sql);
        if (!r || PQresultStatus(r) != PGRES_TUPLES_OK || PQntuples(r) != 1) {
            *res = r;
            return 1;
        }
        char *keep = strdup(PQgetvalue(r, 0, 0));
        PQclear(r);
        if (!keep) return 1;
        s->outer_limit[depth - 1][i] = keep;
    }
    snprintf(sql, sizeof sql, "SET LOCAL %s = %d", fastc_pg_limit_names[i], ms);
    return fastc_pg_internal(s->conn, sql, res);
}

/* After block `depth` is released: the enclosing block's values back.
 * 0 when they are, else 1 with the failed result in `res`. */
static inline int fastc_pg_tx_restore(FcPgState *s, int depth, PGresult **res) {
    *res = NULL;
    int bad = 0;
    for (int i = 0; i < 2 && !bad; i++) {
        const char *value = s->outer_limit[depth - 1][i];
        if (!value) continue;
        const char *params[2] = {fastc_pg_limit_names[i], value};
        PGresult *r = PQexecParams(s->conn, "SELECT set_config($1, $2, true)", 2, NULL, params, NULL, NULL, 0);
        if (!r || PQresultStatus(r) != PGRES_TUPLES_OK) {
            *res = r;
            bad = 1;
        } else {
            PQclear(r);
        }
    }
    fastc_pg_tx_forget(s, depth);
    return bad;
}

/* Runs the statements that undo the innermost block, which must be depth
 * `depth`, and closes it. A ROLLBACK TO SAVEPOINT also undoes its
 * `SET LOCAL`s. */
static inline void fastc_pg_tx_undo(FcPgState *s, int depth) {
    char sql[96];
    if (depth == 1) {
        fastc_pg_internal(s->conn, "ROLLBACK", NULL);
    } else {
        snprintf(sql, sizeof sql, "ROLLBACK TO SAVEPOINT fastc_%d; RELEASE SAVEPOINT fastc_%d", depth - 1, depth - 1);
        fastc_pg_internal(s->conn, sql, NULL);
    }
    if (s->aborted >= depth) {
        s->aborted = 0;
        free(s->first);
        s->first = NULL;
    }
    fastc_pg_tx_forget(s, depth);
    s->depth = depth - 1;
}

/* The statement that begins a block of kind `kind` (tx_begin's numbers:
 * 0 `transaction`, 1 `read`, 2 `serializable`, 3 `snapshot`, 4 `read
 * serializable`). */
static inline const char *fastc_pg_begin_statement(int kind) {
    switch (kind) {
    case 1: return "BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY";
    case 2: return "BEGIN ISOLATION LEVEL SERIALIZABLE";
    case 3: return "BEGIN ISOLATION LEVEL REPEATABLE READ";
    case 4: return "BEGIN ISOLATION LEVEL SERIALIZABLE READ ONLY DEFERRABLE";
    default: return "BEGIN ISOLATION LEVEL READ COMMITTED";
    }
}

/* Opens a block of kind `kind` through a handle with token `owner`: a
 * transaction, or a savepoint inside the owner's block (which keeps the
 * transaction's isolation: PostgreSQL sets it once, at BEGIN). Gives 0
 * and the guard (fastc_pg_tx_owner then gives the new block's token); -2
 * when the handle may not (fastc_pg_tx_check says why); -3 past
 * FASTC_PG_DEPTH; -1 out of memory or without a connection; 1 when the
 * statement failed, with its result in `failed`. */
static inline __attribute__((unused)) int fastc_pg_tx_begin(PGconn *c, int kind, int lock_ms, int statement_ms, int64_t owner, FcPgGuard **guard, FcPgResult **failed) {
    *guard = NULL;
    *failed = NULL;
    if (lock_ms < 0 || lock_ms > 86400000 || statement_ms < 0 || statement_ms > 86400000) return -1;
    if (fastc_pg_tx_check(c, owner) != 0) return -2;
    FcPgState *s = fastc_pg_state(c, 1);
    if (!s || s->foreign) return -1;
    if (s->depth == FASTC_PG_DEPTH) return -3;
    FcPgGuard *g = malloc(sizeof *g);
    if (!g) return -1;
    char sql[96];
    if (s->depth == 0) snprintf(sql, sizeof sql, "%s", fastc_pg_begin_statement(kind));
    else snprintf(sql, sizeof sql, "SAVEPOINT fastc_%d", s->depth);
    PGresult *res = NULL;
    if (fastc_pg_internal(c, sql, &res) != 0) {
        free(g);
        int status = fastc_pg_wrap(res, failed);
        return status < 0 ? -1 : 1;
    }
    PQclear(res);
    s->depth++;
    s->owners[s->depth - 1] = ++s->next_owner;
    const int limits[2] = {lock_ms, statement_ms};
    for (int i = 0; i < 2; i++) {
        if (limits[i] == 0) continue;
        if (fastc_pg_tx_limit(s, s->depth, i, limits[i], &res) != 0) {
            free(g);
            fastc_pg_tx_undo(s, s->depth);
            int status = fastc_pg_wrap(res, failed);
            return status < 0 ? -1 : 1;
        }
    }
    *g = (FcPgGuard){ .conn = c, .depth = s->depth, .open = 1 };
    *guard = g;
    return 0;
}

/* Ends the guard's block, keeping its changes. A block a statement failed
 * in is undone instead: -2 (TransactionAborted, with fastc_pg_tx_first's
 * message). A COMMIT or RELEASE the server refuses gives 1 with its
 * result in `failed`; PostgreSQL has then ended a COMMIT's transaction,
 * and a RELEASE's savepoint is undone. -4 when the connection was lost
 * during COMMIT, so whether it was kept isn't known (CommitUnknown); -5
 * when it was lost during RELEASE; -1 when the guard isn't the open
 * block. */
static inline __attribute__((unused)) int fastc_pg_tx_commit(FcPgGuard *g, FcPgResult **failed) {
    *failed = NULL;
    FcPgState *s = fastc_pg_state(g->conn, 0);
    if (!g->open || !s || s->depth != g->depth) return -1;
    g->open = 0;
    if (s->aborted) {
        char *first = s->first;
        s->first = NULL;
        fastc_pg_tx_undo(s, g->depth);
        s->first = first; /* for the error; freed when it is replaced */
        return -2;
    }
    char sql[96];
    if (g->depth == 1) snprintf(sql, sizeof sql, "COMMIT");
    else snprintf(sql, sizeof sql, "RELEASE SAVEPOINT fastc_%d", g->depth - 1);
    PGresult *res = NULL;
    int bad = fastc_pg_internal(g->conn, sql, &res);
    if (g->depth == 1) {
        s->depth = 0;
        if (!res || PQstatus(g->conn) != CONNECTION_OK) {
            PQclear(res);
            return -4;
        }
        /* A COMMIT of a transaction the server had aborted answers
         * ROLLBACK, not an error. */
        if (!bad && strcmp(PQcmdStatus(res), "COMMIT") != 0) {
            PQclear(res);
            free(s->first);
            s->first = strdup("the server rolled the transaction back");
            return -2;
        }
    } else if (bad) {
        fastc_pg_tx_undo(s, g->depth);
    } else {
        s->depth = g->depth - 1;
        PQclear(res);
        res = NULL;
        if (fastc_pg_tx_restore(s, g->depth, &res) != 0) {
            /* The enclosing transaction is aborted on the server now. */
            fastc_pg_tx_fail(s, "the enclosing block's limits couldn't be put back");
            bad = 1;
        }
    }
    if (bad) {
        int status = fastc_pg_wrap(res, failed);
        return status < 0 ? -5 : 1;
    }
    PQclear(res);
    return 0;
}

/* The innermost open block's owner token (0: none). */
static inline __attribute__((unused)) int64_t fastc_pg_tx_owner(PGconn *c) {
    FcPgState *s = fastc_pg_state(c, 0);
    return s && s->depth ? s->owners[s->depth - 1] : 0;
}

/* The guard's drop: a block left any way but its end is undone. */
static inline __attribute__((unused)) void fastc_pg_tx_settle(FcPgGuard *g) {
    if (!g) return;
    FcPgState *s = fastc_pg_state(g->conn, 0);
    if (g->open && s && s->depth == g->depth) fastc_pg_tx_undo(s, g->depth);
    free(g);
}
