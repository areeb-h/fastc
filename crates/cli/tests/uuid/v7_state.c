/* ADR 0100 U1 and U2: std.uuid's v7, v1 and v6 state, driven with a clock
 * the test sets, and MD5 and SHA-1 against their published vectors.
 * Compiled with std/uuid.c and the runtime by crates/cli/tests/uuid.rs. */
#include "../../../../std/uuid.c"
#include <stdio.h>
#include <stdlib.h>
#include <sys/wait.h>

static int failures;
#define CHECK(c, ...) do { if (!(c)) { failures++; fprintf(stderr, __VA_ARGS__); fputc('\n', stderr); } } while (0)

static void hex_of(const unsigned char *d, size_t n, char *out) {
    for (size_t i = 0; i < n; i++) sprintf(out + 2 * i, "%02x", d[i]);
}

static void digest_is(bool sha1, const char *text, size_t repeat, const char *want) {
    size_t len = strlen(text);
    unsigned char *data = malloc(len * repeat + 1);
    for (size_t i = 0; i < repeat; i++) memcpy(data + i * len, text, len);
    unsigned char d[20];
    char got[41];
    if (sha1) fastc_uuid_sha1(data, len * repeat, d, 20);
    else fastc_uuid_md5(data, len * repeat, d, 16);
    hex_of(d, sha1 ? 20 : 16, got);
    CHECK(strcmp(got, want) == 0, "%s of \"%.20s\" x%zu: %s, not %s", sha1 ? "SHA-1" : "MD5", text, repeat, got, want);
    free(data);
}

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

    /* MD5: RFC 1321's test suite (appendix A.5). */
    digest_is(false, "", 1, "d41d8cd98f00b204e9800998ecf8427e");
    digest_is(false, "a", 1, "0cc175b9c0f1b6a831c399e269772661");
    digest_is(false, "abc", 1, "900150983cd24fb0d6963f7d28e17f72");
    digest_is(false, "message digest", 1, "f96b697d7cb7938d525a2f31aaf161d0");
    digest_is(false, "abcdefghijklmnopqrstuvwxyz", 1, "c3fcd3d76192e4007dfb496cca67e13b");
    digest_is(false, "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789", 1, "d174ab98d277d9f5a5611c2c9f419d9f");
    digest_is(false, "1234567890", 8, "57edf4a22be3c955ac49da2e2107b67a");
    /* SHA-1: FIPS 180's examples (one block, two blocks, a million a's)
     * and the empty message. */
    digest_is(true, "abc", 1, "a9993e364706816aba3e25717850c26c9cd0d89d");
    digest_is(true, "abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq", 1, "84983e441c3bd26ebaae4aa1f95129e5e54670f1");
    digest_is(true, "a", 1000000, "34aa973cd4c4daa4f61eeb2bdbad27316534016f");
    digest_is(true, "", 1, "da39a3ee5e6b4b0d3255bfef95601890afd80709");
    /* Those cover a tail of under 56 bytes, the 56-byte message that needs
     * a second padding block, whole blocks before a tail, and many blocks. */

    /* v1 and v6's timestamp: 1 million with the clock standing still for
     * runs, set back, and moving on, each count greater than the one
     * before; the clock sequence and node don't change meanwhile. */
    int64_t t = 16455577420000000; /* Appendix A.1's instant, Unix 100 ns */
    uint64_t prev = 0;
    uint64_t seq = fastc_uuid_clock_seq(), node = fastc_uuid_node();
    for (long i = 0; i < 1000000; i++) {
        if (i % 100 == 0) t += 1;
        if (i == 500000) t -= 36000000000LL; /* an hour back */
        uint64_t ticks = fastc_uuid_ticks_at(t);
        CHECK(ticks > prev, "v1 %ld: %llu after %llu", i, (unsigned long long)ticks, (unsigned long long)prev);
        prev = ticks;
        if (failures > 5) return 1;
    }
    CHECK(fastc_uuid_clock_seq() == seq && fastc_uuid_node() == node, "clock sequence or node changed");
    CHECK(seq <= 0x3fff, "clock sequence %llu is wider than 14 bits", (unsigned long long)seq);
    CHECK(node <= 0xffffffffffffULL && (node & 0x010000000000ULL), "node %012llx lacks the multicast bit", (unsigned long long)node);
    /* A count is the Gregorian time: Appendix A.1's 0x1EC9414C232AB00. */
    fastc_uuid_state.last_ticks = -1;
    CHECK(fastc_uuid_ticks_at(16455577420000000) == 0x1EC9414C232AB00ULL, "Gregorian count");
    /* After fork the child chooses its own clock sequence and node. */
    if (pipe(fds) != 0) return 2;
    pid = fork();
    if (pid == 0) {
        uint64_t out[2] = { fastc_uuid_node(), (uint64_t)fastc_uuid_state.last_ticks };
        if (write(fds[1], out, sizeof out) != sizeof out) _exit(3);
        _exit(0);
    }
    CHECK(read(fds[0], child, sizeof child) == sizeof child, "read the child's node");
    waitpid(pid, &status, 0);
    CHECK(WIFEXITED(status) && WEXITSTATUS(status) == 0, "child exited");
    CHECK(child[0] != node && (child[0] & 0x010000000000ULL), "the child kept the parent's node");
    CHECK(child[1] == (uint64_t)-1, "the child kept the parent's v1 time");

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
