/* A deliberate data race through std.par's pool: every piece increments
 * one counter without synchronization. ThreadSanitizer must report it;
 * runtime/Makefile's `par-tsan` fails if it doesn't, which shows the TSan
 * stage can fail (ADR 0117, Tests). Built with -DFC_PAR. */
#include "fastc/par.h"

static volatile long counter;

static void racy(void *env, const FcParPiece *p) {
    (void)env;
    for (i64 i = p->lo; i < p->hi; i++) counter++;
}

int main(void) {
    fc_rt_init(false);
    fc_par_configure();
    FcParJob job = { .fn = racy, .units = 1 << 22, .scale = 1, .cutoff = 0 };
    fc_par_run(&job);
    printf("%ld\n", counter);
    return 0;
}
