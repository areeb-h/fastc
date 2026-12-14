/* The closed-off schema database (ADR 0083 section 7, DB3).
 *
 * SQLite is built with SQLITE_OS_OTHER, so it has no operating-system
 * layer of its own. sqlite3_os_init below registers one file system,
 * "fastc_none", that opens nothing: every path fails with
 * SQLITE_CANTOPEN. It supplies only what SQLite's in-memory "memdb" file
 * system asks of the one under it (randomness, sleeping, the time).
 * Schema databases are memdb databases, so migrations and statements
 * reach no file, network or process however they are written. On top of
 * that each connection has an authorizer refusing ATTACH, DETACH and
 * PRAGMAs outside a fixed list, SQLITE_LIMIT_ATTACHED 0, DEFENSIVE on,
 * trusted_schema off, a 256 MiB heap limit and a progress handler that
 * stops work at a deadline. */
#include "sqlite3.h"
#include <stdlib.h>
#include <string.h>
#include <time.h>

/* ---- "fastc_none": a file system that opens nothing ---- */

static int none_open(sqlite3_vfs *v, sqlite3_filename name, sqlite3_file *f, int flags, int *out) {
    (void)v; (void)name; (void)flags; (void)out;
    f->pMethods = 0;
    return SQLITE_CANTOPEN;
}
static int none_delete(sqlite3_vfs *v, const char *name, int sync) {
    (void)v; (void)name; (void)sync;
    return SQLITE_IOERR_DELETE;
}
static int none_access(sqlite3_vfs *v, const char *name, int flags, int *out) {
    (void)v; (void)name; (void)flags;
    *out = 0;
    return SQLITE_OK;
}
static int none_full_pathname(sqlite3_vfs *v, const char *name, int n, char *out) {
    (void)v;
    sqlite3_snprintf(n, out, "%s", name);
    return SQLITE_OK;
}
/* Randomness only chooses names for temporary objects and rowids that
 * collide; a fixed sequence keeps the checker's answers reproducible. */
static int none_randomness(sqlite3_vfs *v, int n, char *out) {
    (void)v;
    static unsigned int seed = 0x9e3779b9u;
    for (int i = 0; i < n; i++) {
        seed = seed * 1103515245u + 12345u;
        out[i] = (char)(seed >> 16);
    }
    return n;
}
static int none_sleep(sqlite3_vfs *v, int micros) {
    (void)v;
    return micros;
}
static int none_current_time_int64(sqlite3_vfs *v, sqlite3_int64 *out) {
    (void)v;
    /* Julian day in milliseconds, as SQLite's own layers give it. */
    *out = (sqlite3_int64)time(NULL) * 1000 + (sqlite3_int64)210866760000000LL;
    return SQLITE_OK;
}
static int none_current_time(sqlite3_vfs *v, double *out) {
    sqlite3_int64 t;
    none_current_time_int64(v, &t);
    *out = t / 86400000.0;
    return SQLITE_OK;
}
static int none_last_error(sqlite3_vfs *v, int n, char *out) {
    (void)v;
    if (n > 0) out[0] = 0;
    return 0;
}

static sqlite3_vfs none_vfs = {
    2, (int)sizeof(sqlite3_file), 512, 0, "fastc_none", 0,
    none_open, none_delete, none_access, none_full_pathname,
    0, 0, 0, 0,
    none_randomness, none_sleep, none_current_time, none_last_error,
    none_current_time_int64,
    0, 0, 0,
};

int sqlite3_os_init(void) {
    return sqlite3_vfs_register(&none_vfs, 1);
}

int sqlite3_os_end(void) {
    return SQLITE_OK;
}

/* ---- one schema connection ---- */

typedef struct {
    double deadline;
    int stopped;
} Guard;

static double now(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (double)t.tv_sec + (double)t.tv_nsec / 1e9;
}

static int progress(void *arg) {
    Guard *g = arg;
    if (now() > g->deadline) {
        g->stopped = 1;
        return 1;
    }
    return 0;
}

/* PRAGMAs a migration or the checker may run: reading the schema, and
 * settings that change nothing outside the connection. */
static const char *const allowed_pragmas[] = {
    "table_info", "table_xinfo", "table_list", "index_list", "index_info", "index_xinfo",
    "foreign_key_list", "foreign_keys", "user_version", "application_id", "journal_mode",
    "synchronous", "busy_timeout", "recursive_triggers", "defer_foreign_keys", 0,
};

static int authorize(void *arg, int code, const char *a, const char *b, const char *c, const char *d) {
    (void)arg; (void)b; (void)c; (void)d;
    if (code == SQLITE_ATTACH || code == SQLITE_DETACH) return SQLITE_DENY;
    if (code == SQLITE_PRAGMA) {
        for (int i = 0; allowed_pragmas[i]; i++) {
            if (a && sqlite3_stricmp(a, allowed_pragmas[i]) == 0) return SQLITE_OK;
        }
        return SQLITE_DENY;
    }
    return SQLITE_OK;
}

static int configured;

/* Opens a private schema database, closed off as above. 0 on success,
 * else SQLite's code; *out is set either way and must be closed with
 * fastc_schema_close. */
int fastc_schema_open(sqlite3 **out) {
    *out = 0;
    if (!configured) {
        /* The heap limit is enforced only with memory statistics on
         * (docs/native-data/db0-size.md, "Sandbox"). */
        sqlite3_config(SQLITE_CONFIG_MEMSTATUS, 1);
        configured = 1;
    }
    int rc = sqlite3_initialize();
    if (rc != SQLITE_OK) return rc;
    sqlite3_hard_heap_limit64(256LL << 20);
    Guard *g = calloc(1, sizeof *g);
    if (!g) return SQLITE_NOMEM;
    sqlite3 *db = 0;
    /* No leading '/': a private memdb database, not one shared by name. */
    rc = sqlite3_open_v2("file:fastc-schema?vfs=memdb", &db,
                         SQLITE_OPEN_READWRITE | SQLITE_OPEN_CREATE | SQLITE_OPEN_URI | SQLITE_OPEN_EXRESCODE, 0);
    if (rc != SQLITE_OK) {
        free(g);
        sqlite3_close(db);
        return rc;
    }
    sqlite3_db_config(db, SQLITE_DBCONFIG_DEFENSIVE, 1, (int *)0);
    sqlite3_db_config(db, SQLITE_DBCONFIG_TRUSTED_SCHEMA, 0, (int *)0);
    sqlite3_db_config(db, SQLITE_DBCONFIG_DQS_DML, 0, (int *)0);
    sqlite3_db_config(db, SQLITE_DBCONFIG_DQS_DDL, 0, (int *)0);
    sqlite3_limit(db, SQLITE_LIMIT_ATTACHED, 0);
    sqlite3_set_authorizer(db, authorize, 0);
    sqlite3_progress_handler(db, 1000, progress, g);
    sqlite3_set_clientdata(db, "fastc_guard", g, free);
    *out = db;
    return SQLITE_OK;
}

/* Gives the work that follows `seconds` before the progress handler
 * stops it. */
void fastc_schema_arm(sqlite3 *db, double seconds) {
    Guard *g = sqlite3_get_clientdata(db, "fastc_guard");
    if (g) {
        g->deadline = now() + seconds;
        g->stopped = 0;
    }
}

/* Whether the last work was stopped at its deadline. */
int fastc_schema_stopped(sqlite3 *db) {
    Guard *g = sqlite3_get_clientdata(db, "fastc_guard");
    return g ? g->stopped : 0;
}

void fastc_schema_close(sqlite3 *db) {
    sqlite3_close_v2(db);
}
