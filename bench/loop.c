#include <stdio.h>
#include <stdint.h>
int main(void) {
    int64_t total = 0;
    for (int64_t i = 0; i < 300000000; i++) total += i % 7 * (i % 3);
    printf("%lld\n", (long long)total);
    return 0;
}
