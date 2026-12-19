/* std.math's C (ADR 0115): libm's functions under names of their own,
 * so std/math.fc can export `sin`, `pow` and the rest under C's names.
 * Each passes its arguments and result through unchanged: a value
 * outside a function's domain gives NaN, and a result too large gives
 * an infinity, as IEEE 754 and C say; errno is never read. The driver
 * links every program with -lm. */
#include <math.h>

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
