/* Oracle for the browser build's C library (runtime/wasm/libc.c): built
 * natively against the system libc and for wasm32 against the shim, the
 * two must print the same bytes. It formats random and edge-case doubles
 * with %.*e, %.*f and %g, parses them back with strtod, parses long
 * decimal strings, and formats integers and strings as fastc's runtime
 * does (crates/cli/tests/ui_views.rs runs it). */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <stdint.h>
static uint64_t st = 88172645463325252ull;
static uint64_t rnd(void){ st^=st<<13; st^=st>>7; st^=st<<17; return st; }
static double pick(int i){
  union{double f;uint64_t u;}v;
  switch(i%6){
  case 0: v.u=rnd(); break;                       /* any bit pattern */
  case 1: v.u=rnd()&0x000fffffffffffffull; break; /* subnormals */
  case 2: return (double)(int64_t)(rnd()%2000001)-1000000;
  case 3: return (double)(int64_t)(rnd()%100000)/ (double)(1+rnd()%1000);
  case 4: return (double)(rnd()%1000) / 8.0 + 0.5; /* exact halves */
  default: v.u=(rnd()&0x800fffffffffffffull)|((uint64_t)(1023-60+rnd()%120)<<52); break;
  }
  return v.f;
}
int main(void){
  char buf[2000]; unsigned long h=0;
  for(int i=0;i<2500;i++){
    double x=pick(i);
    for(int p=0;p<=17;p++){ snprintf(buf,sizeof buf,"%.*e",p,x); printf("%s\n",buf);
      double y=strtod(buf,NULL); union{double f;uint64_t u;}a={y}; printf("%llx\n",(unsigned long long)a.u); }
    int fp[]={0,1,2,3,6,20}; for(int k=0;k<6;k++){ snprintf(buf,sizeof buf,"%.*f",fp[k],x); printf("%s\n",buf);
      double y=strtod(buf,NULL); union{double f;uint64_t u;}a={y}; printf("%llx\n",(unsigned long long)a.u);}
    {long long r1=(long long)rnd(); unsigned long long r2=rnd(); printf("%g|%lld|%llu|%zu|%5d|%-4d|%04d|%x|%.3s|%s\n",x,r1,r2,(size_t)i,i%1000,i%7,i%100,(unsigned)i,"abcdef","z");}
  }
  /* long decimal strings */
  for(int i=0;i<1500;i++){ int n=1+rnd()%900; for(int k=0;k<n;k++) buf[k]='0'+rnd()%10; buf[n]=0;
    if(rnd()%2){ int at=rnd()%n; memmove(buf+at+1,buf+at,n-at+1); buf[at]='.'; n++; }
    snprintf(buf+n,20,"e%d",(int)(rnd()%800)-400-n/2);
    union{double f;uint64_t u;}a={strtod(buf,NULL)}; printf("%llx\n",(unsigned long long)a.u); }
  const char *edge[]={"2.4703282292062327e-324","2.4703282292062328e-324","4.9406564584124654e-324","2.2250738585072011e-308","2.2250738585072014e-308","1.7976931348623157e308","1.7976931348623158e308","1.7976931348623159e308","9007199254740993","9007199254740992.5","0.1","1e-400","1e400","0","-0.0","123456789012345678901234567890"};
  for(unsigned i=0;i<sizeof edge/sizeof*edge;i++){ union{double f;uint64_t u;}a={strtod(edge[i],NULL)}; printf("%s %llx\n",edge[i],(unsigned long long)a.u);}
  return 0;
}
