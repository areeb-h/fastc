/* The std.par shim (ADR 0117): pasted first into the C of a program that
 * imports std.par, so fastc/par_hooks.h (through fastc/par.h) comes before
 * the runtime's headers and the other shims: the panic hook is per thread
 * and std/http.c's fork() is fc_par_fork. The pool itself is the
 * runtime's (runtime/src/par.c), compiled into this program's runtime
 * only; the driver sees `// fastc-runtime: par` in the C. */
#include "fastc/par.h"

/* FASTC_THREADS and FASTC_PAR_CUTOFF are read, and refused when invalid,
 * before main runs. */
static void fastc_par_configure(void) __attribute__((constructor, used));
static void fastc_par_configure(void) {
    fc_par_configure();
}

/* The extern std/par.fc declares, so that the shim is pasted and the
 * program links pthread. */
static __attribute__((unused)) int fastc_par_threads(void) {
    return fc_par_threads();
}
