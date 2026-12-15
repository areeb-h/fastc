/* The std.process shim (ADR 0074; ADR 0042, section 8): the program's
 * arguments and environment variables. A program that imports std.process gets
 * `int main(int argc, char **argv)`, which hands them here before
 * anything runs. Under `fastc test` they are not set: the runner's own
 * argument isn't the program's. */
#include <stddef.h>
#include <stdlib.h>

static int fastc_process_argc __attribute__((unused));
static char **fastc_process_argv __attribute__((unused));

static inline __attribute__((unused)) void fastc_process_set_args(int argc, char **argv) {
    fastc_process_argc = argc;
    fastc_process_argv = argv;
}

/* How many arguments, the program's own name included. */
static inline __attribute__((unused)) int fastc_process_count(void) {
    return fastc_process_argc;
}

/* Argument `i`, or NULL past the end. */
static inline __attribute__((unused)) const char *fastc_process_arg(int i) {
    return i >= 0 && i < fastc_process_argc ? fastc_process_argv[i] : NULL;
}

/* Environment variable `name`, or NULL when it isn't set. std.process
 * checks the name first: not empty, no `=` and no NUL byte. */
static inline __attribute__((unused)) const char *fastc_process_env(const char *name) {
    return getenv(name);
}
