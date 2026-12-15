/* ADR 0100 U1: std.uuid's v7 state, driven with a clock the test sets.
 * Compiled with std/uuid.c and the runtime by crates/cli/tests/uuid.rs. */
#include "../../../../std/uuid.c"
#include <stdio.h>
#include <sys/wait.h>

static int failures;
#define CHECK(c, ...) do { if (!(c)) { failures++; fprintf(stderr, __VA_ARGS__); fputc('\n', stderr); } } while (0)

int main(void) {
    /* 10 million in one process, with the clock standing still for runs
     * of them, set back by an hour, and moving on: each greater than the
     * one before, and the version always 7. */
    int64_t now = 1645557742000; /* RFC 9562 Appendix A.6's instant */
    uint64_t last = 0;
    long backwards = 0, overflowed = 0;
    for (long i = 0; i < 10000000; i++) {
        if (i % 9000 == 0) now += 1;              /* 9000 in one ms: the counter fills */
        if (i == 5000000) { now -= 3600000; backwards = i; } /* set back an hour */
        int64_t before = fastc_uuid_state.last_ms;
        uint64_t hi = fastc_uuid_v7_high_at(now);
        if (fastc_uuid_state.last_ms > before && fastc_uuid_state.last_ms > now) overflowed++;
        CHECK(hi > last, "v7 %ld: %016llx after %016llx", i, (unsigned long long)hi, (unsigned long long)last);
        CHECK(((hi >> 12) & 0xf) == 7, "v7 %ld: version %llu", i, (unsigned long long)((hi >> 12) & 0xf));
        last = hi;
        if (failures > 5) return 1;
    }
    CHECK(backwards == 5000000, "the clock was set back");
    CHECK(overflowed > 0, "a full counter moved the timestamp ahead");
    /* A new millisecond seeds the counter with its top bit clear. */
    for (int i = 0; i < 1000; i++) {
        fastc_uuid_v7_high_at(fastc_uuid_state.last_ms + 1);
        CHECK(fastc_uuid_state.counter < 0x800, "seeded counter %u has its top bit set", fastc_uuid_state.counter);
    }
    /* The timestamp is the first 48 bits. */
    uint64_t hi = fastc_uuid_v7_high_at(fastc_uuid_state.last_ms + 1000);
    CHECK((int64_t)(hi >> 16) == fastc_uuid_state.last_ms, "timestamp bits");

    /* After fork the child draws its own random bits and starts its own
     * v7 state. */
    uint64_t parent_next = 0;
    int fds[2];
    if (pipe(fds) != 0) return 2;
    (void)fastc_uuid_random();
    pid_t pid = fork();
    if (pid == 0) {
        uint64_t r = fastc_uuid_random();
        int64_t fresh = fastc_uuid_state.last_ms;
        uint64_t out[2] = { r, (uint64_t)fresh };
        if (write(fds[1], out, sizeof out) != sizeof out) _exit(3);
        _exit(0);
    }
    parent_next = fastc_uuid_random();
    uint64_t child[2];
    CHECK(read(fds[0], child, sizeof child) == sizeof child, "read the child's bits");
    int status;
    waitpid(pid, &status, 0);
    CHECK(WIFEXITED(status) && WEXITSTATUS(status) == 0, "child exited");
    CHECK(child[0] != parent_next, "the child repeated the parent's random bits");
    CHECK((int64_t)child[1] == -1, "the child kept the parent's v7 state");

    /* Canonical text through the formatter's hook. */
    uint64_t v[2] = { 0x017f22e279b07cc3ULL, 0x98c4dc0c0c07398fULL };
    FcBuf b = { 0 };
    b.ptr = b.small; b.cap = sizeof b.small;
    fastc_uuid_show(&b, v);
    CHECK(b.len == 36 && memcmp(b.ptr, "017f22e2-79b0-7cc3-98c4-dc0c0c07398f", 36) == 0, "text %.*s", (int)b.len, b.ptr);
    if (failures) return 1;
    puts("ok");
    return 0;
}
