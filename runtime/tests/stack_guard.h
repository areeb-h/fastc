/* Included by test_main.c: stack.c's fault handler (next-batches 6.8).
 * Each case runs in a child whose stderr is a pipe the parent reads.
 * Under AddressSanitizer the child's faults are ASan's, so these run in
 * the plain builds only. */
#if !defined(HAVE_ASAN) && !defined(__wasm__) && (defined(__linux__) || defined(__APPLE__)) && \
    (defined(__x86_64__) || defined(__aarch64__) || (defined(__linux__) && defined(__riscv) && __riscv_xlen == 64))
#include <signal.h>

/* Deep enough for any stack limit: each frame keeps a live array. */
static __attribute__((noinline)) i64 guard_recurse(volatile i64 n) {
    volatile char frame[256];
    frame[0] = (char)n;
    if (n == 0) return frame[0];
    return guard_recurse(n - 1) + frame[0];
}

/* Far from any stack; the compiler can't see it is invalid. */
static volatile int *volatile guard_wild = (volatile int *)(uintptr_t)4096;

static int guard_child(int which, char *err, usize cap) {
    int fds[2];
    if (pipe(fds) != 0) return -1;
    fflush(stdout);
    fflush(stderr);
    pid_t pid = fork();
    if (pid == 0) {
        close(fds[0]);
        dup2(fds[1], 2);
        fc_stack_guard_init();
        if (which == 0) _exit(guard_recurse(INT64_MAX / 2) == 0 ? 3 : 4);
        if (which == 1) *guard_wild = 1;
        if (which == 2) raise(SIGSEGV);
        _exit(5);
    }
    close(fds[1]);
    usize n = 0;
    ssize_t r;
    while (n + 1 < cap && (r = read(fds[0], err + n, cap - 1 - n)) > 0) n += (usize)r;
    err[n] = 0;
    close(fds[0]);
    int st = 0;
    waitpid(pid, &st, 0);
    return st;
}

static void test_stack_guard(void) {
    char err[512];
    int st = guard_child(0, err, sizeof err);
    CHECK(WIFEXITED(st) && WEXITSTATUS(st) == 101);
    CHECK(strstr(err, "panic: stack overflow") != NULL);
    /* Any other fault keeps its default action, after a line naming it. */
    st = guard_child(1, err, sizeof err);
    CHECK(WIFSIGNALED(st) && WTERMSIG(st) == SIGSEGV);
    CHECK(strstr(err, "segmentation fault") != NULL && strstr(err, "stack overflow") == NULL);
    /* A signal sent, not a fault: the default action, silently. */
    st = guard_child(2, err, sizeof err);
    CHECK(WIFSIGNALED(st) && WTERMSIG(st) == SIGSEGV);
    CHECK(err[0] == 0);
}
#else
static void test_stack_guard(void) {}
#endif
