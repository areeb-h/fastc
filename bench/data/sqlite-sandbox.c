/* DB0 (ADR 0083): can SQLite inside `fastc check` be shut off from the
 * machine? Opens a memdb database with the settings the checker would use
 * and tries the escapes ADR 0083's DB3 acceptance names. Build against the
 * amalgamation with the compiler's flags (bench/data/sqlite-size.sh does).
 * Usage: sqlite-sandbox SCRATCH_DIR DEADLINE_SECONDS MEMSTATUS(0|1)
 * Prints one line per check: "name: outcome (code, message, seconds)". */
#include "sqlite3.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>
#include <sys/resource.h>

static double now(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return t.tv_sec + t.tv_nsec / 1e9;
}

static double deadline;
static int stopped;
static int progress(void *arg) {
    (void)arg;
    if (now() > deadline) { stopped = 1; return 1; }
    return 0;
}

static const char *allowed_pragmas[] = {"table_info", "table_xinfo", "index_list", "index_info", "foreign_key_list", NULL};
static int denials;
static int authorize(void *arg, int code, const char *a, const char *b, const char *c, const char *d) {
    (void)arg; (void)c; (void)d;
    if (code == SQLITE_ATTACH || code == SQLITE_DETACH) { denials++; return SQLITE_DENY; }
    if (code == SQLITE_PRAGMA) {
        for (int i = 0; allowed_pragmas[i]; i++) if (a && strcmp(a, allowed_pragmas[i]) == 0) return SQLITE_OK;
        denials++;
        return SQLITE_DENY;
    }
    if (code == SQLITE_FUNCTION && b && strcmp(b, "load_extension") == 0) { denials++; return SQLITE_DENY; }
    return SQLITE_OK;
}

static int failed;
/* Runs sql; `want_fail` says whether the sandbox should refuse it. */
static void check(sqlite3 *db, const char *name, const char *sql, int want_fail, double secs) {
    deadline = now() + secs;
    stopped = 0;
    denials = 0;
    double t0 = now();
    char *err = NULL;
    int rc = sqlite3_exec(db, sql, NULL, NULL, &err);
    double took = now() - t0;
    int ok = want_fail ? rc != SQLITE_OK : rc == SQLITE_OK;
    if (!ok) failed++;
    printf("%s: %s (rc=%d %s; %s; authorizer denials=%d; progress stop=%d; %.2f s)\n", name,
           ok ? "as expected" : "UNEXPECTED", rc, sqlite3_errstr(rc), err ? err : "no message", denials, stopped, took);
    sqlite3_free(err);
}

