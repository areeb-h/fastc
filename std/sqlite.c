/* The std.sqlite shim (ADR 0045; ADR 0042, section 8): the parts of
 * SQLite's C API that can't cross fastc's boundary. The compiler pastes
 * this into the generated C of a program that imports std.sqlite, after
 * its headers. */
#include <sqlite3.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

static inline int fastc_sqlite_foreign(sqlite3 *db);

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
    if (db && !fastc_sqlite_foreign(db) && !sqlite3_get_autocommit(db)) sqlite3_exec(db, "ROLLBACK", NULL, NULL, NULL);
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
/* Transaction blocks nested in one another on a connection, at most. */
#define FASTC_SQLITE_DEPTH 64

typedef struct {
    char *sql;
    sqlite3_stmt *stmt;
    uint64_t used; /* when last borrowed, for eviction */
    int busy;      /* borrowed now: never evicted */
} FcSqlEntry;

typedef struct FcSqlCache {
    sqlite3 *db;
    /* The process using it, and whether what it had open is another's. */
    pid_t pid;
    int foreign;
    uint64_t clock;
    int cursors; /* `rows` loops reading this connection now */
    /* Transaction blocks (ADR 0083 section 8): how many are open, the
     * owner token of each, the next token to give, the depth a statement
     * first failed at (0: none) and its message, the depth that turned
     * `query_only` on (0: none), whether the authorizer refused a
     * statement, and whether the block's own statements are running. */
    int depth, aborted, read_at, denied, internal;
    int64_t owners[FASTC_SQLITE_DEPTH];
    int64_t next_owner;
    char *first;
    /* The busy timeout set now, in milliseconds, and for each block that
     * set its own (`lock_timeout`, ADR 0084 PG3c) the one before it, put
     * back when the block ends. */
    int busy_ms;
    int outer_busy[FASTC_SQLITE_DEPTH];
    unsigned char sets_busy[FASTC_SQLITE_DEPTH];
    FcSqlEntry entries[FASTC_SQLITE_CACHE];
    struct FcSqlCache *next;
} FcSqlCache;

static FcSqlCache *fastc_sqlite_caches;

/* Whether an idle connection still holds a lock on one of its files, or
 * keeps the one it takes next (`PRAGMA locking_mode = EXCLUSIVE`). What
 * can't be told counts as held. */
static inline int fastc_sqlite_keeps_locks(sqlite3 *db) {
    sqlite3_stmt *list = NULL;
    if (sqlite3_prepare_v2(db, "PRAGMA database_list", -1, &list, NULL) != SQLITE_OK) return 1;
    int held = 0, code;
    while (!held && (code = sqlite3_step(list)) == SQLITE_ROW) {
        const char *name = (const char *)sqlite3_column_text(list, 1);
        const char *file = (const char *)sqlite3_column_text(list, 2);
        if (!file || !*file) continue; /* in memory or temporary: no file is shared */
        /* 0 none, 1 shared (kept by an idle connection in WAL mode), more: writing. */
        int lock = 0;
        char *sql = name ? sqlite3_mprintf("PRAGMA \"%w\".locking_mode", name) : NULL;
        sqlite3_stmt *mode = NULL;
        held = !sql || sqlite3_file_control(db, name, SQLITE_FCNTL_LOCKSTATE, &lock) != SQLITE_OK || lock > 1 ||
               sqlite3_prepare_v2(db, sql, -1, &mode, NULL) != SQLITE_OK || sqlite3_step(mode) != SQLITE_ROW ||
               sqlite3_stricmp((const char *)sqlite3_column_text(mode, 0), "normal") != 0;
        sqlite3_finalize(mode);
        sqlite3_free(sql);
    }
    sqlite3_finalize(list);
    return held || code != SQLITE_DONE;
}

/* In a process forked since the connection was last used, such as one of
 * std.http's workers: a transaction or a `rows` loop that was open is the
 * other process's, and so are its locks, which a connection in exclusive
 * locking mode keeps between statements. Nothing here uses, ends or closes
 * such a connection. */
static inline FcSqlCache *fastc_sqlite_ours(FcSqlCache *c) {
    pid_t me = getpid();
    if (c->pid == me) return c;
    c->pid = me;
    c->foreign |= c->depth > 0 || c->cursors > 0 || !sqlite3_get_autocommit(c->db);
    for (int i = 0; i < FASTC_SQLITE_CACHE; i++) c->foreign |= c->entries[i].busy;
    if (!c->foreign) c->foreign = fastc_sqlite_keeps_locks(c->db);
    return c;
}

