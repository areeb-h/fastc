/*
 * fastc/par_hooks.h — what changes in the runtime of a program that
 * imports std.par (ADR 0117). The driver includes it first in each of
 * that program's runtime files (`-include fastc/par_hooks.h`), and the
 * program's C includes it through fastc/par.h before fastc/rt.h. No other
 * program sees it: their runtime sources, objects and binaries are what
 * they were, and the runtime's files themselves are unchanged.
 *
 * fc_panic calls `fc_panic_hook`, when set, with the formatted message.
 * Here the hook is per thread, so a pool thread running a piece catches
 * its own panics (the hook long-jumps back to the piece's runner) while
 * the calling thread keeps the hook a request task set. Every use of the
 * name, in the runtime, in fastc/task.h and in generated code, goes
 * through this macro.
 *
 * fc_panic and the stack guard first call `fc_panic_notify` (ADR 0121:
 * std.http's 500 for the request being handled). Here it is per thread
 * too, and inside a piece it names a slot of its own that holds NULL: a
 * panic in a piece may not be the failure the call reports (a lower
 * index's typed error wins), and pool threads must not touch the calling
 * thread's notifier. A panic the call does report is raised again on the
 * calling thread, outside any piece, where the notifier is the request's.
 *
 * A stack overflow on any thread reports itself as on the main thread
 * (fc_stack_guard_thread, fc_par_overflow_notify).
 *
 * fc_panic also flushes the program's output buffer first, which only the
 * calling thread may touch: fastc/rt.c is compiled with
 * -Dfc_out_flush=fc_par_out_flush, which does nothing inside a piece.
 *
 */
#ifndef FASTC_PAR_HOOKS_H
#define FASTC_PAR_HOOKS_H

#define FC_PAR 1

/* This thread's panic hook: the value fc_panic_hook names. */
void (**fc_par_panic_hook_slot(void))(const char *file, int line, const char *message);
#define fc_panic_hook (*fc_par_panic_hook_slot())

/* This thread's panic notifier, or an empty one inside a piece: the value
 * fc_panic_notify names. */
void (*volatile *fc_par_panic_notify_slot(void))(void);
#define fc_panic_notify (*fc_par_panic_notify_slot())

/* fc_out_flush, except inside a piece. */
void fc_par_out_flush(void);

/* The stack guard's notifier (fastc/rt.h's fc_panic_notify_once), on any
 * thread: a stack overflow ends the process, so inside a piece, on a pool
 * thread or the calling one, it answers the calling thread's request
 * through the notifier fc_par_run saved, at most once. */
void fc_par_overflow_notify(void);

/* Gives a pool thread the stack guard (runtime/src/stack.c): its own
 * alternate signal stack `alt` of `size` bytes and its own stack top, an
 * address in the thread's first frame. False when the alternate stack
 * can't be set, when faults keep their default action. */
_Bool fc_stack_guard_thread(void *alt, unsigned long size, const volatile void *top);

#endif
