/* std.postgres's shim (ADR 0084 PG1): connecting through libpq with the
 * policy of section 8, and a statement's result read one row at a time in
 * text format. std.sql's shim, pasted before this one, holds the
 * program's database table. */
#include <errno.h>
#include <libpq-fe.h>
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* Why the last connect was refused before libpq was asked, or "". Never
 * holds the URL or any part of it: it may hold a password. */
static char fastc_pg_refusal_text[256];

static inline __attribute__((unused)) const char *fastc_pg_refusal(void) { return fastc_pg_refusal_text; }

static inline void fastc_pg_refuse(const char *why) {
    snprintf(fastc_pg_refusal_text, sizeof fastc_pg_refusal_text, "%s", why);
}

/* Whether every host the URL names is this machine: a Unix socket
 * directory, `localhost` or a loopback address. No host is libpq's
 * default, a Unix socket. */
static inline int fastc_pg_local(const char *host, const char *hostaddr) {
    if (hostaddr && *hostaddr) {
        const char *p = hostaddr;
        while (*p) {
            size_t n = strcspn(p, ",");
            if (!((n == 9 && strncmp(p, "127.0.0.1", 9) == 0) || (n == 3 && strncmp(p, "::1", 3) == 0))) return 0;
            p += n + (p[n] == ',');
        }
    }
    if (!host || !*host) return 1;
    const char *p = host;
    while (*p) {
        size_t n = strcspn(p, ",");
        int local = (n > 0 && (p[0] == '/' || p[0] == '@')) || (n == 9 && strncmp(p, "localhost", 9) == 0)
            || (n == 9 && strncmp(p, "127.0.0.1", 9) == 0) || (n == 3 && strncmp(p, "::1", 3) == 0);
        if (!local) return 0;
        p += n + (p[n] == ',');
    }
    return 1;
}

static void fastc_pg_notice(void *arg, const char *message) {
    (void)arg;
    (void)message;
}

/* Whether any host the URL names is a Unix socket, which libpq never
 * uses TLS on, whatever sslmode says: no host (libpq's default socket),
 * or a directory. */
static inline int fastc_pg_socket(const char *host, const char *hostaddr) {
    if (hostaddr && *hostaddr) return 0;
    if (!host || !*host) return 1;
    for (const char *p = host; *p;) {
        size_t n = strcspn(p, ",");
        if (n == 0 || p[0] == '/' || p[0] == '@') return 1;
        p += n + (p[n] == ',');
    }
    return 0;
}

