/* The std.sqlite shim (ADR 0045; ADR 0042, section 8): the parts of
 * SQLite's C API that can't cross fastc's boundary. The compiler pastes
 * this into the generated C of a program that imports std.sqlite, after
 * its headers. */
#include <sqlite3.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

/* sqlite3_open, without the connection's own mutex: a fastc process runs
 * one thread, so the lock SQLite would take and release around every call
 * on the connection only costs time (ADR 0045, "Measured cost per
 * query"). The flags are otherwise sqlite3_open's: read-write, created
 * when missing, and a file name, not a URI. */
static inline __attribute__((unused)) int fastc_sqlite_open(const char *path, sqlite3 **db) {
    return sqlite3_open_v2(path, db, SQLITE_OPEN_READWRITE | SQLITE_OPEN_CREATE | SQLITE_OPEN_NOMUTEX, NULL);
}

/* sqlite3_exec without a row callback. */
static inline __attribute__((unused)) int fastc_sqlite_exec(sqlite3 *db, const char *sql) {
    return sqlite3_exec(db, sql, NULL, NULL, NULL);
}

/* A transaction `transaction` has begun on db, as a value: dropping it,
 * however the function holding it ends, rolls back what is still open, so
 * a failure passed up with `?` never leaves a transaction behind. After
 * COMMIT the connection is back in autocommit and the drop does nothing.
 * It borrows the connection, which outlives it. */
static inline __attribute__((unused)) int fastc_sqlite_begun(sqlite3 *db, sqlite3 **open) {
    *open = db;
    return SQLITE_OK;
}

static inline __attribute__((unused)) void fastc_sqlite_settle(sqlite3 *db) {
    if (db && !sqlite3_get_autocommit(db)) sqlite3_exec(db, "ROLLBACK", NULL, NULL, NULL);
}

/* Prepares exactly one statement: -1 when SQL other than whitespace and
 * semicolons follows it. *stmt stays NULL for SQL with no statement. */
static inline __attribute__((unused)) int fastc_sqlite_prepare(sqlite3 *db, const char *sql, sqlite3_stmt **stmt) {
    const char *tail = NULL;
    int code = sqlite3_prepare_v2(db, sql, -1, stmt, &tail);
    if (code != SQLITE_OK || !tail) return code;
    for (; *tail; tail++) {
        if (!strchr(" \t\r\n;", *tail)) {
            sqlite3_finalize(*stmt);
            *stmt = NULL;
            return -1;
        }
    }
    return code;
}

/* Prepared statements kept per connection, so a statement run again is
 * reset and rebound instead of parsed and planned again. A statement is
 * borrowed for one call and returned by fastc_sqlite_release. The cache
 * belongs to this process and isn't locked: fastc runs one thread. */
#define FASTC_SQLITE_CACHE 64

typedef struct {
    char *sql;
    sqlite3_stmt *stmt;
    uint64_t used; /* when last borrowed, for eviction */
    int busy;      /* borrowed now: never evicted */
} FcSqlEntry;

typedef struct FcSqlCache {
    sqlite3 *db;
    uint64_t clock;
    int cursors; /* `rows` loops reading this connection now */
    FcSqlEntry entries[FASTC_SQLITE_CACHE];
    struct FcSqlCache *next;
} FcSqlCache;

static FcSqlCache *fastc_sqlite_caches;

static inline __attribute__((unused)) FcSqlCache *fastc_sqlite_cache(sqlite3 *db, int create) {
    for (FcSqlCache *c = fastc_sqlite_caches; c; c = c->next)
        if (c->db == db) return c;
    if (!create) return NULL;
    FcSqlCache *c = calloc(1, sizeof *c);
    if (!c) return NULL;
    c->db = db;
    c->next = fastc_sqlite_caches;
    fastc_sqlite_caches = c;
    return c;
}

/* Like fastc_sqlite_prepare, from the cache when the same SQL was
 * prepared before on this connection. Without memory for the cache the
 * statement is still prepared, and finalized on release. */
static inline __attribute__((unused)) int fastc_sqlite_prepare_cached(sqlite3 *db, const char *sql, sqlite3_stmt **stmt) {
    FcSqlCache *c = fastc_sqlite_cache(db, 1);
    if (c) {
        for (int i = 0; i < FASTC_SQLITE_CACHE; i++) {
            FcSqlEntry *e = &c->entries[i];
            if (e->stmt && !e->busy && strcmp(e->sql, sql) == 0) {
                e->busy = 1;
                e->used = ++c->clock;
                *stmt = e->stmt;
                return SQLITE_OK;
            }
        }
    }
    int code = fastc_sqlite_prepare(db, sql, stmt);
    if (code != SQLITE_OK || !*stmt || !c) return code;
    /* An empty slot, or else the least recently borrowed idle one. */
    FcSqlEntry *slot = NULL;
    for (int i = 0; i < FASTC_SQLITE_CACHE; i++) {
        FcSqlEntry *e = &c->entries[i];
        if (!e->stmt) { slot = e; break; }
        if (!e->busy && (!slot || e->used < slot->used)) slot = e;
    }
    char *copy = slot ? strdup(sql) : NULL;
    if (!copy) return code;
    if (slot->stmt) {
        sqlite3_finalize(slot->stmt);
        free(slot->sql);
    }
    *slot = (FcSqlEntry){ .sql = copy, .stmt = *stmt, .used = ++c->clock, .busy = 1 };
    return code;
}

