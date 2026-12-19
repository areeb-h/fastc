/* Program output (ADR 0081, as amended): where `print` and `eprint` go.
 *
 * stdout has one buffer of the runtime's own, chosen by where it leads,
 * decided at the first line written:
 *
 *   a terminal       each line is written when printed;
 *   a regular file   whole lines, up to 64 KiB at a time;
 *   a pipe, socket   whole lines, at most PIPE_BUF bytes a write, so a
 *                    line is never torn by another writer to the pipe.
 *
 * Buffered lines are written by the earliest of: the buffer filling; a
 * call into C, which may wait (stdin, a socket, a sleep), write to stdout
 * or stderr itself, or fork (the emitter calls fc_out_sync first);
 * `eprint`, std.log and a panic, so lines sent to one file keep their
 * order; exit; and FC_OUT_BOUND_MS of the program's running time after a
 * line is buffered (a one-shot ITIMER_VIRTUAL timer, armed only while
 * lines wait and stopped before C runs). FASTC_STDOUT=line writes every
 * line when printed, wherever stdout leads.
 *
 * stderr is never buffered: an `eprint` line is one write, after stdout's
 * pending lines.
 *
 * Fastc programs are single-threaded (forked workers have their own
 * copy), so the buffer has no lock; the timer's handler and the program
 * share it through out_busy and out_due. */
#include "fastc/rt.h"

#ifndef __wasm__
#include <errno.h>
#include <poll.h>
#include <signal.h>
#include <stdlib.h>
#include <sys/stat.h>
#include <sys/time.h>
#include <unistd.h>
#endif

#define FC_OUT_CAP 65536
#define FC_OUT_BOUND_MS 10

enum { OUT_UNSET, OUT_LINE, OUT_FILE, OUT_PIPE };

usize fc_out_pending;               /* bytes waiting in the buffer */
static char out_buf[FC_OUT_CAP];
static int out_mode;

/* Two digits at a time: half the divisions of one at a time. */
static const char digit_pairs[201] =
    "00010203040506070809101112131415161718192021222324252627282930313233343536373839"
    "40414243444546474849505152535455565758596061626364656667686970717273747576777879"
    "8081828384858687888990919293949596979899";

static unsigned digit_count(u64 v) {
    unsigned n = 1;
    for (;;) {
        if (v < 10) return n;
        if (v < 100) return n + 1;
        if (v < 1000) return n + 2;
        if (v < 10000) return n + 3;
        v /= 10000;
        n += 4;
    }
}

/* Written in place, from the last digit back. */
usize fc_fmt_u64(char out[20], u64 v) {
    unsigned n = digit_count(v);
    char *p = out + n;
    while (v >= 100) {
        u64 q = v / 100;
        unsigned r = (unsigned)(v - q * 100);
        p -= 2;
        p[0] = digit_pairs[2 * r];
        p[1] = digit_pairs[2 * r + 1];
        v = q;
    }
    if (v >= 10) {
        p[-2] = digit_pairs[2 * v];
        p[-1] = digit_pairs[2 * v + 1];
    } else {
        p[-1] = (char)('0' + v);
    }
    return n;
}

usize fc_fmt_i64(char out[21], i64 v) {
    if (v >= 0) return fc_fmt_u64(out, (u64)v);
    out[0] = '-';
    return 1 + fc_fmt_u64(out + 1, 0u - (u64)v); /* INT64_MIN's magnitude fits */
}

#ifdef __wasm__
/* The browser build's host reads a run's output when it returns. */
void fc_out_init(void) {}
void fc_out_flush(void) {}
void fc_out_flush_signal(void) {}
static void out_line(int fd, const char *p, usize n) {
    FILE *f = fd == 1 ? stdout : stderr;
    fwrite(p, 1, n, f);
    fputc('\n', f);
}
#else
/* The buffer is changed by the program and written by the timer's signal
 * handler. While the program changes it, out_busy is set and the handler
 * leaves the writing to the program (out_due). */
static volatile sig_atomic_t out_busy, out_due, out_armed;
#define FENCE() __atomic_signal_fence(__ATOMIC_SEQ_CST)

/* All of p, retrying interrupted and partial writes and waiting while a
 * non-blocking descriptor is full. An error (a closed pipe, a full disk)
 * drops the rest, as C's stdio does: printing doesn't fail. Only write
 * and poll: the timer's handler calls this. */
static void write_all(int fd, const char *p, usize n) {
    while (n) {
        ssize_t w = write(fd, p, n);
        if (w > 0) {
            p += w;
            n -= (usize)w;
        } else if (w < 0 && errno == EINTR) {
            continue;
        } else if (w < 0 && (errno == EAGAIN || errno == EWOULDBLOCK)) {
            struct pollfd pf = { .fd = fd, .events = POLLOUT };
            if (poll(&pf, 1, -1) < 0 && errno != EINTR) return;
        } else {
            return;
        }
    }
}

