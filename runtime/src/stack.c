/* Stack overflow in release and --fast builds (docs/next-batches.md 6.8).
 *
 * Without this, a program that recurses too deeply ends in a bare
 * SIGSEGV. fc_stack_guard_init, called at the start of main, gives the
 * thread an alternate signal stack and catches SIGSEGV and SIGBUS there.
 * The handler tells a stack overflow from any other fault by where the
 * fault is: within STACK_BELOW bytes below, or STACK_ABOVE bytes above,
 * the stack pointer of the code that faulted (a call, a push, a probe or
 * a write into a new frame). The stack is mapped above the stack pointer
 * and grows below it, so a fault there is the stack's guard, not a wild
 * pointer.
 *
 *   overflow   the pending stdout lines (when the program wasn't changing
 *              the buffer), "panic: stack overflow ..." on stderr and exit
 *              status 101, as a panic.
 *   otherwise  a line naming the signal, then the signal's default action
 *              (re-raised), so a core dump or the parent sees what it
 *              always did. A signal sent by kill(2) is re-raised silently.
 *
 * The handler calls only async-signal-safe functions: write(2), _exit(2),
 * sigaction(2), raise(3) and fc_panic_notify, which must be (rt.h).
 *
 * Threads: std.http's workers are forked, and fork keeps the alternate
 * stack and the handlers. In a program that imports std.par (FC_PAR,
 * fastc/par_hooks.h), each pool thread calls fc_stack_guard_thread first
 * and unblocks SIGSEGV and SIGBUS, so its overflow is reported the same
 * way; the stack top is then per thread. A thread started by C code has
 * no alternate stack, so its overflow still ends in SIGSEGV.
 * Debug builds leave faults to AddressSanitizer, which names the overflow
 * itself. Targets where the stack pointer isn't known below keep the
 * default action for every fault.
 *
 * State: alt_stack and stack_top are written once, by
 * fc_stack_guard_init on the main thread before anything else runs; the
 * kernel reads alt_stack and the handler reads stack_top. One alternate
 * stack serves the main thread only: a std.par pool thread gives itself
 * its own through fc_stack_guard_thread, never this. */
#define _GNU_SOURCE
#include "fastc/rt.h"

#if !defined(__wasm__) && (defined(__linux__) || defined(__APPLE__)) && \
    (defined(__x86_64__) || defined(__aarch64__) || (defined(__linux__) && defined(__riscv) && __riscv_xlen == 64))
#define FC_STACK_GUARD 1
#include <signal.h>
#include <stdint.h>
#include <ucontext.h>
#include <unistd.h>
#endif

#ifdef FC_STACK_GUARD
#define STACK_BELOW ((uintptr_t)64 * 1024)
#define STACK_ABOVE ((uintptr_t)1024 * 1024)
/* Room for the kernel's signal frame (several KiB with wide vector
 * registers) and the handler, which needs little. Untouched pages of
 * .bss cost no memory and no file size. */
#define ALT_STACK_SIZE (64 * 1024)
static _Alignas(16) char alt_stack[ALT_STACK_SIZE];
/* An address in the frame that set the guard up, at the start of the
 * program: the stack grows down from about here, so a fault above it
 * (a wild access past the top of the stack) is never an overflow. */
#ifdef FC_PAR
/* Each thread's own: 0 on a thread without the guard, so no fault there
 * is taken for an overflow. Static TLS in the executable, read without a
 * call: safe in the handler. */
static _Thread_local uintptr_t stack_top;
#else
static uintptr_t stack_top;
#endif

static uintptr_t fault_sp(const void *context) {
    const ucontext_t *uc = context;
#if defined(__APPLE__) && defined(__x86_64__)
    return (uintptr_t)uc->uc_mcontext->__ss.__rsp;
#elif defined(__APPLE__)
    return (uintptr_t)uc->uc_mcontext->__ss.__sp;
#elif defined(__x86_64__)
    return (uintptr_t)uc->uc_mcontext.gregs[REG_RSP];
#elif defined(__aarch64__)
    return (uintptr_t)uc->uc_mcontext.sp;
#else
    return (uintptr_t)uc->uc_mcontext.__gregs[REG_SP];
#endif
}

static int near_stack(uintptr_t at, uintptr_t sp) {
    if (sp == 0 || at >= stack_top) return 0;
    return at >= sp ? at - sp <= STACK_ABOVE : sp - at <= STACK_BELOW;
}

static void say(const char *text, usize n) {
    while (n) {
        ssize_t w = write(2, text, n);
        if (w <= 0) return;
        text += w;
        n -= (usize)w;
    }
}
#define SAY(literal) say(literal, sizeof literal - 1)

static void on_fault(int sig, siginfo_t *info, void *context) {
    int user = info->si_code <= 0; /* kill(2), raise(3), sigqueue(3) */
    if (!user) {
        uintptr_t sp = fault_sp(context), at = (uintptr_t)info->si_addr;
        if (near_stack(at, sp)) {
#ifdef FC_PAR
            fc_par_overflow_notify();
#else
            fc_panic_notify_once();
#endif
            fc_out_flush_signal();
            SAY("panic: stack overflow: too many nested calls (deep or endless recursion)\n");
            _exit(101);
        }
        if (sig == SIGSEGV) SAY("fastc runtime: segmentation fault (invalid memory access outside the stack)\n");
        else SAY("fastc runtime: bus error (invalid memory access)\n");
    }
    struct sigaction dfl;
    memset(&dfl, 0, sizeof dfl);
    dfl.sa_handler = SIG_DFL;
    sigemptyset(&dfl.sa_mask);
    sigaction(sig, &dfl, NULL);
    /* Pending until the handler returns; a fault would also recur when
     * the instruction runs again. */
    raise(sig);
}

void fc_stack_guard_init(void) {
    volatile char here = 0;
    stack_top = (uintptr_t)&here;
    stack_t ss;
    memset(&ss, 0, sizeof ss);
    ss.ss_sp = alt_stack;
    ss.ss_size = sizeof alt_stack;
    if (sigaltstack(&ss, NULL) != 0) return; /* no alternate stack: faults keep their default */
    struct sigaction sa;
    memset(&sa, 0, sizeof sa);
    sa.sa_sigaction = on_fault;
    sa.sa_flags = SA_SIGINFO | SA_ONSTACK;
    sigemptyset(&sa.sa_mask);
    sigaction(SIGSEGV, &sa, NULL);
    sigaction(SIGBUS, &sa, NULL);
}

#ifdef FC_PAR
_Bool fc_stack_guard_thread(void *alt, unsigned long size, const volatile void *top) {
    stack_t ss;
    memset(&ss, 0, sizeof ss);
    ss.ss_sp = alt;
    ss.ss_size = size;
    if (sigaltstack(&ss, NULL) != 0) return 0;
    stack_top = (uintptr_t)top;
    return 1;
}
#endif
#else
void fc_stack_guard_init(void) {}
#ifdef FC_PAR
_Bool fc_stack_guard_thread(void *alt, unsigned long size, const volatile void *top) {
    (void)alt; (void)size; (void)top;
    return 0;
}
#endif
#endif