/* Gives a borrowed statement back: reset, which also ends its read of
 * the database. A statement the cache doesn't hold is finalized. */
static inline __attribute__((unused)) void fastc_sqlite_release(sqlite3_stmt *stmt) {
    FcSqlCache *c = fastc_sqlite_cache(sqlite3_db_handle(stmt), 0);
    for (int i = 0; c && i < FASTC_SQLITE_CACHE; i++) {
        if (c->entries[i].stmt == stmt) {
            sqlite3_reset(stmt);
            c->entries[i].busy = 0;
            return;
        }
    }
    sqlite3_finalize(stmt);
}

/* Closes a connection after finalizing what its cache holds; otherwise
 * sqlite3_close_v2 would leave it open until they were. */
static inline __attribute__((unused)) void fastc_sqlite_close(sqlite3 *db) {
    for (FcSqlCache **at = &fastc_sqlite_caches; *at; at = &(*at)->next) {
        FcSqlCache *c = *at;
        if (c->db != db) continue;
        for (int i = 0; i < FASTC_SQLITE_CACHE; i++) {
            if (c->entries[i].stmt) {
                sqlite3_finalize(c->entries[i].stmt);
                free(c->entries[i].sql);
            }
        }
        *at = c->next;
        free(c);
        break;
    }
    sqlite3_close_v2(db);
}

/* Text and blobs are copied by SQLite (SQLITE_TRANSIENT), so the fastc
 * buffer is only borrowed for the call. */
static inline __attribute__((unused)) int fastc_sqlite_bind_text(sqlite3_stmt *stmt, int i, const void *p, size_t n) {
    return sqlite3_bind_text64(stmt, i, n ? p : "", n, SQLITE_TRANSIENT, SQLITE_UTF8);
}

static inline __attribute__((unused)) int fastc_sqlite_bind_blob(sqlite3_stmt *stmt, int i, const void *p, size_t n) {
    return sqlite3_bind_blob64(stmt, i, n ? p : "", n, SQLITE_TRANSIENT);
}

/* sqlite3_int64 is long long, which fastc's boundary doesn't name. */
static inline __attribute__((unused)) int fastc_sqlite_bind_int(sqlite3_stmt *stmt, int i, int64_t v) {
    return sqlite3_bind_int64(stmt, i, (sqlite3_int64)v);
}

static inline __attribute__((unused)) int64_t fastc_sqlite_column_int(sqlite3_stmt *stmt, int col) {
    return (int64_t)sqlite3_column_int64(stmt, col);
}

static inline __attribute__((unused)) int64_t fastc_sqlite_last_id(sqlite3 *db) {
    return (int64_t)sqlite3_last_insert_rowid(db);
}

/* Copies a text or blob column's exact bytes, NULs included, into a
 * buffer the caller sized from sqlite3_column_bytes. */
static inline __attribute__((unused)) void fastc_sqlite_column_copy(sqlite3_stmt *stmt, int col, void *p, size_t n) {
    const void *src = sqlite3_column_type(stmt, col) == SQLITE_BLOB
        ? sqlite3_column_blob(stmt, col) : (const void *)sqlite3_column_text(stmt, col);
    size_t have = (size_t)sqlite3_column_bytes(stmt, col);
    if (src && n) memcpy(p, src, n < have ? n : have);
}

/* Checks the result's columns against a record's field names, given as
 * one buffer with a '\n' after each name (ADR 0083 section 6: columns
 * map to fields by name, exactly). 0 when they match; otherwise
 * 4 * index + kind: kind 1, field `index` has no column; 2, field `index`
 * names two columns; 3, column `index` has no field. Done once per
 * statement, before any row is read. */