static void out_write(const char *p, usize n) {
    if (out_mode != OUT_PIPE) {
        write_all(1, p, n);
        return;
    }
    /* A pipe keeps a write of PIPE_BUF bytes or fewer whole: cut at the
     * last line end that fits. A longer line goes alone. */
    while (n > PIPE_BUF) {
        usize cut = PIPE_BUF;
        while (cut && p[cut - 1] != '\n') cut--;
        if (!cut) {
            const char *end = memchr(p, '\n', n);
            cut = end ? (usize)(end - p) + 1 : n;
        }
        write_all(1, p, cut);
        p += cut;
        n -= cut;
    }
    write_all(1, p, n);
}

static void out_drain(void) {
    usize n = fc_out_pending;
    fc_out_pending = 0;
    if (n) out_write(out_buf, n);
}

static void out_timer(long usec) {
    struct itimerval t = { { 0, 0 }, { 0, usec } };
    setitimer(ITIMER_VIRTUAL, &t, NULL);
}

/* The timer: FC_OUT_BOUND_MS of the program's running time after a line
 * was buffered. */
static void out_tick(int sig) {
    (void)sig;
    out_armed = 0;
    if (out_busy) {
        out_due = 1;
        return;
    }
    int saved = errno;
    out_drain();
    errno = saved;
}

static void out_leave(void) {
    FENCE();
    out_busy = 0;
    FENCE();
    if (out_due) {
        out_due = 0;
        fc_out_flush();
    }
}

/* Everything buffered, and the timer stopped: before C runs, before
 * stderr, at exit. */
void fc_out_flush(void) {
    out_busy = 1;
    FENCE();
    out_drain();
    if (out_armed) {
        out_armed = 0;
        out_timer(0);
    }
    FENCE();
    out_busy = 0;
    out_due = 0;
}

/* The pending lines, from a signal handler that ends the program (a
 * stack overflow, stack.c): only when the program wasn't changing the
 * buffer, so a line half copied is never written. */
void fc_out_flush_signal(void) {
    if (out_busy) return;
    int saved = errno;
    out_drain();
    errno = saved;
}

/* C's stdout writes through, so text a C function prints is never held
 * behind or ahead of Fastc's lines. */
void fc_out_init(void) { setvbuf(stdout, NULL, _IONBF, 0); }

static void out_exit(void) { fc_out_flush(); }

static void out_setup(void) {
    const char *forced = getenv("FASTC_STDOUT");
    struct stat st;
    if (isatty(1) || (forced && strcmp(forced, "line") == 0)) {
        out_mode = OUT_LINE;
        return;
    }
    out_mode = fstat(1, &st) == 0 && (S_ISFIFO(st.st_mode) || S_ISSOCK(st.st_mode)) ? OUT_PIPE : OUT_FILE;
    struct sigaction sa;
    memset(&sa, 0, sizeof sa);
    sa.sa_handler = out_tick;
    sa.sa_flags = SA_RESTART;
    sigemptyset(&sa.sa_mask);
    if (atexit(out_exit) != 0 || sigaction(SIGVTALRM, &sa, NULL) != 0) out_mode = OUT_LINE;
}

/* One stdout line of n bytes (newline not included). */
static void out_stdout(const char *p, usize n) {
    if (__builtin_expect(out_mode == OUT_UNSET, 0)) out_setup();
    if (out_mode == OUT_LINE) {
        /* As one write: the line and its newline together. */
        if (n < FC_OUT_CAP) {
            memcpy(out_buf, p, n);
            out_buf[n] = '\n';
            out_write(out_buf, n + 1);
        } else {
            out_write(p, n);
            out_write("\n", 1);
        }
        return;
    }
    if (n + 1 > FC_OUT_CAP - fc_out_pending) {
        /* Full: write it, and leave the timer running for what follows. */
        out_busy = 1;
        FENCE();
        out_drain();
        out_leave();
        if (n + 1 > FC_OUT_CAP) {
            out_write(p, n);
            out_write("\n", 1);
            return;
        }
    }
    out_busy = 1;
    FENCE();
    memcpy(out_buf + fc_out_pending, p, n);
    out_buf[fc_out_pending + n] = '\n';
    fc_out_pending += n + 1;
    if (!out_armed) {
        out_armed = 1;
        out_timer(FC_OUT_BOUND_MS * 1000);
    }
    out_leave();
}

/* stderr: stdout's lines first, then this one as one write. */
static void out_stderr(const char *p, usize n) {
    fc_out_flush();
    fflush(stderr);
    char small[256];
    if (n < sizeof small) {
        memcpy(small, p, n);
        small[n] = '\n';
        write_all(2, small, n + 1);
    } else {
        write_all(2, p, n);
        write_all(2, "\n", 1);
    }
}

static void out_line(int fd, const char *p, usize n) {
    if (fd == 1) out_stdout(p, n);
    else out_stderr(p, n);
}
#endif

void fc_out_text_line(const char *p, usize n, int fd) { out_line(fd, p, n); }

void fc_out_line(FcBuf *b, int fd) {
    out_line(fd, b->ptr ? b->ptr : "", b->len);
    fc_buf_drop(b);
}

void fc_out_int_line(i64 v, int fd) {
    char tmp[21];
    out_line(fd, tmp, fc_fmt_i64(tmp, v));
}