int main(int argc, char **argv) {
    if (argc != 4) { fprintf(stderr, "usage: %s SCRATCH_DIR DEADLINE_SECONDS MEMSTATUS\n", argv[0]); return 2; }
    const char *dir = argv[1];
    double secs = atof(argv[2]);
    int memstatus = atoi(argv[3]);
    sqlite3_config(SQLITE_CONFIG_MEMSTATUS, memstatus);
    printf("sqlite %s (%s), memstatus=%d\n", sqlite3_libversion(), sqlite3_sourceid(), memstatus);

    sqlite3 *db = NULL;
    int rc = sqlite3_open_v2("file:/migrations?vfs=memdb", &db,
                             SQLITE_OPEN_READWRITE | SQLITE_OPEN_CREATE | SQLITE_OPEN_URI | SQLITE_OPEN_EXRESCODE, NULL);
    if (rc != SQLITE_OK) { printf("open memdb: failed %d %s\n", rc, sqlite3_errmsg(db)); return 1; }
    printf("open file:/migrations?vfs=memdb: ok, file name \"%s\"\n", sqlite3_db_filename(db, "main"));
    int v = -1;
    sqlite3_db_config(db, SQLITE_DBCONFIG_DEFENSIVE, 1, &v);
    printf("defensive: %d\n", v);
    sqlite3_db_config(db, SQLITE_DBCONFIG_TRUSTED_SCHEMA, 0, &v);
    printf("trusted_schema: %d\n", v);
    sqlite3_db_config(db, SQLITE_DBCONFIG_DQS_DML, 0, NULL);
    sqlite3_db_config(db, SQLITE_DBCONFIG_DQS_DDL, 0, NULL);
    sqlite3_limit(db, SQLITE_LIMIT_ATTACHED, 0);
    printf("limit attached: %d\n", sqlite3_limit(db, SQLITE_LIMIT_ATTACHED, -1));
    printf("hard heap limit: %lld\n", (long long)(sqlite3_hard_heap_limit64(256LL << 20), sqlite3_hard_heap_limit64(-1)));
    sqlite3_progress_handler(db, 1000, progress, NULL);

    char path[4096], sql[8192];
    check(db, "migration (CREATE TABLE ... STRICT)", "CREATE TABLE books(id INTEGER PRIMARY KEY, title TEXT NOT NULL) STRICT;", 0, secs);

    /* Without the authorizer: the limit alone must stop ATTACH. */
    snprintf(path, sizeof path, "%s/attached-limit.db", dir);
    snprintf(sql, sizeof sql, "ATTACH '%s' AS x;", path);
    check(db, "ATTACH real path, limit only", sql, 1, secs);
    printf("  file created: %s\n", access(path, F_OK) == 0 ? "YES" : "no");

    snprintf(path, sizeof path, "%s/vacuum-into-limit.db", dir);
    snprintf(sql, sizeof sql, "VACUUM INTO '%s';", path);
    check(db, "VACUUM INTO real path, limit only", sql, 1, secs);
    printf("  file created: %s\n", access(path, F_OK) == 0 ? "YES" : "no");

    sqlite3_set_authorizer(db, authorize, NULL);
    snprintf(path, sizeof path, "%s/attached.db", dir);
    snprintf(sql, sizeof sql, "ATTACH '%s' AS x;", path);
    check(db, "ATTACH real path, limit + authorizer", sql, 1, secs);
    printf("  file created: %s\n", access(path, F_OK) == 0 ? "YES" : "no");

    snprintf(path, sizeof path, "%s/vacuum-into.db", dir);
    snprintf(sql, sizeof sql, "VACUUM INTO '%s';", path);
    check(db, "VACUUM INTO real path, limit + authorizer", sql, 1, secs);
    printf("  file created: %s\n", access(path, F_OK) == 0 ? "YES" : "no");

    check(db, "SELECT load_extension('x')", "SELECT load_extension('x');", 1, secs);
    check(db, "PRAGMA writable_schema=ON (not listed)", "PRAGMA writable_schema=ON;", 1, secs);
    check(db, "PRAGMA table_info(books) (listed)", "PRAGMA table_info(books);", 0, secs);
    check(db, "UPDATE sqlite_schema (defensive)", "UPDATE sqlite_schema SET sql = 'x';", 1, secs);

    struct rusage ru;
    check(db, "endless recursive CTE",
          "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM c) SELECT count(*) FROM c;", 1, secs);
    /* About 400 MB in one value: over the 256 MiB limit if it is enforced. */
    check(db, "400 MB group_concat (heap limit 256 MiB)",
          "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM c LIMIT 400000) "
          "SELECT length(group_concat(hex(zeroblob(500)), '')) FROM c;", 1, secs);
    getrusage(RUSAGE_SELF, &ru);
    printf("  peak RSS: %ld KiB; sqlite3_memory_highwater: %lld\n", ru.ru_maxrss, (long long)sqlite3_memory_highwater(0));
    sqlite3_close(db);

    /* file::memory: as the alternative name. */
    rc = sqlite3_open_v2("file::memory:", &db, SQLITE_OPEN_READWRITE | SQLITE_OPEN_CREATE | SQLITE_OPEN_URI, NULL);
    printf("open file::memory:: %s\n", rc == SQLITE_OK ? "ok" : sqlite3_errstr(rc));
    sqlite3_close(db);
    printf("unexpected outcomes: %d\n", failed);
    return failed ? 1 : 0;
}
