/* std.property's C (ADR 0101): the seeded generator property tests draw
 * their inputs from. It isn't cryptographic and nothing but generated
 * tests calls it: std.crypto's random bytes are for secrets.
 *
 * SplitMix64 turns the run's seed and the input's number into the state
 * of a xoshiro256** generator, so input n of a seed is the same values in
 * every process. Both are the published algorithms (Vigna, prng.di.unimi.it).
 *
 * The state is set by fastc_property_begin and used by the test's one
 * thread: a test process runs one test. */
#include <float.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

/* How deep containers nest before they are made empty. */
#define FASTC_PROPERTY_DEPTH 4

static uint64_t fastc_property_state[4] __attribute__((unused));
/* How many elements, characters and containers one input holds in all,
 * after which containers are made empty: what bounds a type that branches many times over, like a record of four arrays of
 * itself, whose size the depth alone doesn't. */
#define FASTC_PROPERTY_ELEMENTS 5000
static int64_t fastc_property_left __attribute__((unused));
/* From 0 for the first input to 100 for the last: bounds magnitudes,
 * lengths and nesting. */
static int64_t fastc_property_size_now __attribute__((unused));
static int fastc_property_depth __attribute__((unused));
/* Whether the property reached the end of its body for this input. */
static _Bool fastc_property_reached __attribute__((unused));

static inline __attribute__((unused)) uint64_t fastc_property_splitmix64(uint64_t *x) {
    uint64_t z = (*x += 0x9e3779b97f4a7c15u);
    z = (z ^ (z >> 30)) * 0xbf58476d1ce4e5b9u;
    z = (z ^ (z >> 27)) * 0x94d049bb133111ebu;
    return z ^ (z >> 31);
}

static inline __attribute__((unused)) uint64_t fastc_property_rotl(uint64_t x, int k) {
    return (x << k) | (x >> (64 - k));
}

/* xoshiro256**: the next 64 bits. */
static inline __attribute__((unused)) uint64_t fastc_property_next(void) {
    uint64_t *s = fastc_property_state;
    uint64_t out = fastc_property_rotl(s[1] * 5, 7) * 9;
    uint64_t t = s[1] << 17;
    s[2] ^= s[0];
    s[3] ^= s[1];
    s[1] ^= s[2];
    s[0] ^= s[3];
    s[2] ^= t;
    s[3] = fastc_property_rotl(s[3], 45);
    return out;
}

/* A whole number from environment variable `name`, or `otherwise` when
 * it isn't set or isn't one. */
static inline __attribute__((unused)) int64_t fastc_property_env(const char *name, int64_t otherwise) {
    const char *text = getenv(name);
    if (text == NULL || *text == '\0') return otherwise;
    char *end;
    long long v = strtoll(text, &end, 10);
    return *end == '\0' ? (int64_t)v : otherwise;
}

/* How many inputs a property is called with: `fastc test --inputs`, held
 * to that option's limit here too, since the size below multiplies it. */
#define FASTC_PROPERTY_MAX_INPUTS 1000000

static inline __attribute__((unused)) int64_t fastc_property_inputs(void) {
    int64_t n = fastc_property_env("FASTC_PROPERTY_INPUTS", 100);
    return n > 0 && n <= FASTC_PROPERTY_MAX_INPUTS ? n : 100;
}

/* The one input to replay, or -1 to try them all. */
static inline __attribute__((unused)) int64_t fastc_property_only(void) {
    return fastc_property_env("FASTC_PROPERTY_INPUT", -1);
}

/* Starts input `input` of `count`: its generator state and its size. The
 * runner reads which input a failure happened in from the line on
 * stderr, and leaves the line out of what it shows. */
static inline __attribute__((unused)) void fastc_property_begin(int64_t input, int64_t count) {
    uint64_t x = (uint64_t)fastc_property_env("FASTC_PROPERTY_SEED", 0) ^ ((uint64_t)input * 0xd1b54a32d192ed03u);
    for (int i = 0; i < 4; i++) fastc_property_state[i] = fastc_property_splitmix64(&x);
    fastc_property_size_now = count > 1 ? input * 100 / (count - 1) : 0;
    if (fastc_property_size_now > 100) fastc_property_size_now = 100;
    fastc_property_depth = 0;
    fastc_property_left = FASTC_PROPERTY_ELEMENTS;
    fastc_property_reached = 0;
    fprintf(stderr, "\001property-input %lld\n", (long long)input);
    fflush(stderr);
}

