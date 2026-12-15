/* std.sql's shim (ADR 0083 Revision 4): what every engine's shim shares.
 * It is pasted before them (std_library.rs orders the shims). */
#include <stdint.h>
#include <string.h>

/* Each database's run-time facts (ADR 0083 sections 2, 7 and 12): the
 * compiler writes `fastc_databases` and `fastc_database_total` after this
 * shim, from fastc.toml and the program's statements, and each engine's
 * module (std.sqlite's `open`, `migrate` and `require_schema`, std.postgres's
 * `connect`) reads them through these. */
struct fastc_migration {
    int64_t version;
    const char *name, *sha256, *text;
};
struct fastc_database {
    const char *name, *engine;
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
/* A statement's database is any index the program was built with, so the
 * name is read only within the table; "" outside it. */
static inline __attribute__((unused)) const char *fastc_database_name(int i) {
    return i >= 0 && i < fastc_database_total ? fastc_databases[i].name : "";
}
/* fastc.toml's `engine` of database `i`: "sqlite" or "postgres". */
static inline __attribute__((unused)) const char *fastc_database_engine(int i) {
    return i >= 0 && i < fastc_database_total ? fastc_databases[i].engine : "";
}
static inline __attribute__((unused)) int fastc_database_minimum(int i) { return fastc_databases[i].minimum; }
static inline __attribute__((unused)) int fastc_database_exclusive(int i) { return fastc_databases[i].exclusive; }
static inline __attribute__((unused)) int fastc_database_migrations(int i) { return fastc_databases[i].migrations; }
static inline __attribute__((unused)) int64_t fastc_database_migration_version(int i, int k) { return fastc_databases[i].migration[k].version; }
static inline __attribute__((unused)) const char *fastc_database_migration_name(int i, int k) { return fastc_databases[i].migration[k].name; }
static inline __attribute__((unused)) const char *fastc_database_migration_sha256(int i, int k) { return fastc_databases[i].migration[k].sha256; }
static inline __attribute__((unused)) const char *fastc_database_migration_text(int i, int k) { return fastc_databases[i].migration[k].text; }
static inline __attribute__((unused)) const char *fastc_database_fingerprint(int i) { return fastc_databases[i].fingerprint; }
static inline __attribute__((unused)) const char *fastc_database_fingerprint_sql(int i) { return fastc_databases[i].fingerprint_sql; }
