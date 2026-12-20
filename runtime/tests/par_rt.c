/* src/rt.c as the driver compiles it for a program that imports std.par:
 * with -Dfc_out_flush=fc_par_out_flush (fastc/par_hooks.h says why). The
 * Makefile's par targets build this file in place of src/rt.c. */
#define fc_out_flush fc_par_out_flush
#include "../src/rt.c"