/* A number from `lo` to `hi`, both included, every one as likely. */
static inline __attribute__((unused)) int64_t fastc_property_draw(int64_t lo, int64_t hi) {
    if (hi <= lo) return lo;
    uint64_t span = (uint64_t)hi - (uint64_t)lo;
    if (span == UINT64_MAX) return (int64_t)fastc_property_next();
    uint64_t n = span + 1, limit = UINT64_MAX - UINT64_MAX % n, r;
    do r = fastc_property_next(); while (r >= limit);
    return (int64_t)((uint64_t)lo + r % n);
}

/* True one time in `n`. */
static inline __attribute__((unused)) _Bool fastc_property_chance(int64_t n) {
    return fastc_property_draw(0, n - 1) == 0;
}

/* An integer from `lo` to `hi`: often one of the edges (0, 1, -1 and the
 * ends), otherwise one whose magnitude the size bounds. */
static inline __attribute__((unused)) int64_t fastc_property_int(int64_t lo, int64_t hi) {
    if (fastc_property_chance(6)) {
        int64_t edges[5] = { 0, 1, -1, lo, hi };
        int64_t e = edges[fastc_property_draw(0, 4)];
        if (e >= lo && e <= hi) return e;
    }
    int bits = 1 + (int)(fastc_property_size_now * 62 / 100);
    int64_t bound = bits >= 63 ? INT64_MAX : ((int64_t)1 << bits) - 1;
    int64_t a = lo > -bound ? lo : -bound, b = hi < bound ? hi : bound;
    if (a > b) {
        a = lo;
        b = hi;
    }
    return fastc_property_draw(a, b);
}

/* A float: often an edge (zeros of both signs, ±1, the extremes and the
 * smallest normal number), otherwise one whose magnitude the size
 * bounds. Never NaN or an infinity (ADR 0101, section 2). */
static inline __attribute__((unused)) double fastc_property_float(void) {
    if (fastc_property_chance(6)) {
        double edges[7] = { 0.0, -0.0, 1.0, -1.0, DBL_MAX, -DBL_MAX, DBL_MIN };
        return edges[fastc_property_draw(0, 6)];
    }
    double unit = (double)(fastc_property_next() >> 11) * 0x1.0p-53;
    double scale = 1.0;
    for (int64_t i = 0; i < fastc_property_size_now / 10; i++) scale *= 10.0;
    return (unit * 2.0 - 1.0) * scale;
}

/* How many digits a decimal of at most `most` has, bounded by the size. */
static inline __attribute__((unused)) int64_t fastc_property_digits(int64_t most) {
    return fastc_property_draw(1, 1 + (most - 1) * fastc_property_size_now / 100);
}

/* A length for an array, a string or a map: often 0, at most a fifth of
 * the size and one more, halved for each level it nests past the first,
 * so a type of nested arrays doesn't grow by the power of its depth; and
 * never past what is left of the input's FASTC_PROPERTY_ELEMENTS. */
static inline __attribute__((unused)) int64_t fastc_property_len(void) {
    if (fastc_property_chance(8)) return 0;
    int deeper = fastc_property_depth > 1 ? fastc_property_depth - 1 : 0;
    if (deeper > FASTC_PROPERTY_DEPTH) deeper = FASTC_PROPERTY_DEPTH;
    int64_t n = fastc_property_draw(0, 1 + ((fastc_property_size_now / 5) >> deeper));
    if (n > fastc_property_left) n = fastc_property_left;
    fastc_property_left -= n;
    return n;
}

/* Enters a container or a sum's value, returning whether it may hold
 * more nesting; every call is matched by fastc_property_leave. */
static inline __attribute__((unused)) _Bool fastc_property_enter(void) {
    fastc_property_depth++;
    if (fastc_property_left <= 0) return 0;
    fastc_property_left--;
    return fastc_property_depth <= FASTC_PROPERTY_DEPTH;
}

static inline __attribute__((unused)) void fastc_property_leave(void) {
    fastc_property_depth--;
}

/* Which of `count` variants a sum takes, inside fastc_property_enter:
 * `base`, a variant that doesn't hold the sum again, once values nest as
 * deep as they may, so a recursive type ends. */
static inline __attribute__((unused)) int64_t fastc_property_variant(int64_t count, int64_t base) {
    if (fastc_property_depth > FASTC_PROPERTY_DEPTH || fastc_property_left <= 0) return base;
    return fastc_property_draw(0, count - 1);
}

static inline __attribute__((unused)) void fastc_property_complete(void) {
    fastc_property_reached = 1;
}

static inline __attribute__((unused)) _Bool fastc_property_completed(void) {
    return fastc_property_reached;
}