static inline __attribute__((unused)) int fastc_sqlite_shape(sqlite3_stmt *stmt, const char *names) {
    const char *all = names;
    size_t n = strlen(names);
    int count = sqlite3_column_count(stmt);
    int field = 0;
    for (size_t at = 0; at < n; field++) {
        const char *end = memchr(all + at, '\n', n - at);
        size_t len = end ? (size_t)(end - (all + at)) : n - at;
        int found = 0;
        for (int i = 0; i < count; i++) {
            const char *c = sqlite3_column_name(stmt, i);
            if (c && strlen(c) == len && memcmp(c, all + at, len) == 0) found++;
        }
        if (found == 0) return 4 * field + 1;
        if (found > 1) return 4 * field + 2;
        at += len + 1;
    }
    for (int i = 0; i < count; i++) {
        const char *c = sqlite3_column_name(stmt, i);
        size_t len = c ? strlen(c) : 0;
        int known = 0;
        for (size_t at = 0; at < n && !known;) {
            const char *end = memchr(all + at, '\n', n - at);
            size_t flen = end ? (size_t)(end - (all + at)) : n - at;
            known = c && flen == len && memcmp(c, all + at, len) == 0;
            at += flen + 1;
        }
        if (!known) return 4 * i + 3;
    }
    return 0;
}

/* The column named `name`, which the shape check has proven is exactly
 * one: column `guess` (the field's position) first, since a query
 * usually lists its columns in the record's order. */
static inline __attribute__((unused)) int fastc_sqlite_column_index(sqlite3_stmt *stmt, const char *name, int guess) {
    size_t n = strlen(name);
    const char *c = sqlite3_column_name(stmt, guess);
    if (c && strlen(c) == n && memcmp(c, name, n) == 0) return guess;
    int count = sqlite3_column_count(stmt);
    for (int i = 0; i < count; i++) {
        c = sqlite3_column_name(stmt, i);
        if (c && strlen(c) == n && memcmp(c, name, n) == 0) return i;
    }
    return guess;
}

/* A `rows` loop reading the connection: counted until the guard is
 * dropped, which happens on every exit from the loop. */
static inline __attribute__((unused)) int fastc_sqlite_cursor_begin(sqlite3 *db, sqlite3 **open) {
    FcSqlCache *c = fastc_sqlite_cache(db, 1);
    if (!c) return SQLITE_NOMEM;
    c->cursors++;
    *open = db;
    return SQLITE_OK;
}

static inline __attribute__((unused)) void fastc_sqlite_cursor_end(sqlite3 *db) {
    FcSqlCache *c = fastc_sqlite_cache(db, 0);
    if (c && c->cursors > 0) c->cursors--;
}

/* How many `rows` loops are reading the connection. */
static inline __attribute__((unused)) int fastc_sqlite_cursors(sqlite3 *db) {
    FcSqlCache *c = fastc_sqlite_cache(db, 0);
    return c ? c->cursors : 0;
}

/* Each database's run-time facts (ADR 0083 sections 2, 7 and 12): the
 * compiler writes `fastc_databases` and `fastc_database_total` after this
 * shim, from fastc.toml and the program's statements, and std.sqlite's
 * `open`, `migrate` and `require_schema` read them through these. */
struct fastc_migration {
    int64_t version;
    const char *name, *sha256, *text;
};
struct fastc_database {
    const char *name;
    int minimum, exclusive, migrations;
    const struct fastc_migration *migration;
    const char *fingerprint, *fingerprint_sql;
};
extern const struct fastc_database fastc_databases[];
extern const int fastc_database_total;

/* The database named `name`; "" is the only one, when there is one; -1
 * for none. */
static inline __attribute__((unused)) int fastc_database_index(const char *name) {
    if (!*name) return fastc_database_total == 1 ? 0 : -1;
    for (int i = 0; i < fastc_database_total; i++)
        if (strcmp(fastc_databases[i].name, name) == 0) return i;
    return -1;
}
static inline __attribute__((unused)) const char *fastc_database_name(int i) { return fastc_databases[i].name; }
static inline __attribute__((unused)) int fastc_database_minimum(int i) { return fastc_databases[i].minimum; }
static inline __attribute__((unused)) int fastc_database_exclusive(int i) { return fastc_databases[i].exclusive; }
static inline __attribute__((unused)) int fastc_database_migrations(int i) { return fastc_databases[i].migrations; }
static inline __attribute__((unused)) int64_t fastc_database_migration_version(int i, int k) { return fastc_databases[i].migration[k].version; }
static inline __attribute__((unused)) const char *fastc_database_migration_name(int i, int k) { return fastc_databases[i].migration[k].name; }
static inline __attribute__((unused)) const char *fastc_database_migration_sha256(int i, int k) { return fastc_databases[i].migration[k].sha256; }
static inline __attribute__((unused)) const char *fastc_database_migration_text(int i, int k) { return fastc_databases[i].migration[k].text; }
static inline __attribute__((unused)) const char *fastc_database_fingerprint(int i) { return fastc_databases[i].fingerprint; }
static inline __attribute__((unused)) const char *fastc_database_fingerprint_sql(int i) { return fastc_databases[i].fingerprint_sql; }
