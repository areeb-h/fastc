#include <stdio.h>
#include <stdint.h>
#include <stdlib.h>
#include <stdbool.h>
int main(void) {
    int64_t n = 20000000;
    bool *composite = calloc(n + 1, 1);
    int64_t count = 0;
    for (int64_t i = 2; i <= n; i++) {
        if (!composite[i]) {
            count++;
            for (int64_t j = i * i; j <= n; j += i) composite[j] = true;
        }
    }
    printf("%lld\n", (long long)count);
    free(composite);
    return 0;
}
