/* Hand-optimized: own 64 KiB buffer, own integer formatting, write(2). */
#include <string.h>
#include <unistd.h>
static char buf[65536]; static size_t n;
static void flush(void) { size_t o = 0; while (o < n) { ssize_t w = write(1, buf + o, n - o); if (w <= 0) break; o += w; } n = 0; }
static void put(const char *p, size_t k) { if (n + k > sizeof buf) flush(); memcpy(buf + n, p, k); n += k; }
static void num(long v) { char t[24]; char *p = t + 24; do { *--p = '0' + v % 10; v /= 10; } while (v); put(p, t + 24 - p); }
int main(void) {
    for (long i = 0; i < 1000000; i++) { put("line ", 5); num(i); put(" of the output\n", 15); }
    for (long i = 0; i < 1000000; i++) { num(i); put("\n", 1); }
    flush(); return 0;
}