static inline __attribute__((unused)) FcSqlCache *fastc_sqlite_cache(sqlite3 *db, int create) {
    for (FcSqlCache *c = fastc_sqlite_caches; c; c = c->next)
        if (c->db == db) return fastc_sqlite_ours(c);
    if (!create) return NULL;
    FcSqlCache *c = calloc(1, sizeof *c);
    if (!c) return NULL;
    c->db = db;
    c->pid = getpid();
    c->next = fastc_sqlite_caches;
    fastc_sqlite_caches = c;
    return c;
}

static inline int fastc_sqlite_foreign(sqlite3 *db) {
    FcSqlCache *c = fastc_sqlite_cache(db, 0);
    return c && c->foreign;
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
    if (c && c->foreign) return;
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
    if (db && fastc_sqlite_foreign(db)) return;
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
        free(c->first);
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


/* sqlite3_open, without the connection's own mutex: a fastc process runs
 * one thread, so the lock SQLite would take and release around every call
 * on the connection only costs time (ADR 0045, "Measured cost per
 * query"). The flags are otherwise sqlite3_open's: read-write, created
 * when missing, and a file name, not a URI. */
static __attribute__((unused)) int fastc_sqlite_authorize(void *, int, const char *, const char *, const char *, const char *);

/* The connection is the program's database only: a system library built
 * with URI names would read "file:…?vfs=…" as options, so such a name is
 * opened as the relative file it spells; a database file from elsewhere
 * can't run its schema's functions or write the schema itself (defensive
 * mode, schema not trusted); extensions don't load; and the authorizer
 * refuses ATTACH, DETACH and VACUUM INTO, which reach other files. */
static inline __attribute__((unused)) int fastc_sqlite_open(const char *path, sqlite3 **db) {
    char *named = NULL;
    if (sqlite3_strnicmp(path, "file:", 5) == 0) {
        named = sqlite3_mprintf("./%s", path);
        if (!named) { *db = NULL; return SQLITE_NOMEM; }
    }
    int code = sqlite3_open_v2(named ? named : path, db, SQLITE_OPEN_READWRITE | SQLITE_OPEN_CREATE | SQLITE_OPEN_NOMUTEX, NULL);
    sqlite3_free(named);
    if (code != SQLITE_OK) return code;
    sqlite3_db_config(*db, SQLITE_DBCONFIG_ENABLE_LOAD_EXTENSION, 0, (int *)0);
    sqlite3_db_config(*db, SQLITE_DBCONFIG_DEFENSIVE, 1, (int *)0);
#ifdef SQLITE_DBCONFIG_TRUSTED_SCHEMA
    sqlite3_db_config(*db, SQLITE_DBCONFIG_TRUSTED_SCHEMA, 0, (int *)0);
#endif
    sqlite3_limit(*db, SQLITE_LIMIT_ATTACHED, 0);
    sqlite3_set_authorizer(*db, fastc_sqlite_authorize, *db);
    return code;
}


/* ---- Transaction blocks (ADR 0083 section 8) ----
 * `transaction db as tx { … }` begins with fastc_sqlite_tx_begin, which
 * gives the block an owner token and a guard. `tx` is the connection's
 * Db with that token; while a block is open, a statement through any
 * other handle fails with InTransaction (fastc_sqlite_tx_check). The
 * block ends with fastc_sqlite_tx_commit, or, on any other way out, the
 * guard's drop rolls back. A block opened inside another, on its
 * handle, is a savepoint. The statements are the engine's
 * (crates/data/src/sqlite.rs, `transaction` and `savepoint`). */
typedef struct {
    sqlite3 *db;
    int depth, open;
} FcSqlGuard;

/* Hand-written transaction statements (BEGIN, COMMIT, ROLLBACK,
 * SAVEPOINT, RELEASE) are refused while a block is open: they would end
 * or split the block's transaction behind its back. */
static __attribute__((unused)) int fastc_sqlite_authorize(void *db, int action, const char *a, const char *b, const char *c, const char *d) {
    (void)a; (void)b; (void)c; (void)d;
    if (action == SQLITE_ATTACH || action == SQLITE_DETACH) return SQLITE_DENY;
    if (action != SQLITE_TRANSACTION && action != SQLITE_SAVEPOINT) return SQLITE_OK;
    FcSqlCache *s = fastc_sqlite_cache((sqlite3 *)db, 0);
    if (!s || s->depth == 0 || s->internal) return SQLITE_OK;
    s->denied = 1;
    return SQLITE_DENY;
}

/* Whether the authorizer refused the last statement, which then failed
 * with SQLITE_AUTH; asking clears it. */
static inline __attribute__((unused)) int fastc_sqlite_tx_denied(sqlite3 *db) {
    FcSqlCache *s = fastc_sqlite_cache(db, 0);
    if (!s || !s->denied) return 0;
    s->denied = 0;
    return 1;
}

static inline __attribute__((unused)) int fastc_sqlite_internal(FcSqlCache *s, const char *sql) {
    s->internal = 1;
    int code = sqlite3_exec(s->db, sql, NULL, NULL, NULL);
    s->internal = 0;
    return code;
}

/* Whether a statement may run through a handle with token `owner` (0:
 * the connection's own handle): 0 yes; 1 no, a block is open and the
 * handle isn't the innermost's; 2 no, a statement in the block already
 * failed (fastc_sqlite_tx_first names it); 3 no, the handle's block has
 * ended; 4 no, it was left open by the process this one was forked from. */
static inline __attribute__((unused)) int fastc_sqlite_tx_check(sqlite3 *db, int64_t owner) {
    FcSqlCache *s = fastc_sqlite_cache(db, 0);
    if (s && s->foreign) return 4;
    int depth = s ? s->depth : 0;
    if (owner == 0) return depth == 0 ? 0 : 1;
    if (depth > 0 && s->owners[depth - 1] == owner) return s->aborted ? 2 : 0;
    for (int i = 0; i < depth; i++)
        if (s->owners[i] == owner) return 1;
    return 3;
}

static inline __attribute__((unused)) const char *fastc_sqlite_tx_first(sqlite3 *db) {
    FcSqlCache *s = fastc_sqlite_cache(db, 0);
    return s && s->first ? s->first : "";
}

/* A statement failed: inside a block, the block is aborted from now on,
 * remembering the first failure, as PostgreSQL does. */
static inline __attribute__((unused)) void fastc_sqlite_tx_fail(sqlite3 *db, const char *message) {
    FcSqlCache *s = fastc_sqlite_cache(db, 0);
    if (!s || s->depth == 0 || s->aborted) return;
    s->aborted = s->depth;
    free(s->first);
    s->first = strdup(message ? message : "");
}

/* Sets how long a statement waits for the database's lock before
 * failing with SQLITE_BUSY, remembering it. */
static inline __attribute__((unused)) int fastc_sqlite_busy_timeout(sqlite3 *db, int ms) {
    FcSqlCache *s = fastc_sqlite_cache(db, 1);
    if (!s) return SQLITE_NOMEM;
    s->busy_ms = ms;
    return sqlite3_busy_timeout(db, ms);
}

/* Block `depth` ends: the busy timeout before it, if it set its own. */
static inline void fastc_sqlite_tx_unbusy(FcSqlCache *s, int depth) {
    if (!s->sets_busy[depth - 1]) return;
    s->sets_busy[depth - 1] = 0;
    s->busy_ms = s->outer_busy[depth - 1];
    sqlite3_busy_timeout(s->db, s->busy_ms);
}

/* Runs the statements that undo the innermost block, which must be
 * depth `depth`, and closes it. */
static inline __attribute__((unused)) void fastc_sqlite_tx_undo(FcSqlCache *s, int depth) {
    char sql[96];
    if (s->read_at == depth) {
        fastc_sqlite_internal(s, "PRAGMA query_only = 0");
        s->read_at = 0;
    }
    if (depth == 1) {
        fastc_sqlite_internal(s, "ROLLBACK");
    } else {
        snprintf(sql, sizeof sql, "ROLLBACK TO fastc_%d; RELEASE fastc_%d", depth - 1, depth - 1);
        fastc_sqlite_internal(s, sql);
    }
    if (s->aborted >= depth) {
        s->aborted = 0;
        free(s->first);
        s->first = NULL;
    }
    fastc_sqlite_tx_unbusy(s, depth);
    s->depth = depth - 1;
}

/* Opens a block of kind `kind` (0 write, 1 read, 2 serializable, 3
 * snapshot, 4 read serializable: 1 and 4 read, the rest write) through
 * a handle with token `owner`: a transaction, or a savepoint inside the
 * owner's block. Gives the guard; fastc_sqlite_tx_owner gives the new
 * block's token. -2 when the
 * handle may not (fastc_sqlite_tx_check's reason is then asked
 * separately), -3 past FASTC_SQLITE_DEPTH. */
static inline __attribute__((unused)) int fastc_sqlite_tx_begin(sqlite3 *db, int kind, int lock_ms, int64_t owner, FcSqlGuard **guard) {
    *guard = NULL;
    if (lock_ms < 0 || lock_ms > 86400000) return SQLITE_MISUSE;
    if (fastc_sqlite_tx_check(db, owner) != 0) return -2;
    FcSqlCache *s = fastc_sqlite_cache(db, 1);
    if (!s) return SQLITE_NOMEM;
    if (s->depth == FASTC_SQLITE_DEPTH) return -3;
    FcSqlGuard *g = malloc(sizeof *g);
    if (!g) return SQLITE_NOMEM;
    /* `lock_timeout` is the busy timeout while the block is open, set
     * before BEGIN IMMEDIATE, which waits for the write lock. */
    if (lock_ms > 0) {
        s->outer_busy[s->depth] = s->busy_ms;
        s->sets_busy[s->depth] = 1;
        s->busy_ms = lock_ms;
        sqlite3_busy_timeout(db, lock_ms);
    }
    char sql[64];
    if (s->depth == 0) snprintf(sql, sizeof sql, "%s", (kind == 1 || kind == 4) ? "BEGIN DEFERRED" : "BEGIN IMMEDIATE");
    else snprintf(sql, sizeof sql, "SAVEPOINT fastc_%d", s->depth);
    int code = fastc_sqlite_internal(s, sql);
    if (code != SQLITE_OK) {
        fastc_sqlite_tx_unbusy(s, s->depth + 1);
        free(g);
        return code;
    }
    s->depth++;
    if ((kind == 1 || kind == 4) && !s->read_at) {
        code = fastc_sqlite_internal(s, "PRAGMA query_only = 1");
        if (code != SQLITE_OK) {
            fastc_sqlite_tx_undo(s, s->depth);
            free(g);
            return code;
        }
        s->read_at = s->depth;
    }
    s->owners[s->depth - 1] = ++s->next_owner;
    *g = (FcSqlGuard){ .db = db, .depth = s->depth, .open = 1 };
    *guard = g;
    return SQLITE_OK;
}

/* Ends the guard's block, keeping its changes. A block a statement
 * failed in is undone instead, returning -2 (TransactionAborted); a
 * COMMIT or RELEASE that fails undoes it and returns the code, with the
 * message kept for fastc_sqlite_tx_message. */
static inline __attribute__((unused)) int fastc_sqlite_tx_commit(FcSqlGuard *g) {
    FcSqlCache *s = fastc_sqlite_cache(g->db, 0);
    if (!g->open || !s || s->foreign || s->depth != g->depth) return SQLITE_MISUSE;
    g->open = 0;
    if (s->aborted) {
        char *first = s->first;
        s->first = NULL;
        fastc_sqlite_tx_undo(s, g->depth);
        s->first = first; /* for the error; freed when it is replaced */
        return -2;
    }
    if (s->read_at == g->depth) {
        fastc_sqlite_internal(s, "PRAGMA query_only = 0");
        s->read_at = 0;
    }
    char sql[64];
    if (g->depth == 1) snprintf(sql, sizeof sql, "COMMIT");
    else snprintf(sql, sizeof sql, "RELEASE fastc_%d", g->depth - 1);
    int code = fastc_sqlite_internal(s, sql);
    if (code != SQLITE_OK) {
        free(s->first);
        s->first = strdup(sqlite3_errmsg(g->db));
        fastc_sqlite_tx_undo(s, g->depth);
        return code;
    }
    fastc_sqlite_tx_unbusy(s, g->depth);
    s->depth = g->depth - 1;
    return SQLITE_OK;
}

/* The innermost open block's owner token (0: none). */
static inline __attribute__((unused)) int64_t fastc_sqlite_tx_owner(sqlite3 *db) {
    FcSqlCache *s = fastc_sqlite_cache(db, 0);
    return s && s->depth ? s->owners[s->depth - 1] : 0;
}

/* The message a failed COMMIT, RELEASE or aborted block left. */
static inline __attribute__((unused)) const char *fastc_sqlite_tx_message(sqlite3 *db) {
    return fastc_sqlite_tx_first(db);
}

/* The guard's drop: a block left any way but its end is undone. */
static inline __attribute__((unused)) void fastc_sqlite_tx_settle(FcSqlGuard *g) {
    if (!g) return;
    FcSqlCache *s = fastc_sqlite_cache(g->db, 0);
    if (g->open && s && !s->foreign && s->depth == g->depth) fastc_sqlite_tx_undo(s, g->depth);
    free(g);
}
