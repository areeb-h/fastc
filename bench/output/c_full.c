#include <stdio.h>
int main(void) {
#ifdef LINE
    setvbuf(stdout, NULL, _IOLBF, 0);
#endif
    for (long i = 0; i < 1000000; i++) printf("line %ld of the output\n", i);
    for (long i = 0; i < 1000000; i++) printf("%ld\n", i);
    return 0;
}
