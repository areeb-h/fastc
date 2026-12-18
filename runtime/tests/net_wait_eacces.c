/* net_wait.c with epoll_pwait2 refused as a seccomp or LSM policy does
   (EACCES): the worker falls back to epoll_wait instead of failing. */
#define WAIT_REFUSAL EACCES
#include "net_wait.c"
