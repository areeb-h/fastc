/* std.math's C (ADR 0115): libm's functions under names of their own,
 * so std/math.fc can export `sin`, `pow` and the rest under C's names.
 * Each passes its arguments and result through unchanged: a value
 * outside a function's domain gives NaN, and a result too large gives
 * an infinity, as IEEE 754 and C say; errno is never read. The driver
 * links every program with -lm. */
#include <math.h>
#include <stddef.h>
#include <stdint.h>

/* Hides an argument's value from the C compiler. GCC and Clang evaluate
 * a libm call on constants while compiling, correctly rounded, and the
 * C library at run time may round the last bit differently (glibc's
 * cbrt(27.0) is 3.0000000000000004): without this a program could print
 * one value in a release build and another in a debug build. The exact
 * functions (fma, copysign) don't need it. */
#define FASTC_MATH_RUNTIME(x) __asm__("" : "+m"(x))

static inline __attribute__((unused)) double fastc_math_cbrt(double x) { FASTC_MATH_RUNTIME(x); return cbrt(x); }
static inline __attribute__((unused)) double fastc_math_exp(double x) { FASTC_MATH_RUNTIME(x); return exp(x); }
static inline __attribute__((unused)) double fastc_math_exp2(double x) { FASTC_MATH_RUNTIME(x); return exp2(x); }
static inline __attribute__((unused)) double fastc_math_ln(double x) { FASTC_MATH_RUNTIME(x); return log(x); }
static inline __attribute__((unused)) double fastc_math_log2(double x) { FASTC_MATH_RUNTIME(x); return log2(x); }
static inline __attribute__((unused)) double fastc_math_log10(double x) { FASTC_MATH_RUNTIME(x); return log10(x); }
static inline __attribute__((unused)) double fastc_math_pow(double x, double y) { FASTC_MATH_RUNTIME(x); FASTC_MATH_RUNTIME(y); return pow(x, y); }
static inline __attribute__((unused)) double fastc_math_sin(double x) { FASTC_MATH_RUNTIME(x); return sin(x); }
static inline __attribute__((unused)) double fastc_math_cos(double x) { FASTC_MATH_RUNTIME(x); return cos(x); }
static inline __attribute__((unused)) double fastc_math_tan(double x) { FASTC_MATH_RUNTIME(x); return tan(x); }
static inline __attribute__((unused)) double fastc_math_asin(double x) { FASTC_MATH_RUNTIME(x); return asin(x); }
static inline __attribute__((unused)) double fastc_math_acos(double x) { FASTC_MATH_RUNTIME(x); return acos(x); }
static inline __attribute__((unused)) double fastc_math_atan(double x) { FASTC_MATH_RUNTIME(x); return atan(x); }
static inline __attribute__((unused)) double fastc_math_atan2(double y, double x) { FASTC_MATH_RUNTIME(y); FASTC_MATH_RUNTIME(x); return atan2(y, x); }
static inline __attribute__((unused)) double fastc_math_sinh(double x) { FASTC_MATH_RUNTIME(x); return sinh(x); }
static inline __attribute__((unused)) double fastc_math_cosh(double x) { FASTC_MATH_RUNTIME(x); return cosh(x); }
static inline __attribute__((unused)) double fastc_math_tanh(double x) { FASTC_MATH_RUNTIME(x); return tanh(x); }
static inline __attribute__((unused)) double fastc_math_hypot(double x, double y) { FASTC_MATH_RUNTIME(x); FASTC_MATH_RUNTIME(y); return hypot(x, y); }
static inline __attribute__((unused)) double fastc_math_fma(double a, double b, double c) { return fma(a, b, c); }
static inline __attribute__((unused)) double fastc_math_copysign(double x, double y) { return copysign(x, y); }

#undef FASTC_MATH_RUNTIME

/* math.dot (ADR 0134). One plain loop, compiled for each kind of x86
 * processor; the first call for a row picks by what the machine has, so a
 * portable build is fast too. No <immintrin.h>: every program that imports
 * std.math would pay for compiling it. A product is at most 2^22, so 480 of
 * them fit an int32_t. GCC uses multiply-and-add only for the unsigned sum. */
#if defined(__clang__)
#define FASTC_DOT_VECTORIZE
#else
#define FASTC_DOT_VECTORIZE __attribute__((optimize("O3")))
#endif
#define FASTC_DOT(name, target) \
    target FASTC_DOT_VECTORIZE __attribute__((noinline, unused)) \
    static int64_t name(const int8_t *restrict a, const int16_t *restrict b, int64_t n) { \
        int64_t total = 0; \
        while (n > 0) { \
            int64_t m = n < 480 ? n : 480; \
            uint32_t sum = 0; \
            for (int64_t k = 0; k < m; k++) sum += (uint32_t)((int32_t)a[k] * (int32_t)b[k]); \
            total += (int32_t)sum; \
            a += m; \
            b += m; \
            n -= m; \
        } \
        return total; \
    }
FASTC_DOT(fastc_math_dot_any, )
#if defined(__x86_64__)
FASTC_DOT(fastc_math_dot_avx2, __attribute__((target("avx2"))))
FASTC_DOT(fastc_math_dot_vnni, __attribute__((target("avx512f,avx512bw,avx512vl,avx512vnni,prefer-vector-width=512"))))
#endif

static inline __attribute__((unused)) int64_t fastc_math_dot(const void *a, size_t alen, int64_t i, const void *b, size_t blen, int64_t j, int64_t n) {
    const int8_t *x = (const int8_t *)a + i;
    const int16_t *y = (const int16_t *)b + j;
    (void)alen;
    (void)blen;
#if defined(__x86_64__)
    if (__builtin_cpu_supports("avx512vnni") && __builtin_cpu_supports("avx512bw") && __builtin_cpu_supports("avx512vl"))
        return fastc_math_dot_vnni(x, y, n);
    if (__builtin_cpu_supports("avx2")) return fastc_math_dot_avx2(x, y, n);
#endif
    return fastc_math_dot_any(x, y, n);
}
#undef FASTC_DOT
#undef FASTC_DOT_VECTORIZE
