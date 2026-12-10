#include <math.h>
#include <stdio.h>
int main(void) {
 double total=0;
 for(int i=0;i<10000000;i++) { double x=(i%1024)/8.0-64.0; total=total+floor(x)+ceil(x)+trunc(x); }
 printf("%lld\n",(long long)total);
}