/* Connects to `url` (a URL or libpq's key=value text) by section 8's
 * policy: TLS `verify-full` unless `insecure_local` says this machine is
 * reached without it; SCRAM-SHA-256 only, so `password` and `md5` are
 * refused, and with `insecure_local` also no authentication at all (a
 * Unix socket's peer or trust); channel binding when the server offers it
 * over TLS. Gives 0 and the connection, 1 when the policy refused it
 * (fastc_pg_refusal says why), or 2 with a connection whose error libpq
 * reports. */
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
    const char *host = NULL, *hostaddr = NULL, *sslmode = NULL, *auth = NULL, *binding = NULL;
    int count = 0;
    for (PQconninfoOption *o = opts; o->keyword; o++) {
        if (!o->val) continue;
        count++;
        if (strcmp(o->keyword, "host") == 0) host = o->val;
        else if (strcmp(o->keyword, "hostaddr") == 0) hostaddr = o->val;
        else if (strcmp(o->keyword, "sslmode") == 0) sslmode = o->val;
        else if (strcmp(o->keyword, "require_auth") == 0) auth = o->val;
        else if (strcmp(o->keyword, "channel_binding") == 0) binding = o->val;
    }
    int local = fastc_pg_local(host, hostaddr);
    int refused = 1;
    if (insecure_local && !local) {
        fastc_pg_refuse("`insecure_local` is for a Unix socket or localhost; this URL names another host, which is reached with sslmode=verify-full");
    } else if (!insecure_local && fastc_pg_socket(host, hostaddr)) {
        fastc_pg_refuse("a Unix socket has no TLS: pass `insecure_local: true` to connect through one, or name a host to reach with sslmode=verify-full");
    } else if (!insecure_local && sslmode && strcmp(sslmode, "verify-full") != 0) {
        char why[200];
        snprintf(why, sizeof why, "sslmode=%.20s doesn't verify the server: write sslmode=verify-full, or leave it out", sslmode);
        fastc_pg_refuse(why);
    } else if (auth && strcmp(auth, "scram-sha-256") != 0) {
        fastc_pg_refuse("require_auth is set by connect: SCRAM-SHA-256 only, so `password` and `md5` are refused; leave require_auth out");
    } else if (binding && strcmp(binding, "disable") == 0) {
        fastc_pg_refuse("channel_binding=disable is refused: leave channel_binding out, and the server's SCRAM-SHA-256-PLUS binds the login to its TLS");
    } else {
        refused = 0;
    }
    if (refused) {
        PQconninfoFree(opts);
        return 1;
    }
    const char **keys = calloc((size_t)count + 4, sizeof *keys);
    const char **vals = calloc((size_t)count + 4, sizeof *vals);
    if (!keys || !vals) {
        free(keys);
        free(vals);
        PQconninfoFree(opts);
        fastc_pg_refuse("out of memory");
        return 1;
    }
    int n = 0;
    for (PQconninfoOption *o = opts; o->keyword; o++) {
        if (!o->val) continue;
        if (strcmp(o->keyword, "sslmode") == 0 || strcmp(o->keyword, "require_auth") == 0 || strcmp(o->keyword, "client_encoding") == 0) continue;
        keys[n] = o->keyword;
        vals[n++] = o->val;
    }
    /* Set explicitly, so PGSSLMODE and PGREQUIREAUTH can't weaken them. */
    if (!insecure_local) {
        keys[n] = "sslmode";
        vals[n++] = "verify-full";
    } else if (sslmode) {
        keys[n] = "sslmode";
        vals[n++] = sslmode;
    }
    keys[n] = "require_auth";
    vals[n++] = insecure_local ? "scram-sha-256,none" : "scram-sha-256";
    keys[n] = "client_encoding";
    vals[n++] = "UTF8";
    keys[n] = NULL;
    vals[n] = NULL;
    *out = PQconnectdbParams(keys, vals, 0);
    free(keys);
    free(vals);
    PQconninfoFree(opts);
    if (!*out) {
        fastc_pg_refuse("out of memory");
        return 1;
    }
    if (PQstatus(*out) != CONNECTION_OK) return 2;
    /* A server's NOTICE and WARNING messages aren't printed: the program
     * didn't write them, and they can quote a statement's values. */
    PQsetNoticeProcessor(*out, fastc_pg_notice, NULL);
    return 0;
}

static inline __attribute__((unused)) void fastc_pg_close(PGconn *c) {
    if (c) PQfinish(c);
}

/* libpq's last message on the connection, its trailing newline removed. */
static inline __attribute__((unused)) const char *fastc_pg_conn_error(PGconn *c) {
    static char buf[512];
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

static inline __attribute__((unused)) int fastc_pg_param_text(FcPgParams *p, int i, const uint8_t *bytes, size_t len) {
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
static inline __attribute__((unused)) int fastc_pg_exec(PGconn *c, const char *text, FcPgResult **out) {
    return fastc_pg_wrap(PQexec(c, text), out);
}

/* Runs one statement with its parameters, as fastc_pg_exec answers. */
static inline __attribute__((unused)) int fastc_pg_run(PGconn *c, const char *text, FcPgParams *p, FcPgResult **out) {
    return fastc_pg_wrap(PQexecParams(c, text, p->n, NULL, (const char *const *)p->values, p->lengths, p->formats, 0), out);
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
