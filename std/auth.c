/* std.auth's clock, for signed values' expiry (ADR 0061). */
#include <stdint.h>
#include <time.h>

static inline __attribute__((unused)) int64_t fastc_auth_now(void) {
    return (int64_t)time(NULL);
}
