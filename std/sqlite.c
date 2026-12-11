/* The std.sqlite shim (ADR 0045; ADR 0042, section 8): the parts of
 * SQLite's C API that can't cross fastc's boundary. The compiler pastes
 * this into the generated C of a program that imports std.sqlite, after
 * its headers. */
#include <sqlite3.h>
#include <stdint.h>
#include <string.h>

/* sqlite3_exec without a row callback. */
static inline int fastc_sqlite_exec(sqlite3 *db, const char *sql) {
    return sqlite3_exec(db, sql, NULL, NULL, NULL);
}

/* Prepares exactly one statement: -1 when SQL other than whitespace and
 * semicolons follows it. *stmt stays NULL for SQL with no statement. */
static inline int fastc_sqlite_prepare(sqlite3 *db, const char *sql, sqlite3_stmt **stmt) {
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

/* Text and blobs are copied by SQLite (SQLITE_TRANSIENT), so the fastc
 * buffer is only borrowed for the call. */
static inline int fastc_sqlite_bind_text(sqlite3_stmt *stmt, int i, const void *p, size_t n) {
    return sqlite3_bind_text64(stmt, i, n ? p : "", n, SQLITE_TRANSIENT, SQLITE_UTF8);
}

static inline int fastc_sqlite_bind_blob(sqlite3_stmt *stmt, int i, const void *p, size_t n) {
    return sqlite3_bind_blob64(stmt, i, n ? p : "", n, SQLITE_TRANSIENT);
}

/* sqlite3_int64 is long long, which fastc's boundary doesn't name. */
static inline int fastc_sqlite_bind_int(sqlite3_stmt *stmt, int i, int64_t v) {
    return sqlite3_bind_int64(stmt, i, (sqlite3_int64)v);
}

static inline int64_t fastc_sqlite_column_int(sqlite3_stmt *stmt, int col) {
    return (int64_t)sqlite3_column_int64(stmt, col);
}

static inline int64_t fastc_sqlite_last_id(sqlite3 *db) {
    return (int64_t)sqlite3_last_insert_rowid(db);
}

/* Copies a text or blob column's exact bytes, NULs included, into a
 * buffer the caller sized from sqlite3_column_bytes. */
static inline void fastc_sqlite_column_copy(sqlite3_stmt *stmt, int col, void *p, size_t n) {
    const void *src = sqlite3_column_type(stmt, col) == SQLITE_BLOB
        ? sqlite3_column_blob(stmt, col) : (const void *)sqlite3_column_text(stmt, col);
    size_t have = (size_t)sqlite3_column_bytes(stmt, col);
    if (src && n) memcpy(p, src, n < have ? n : have);
}
