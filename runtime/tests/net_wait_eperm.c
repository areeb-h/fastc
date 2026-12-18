/* net_wait.c with epoll_pwait2 refused as a seccomp or LSM policy does
   (EPERM): the worker falls back to epoll_wait instead of failing. */
#define WAIT_REFUSAL EPERM
#include "net_wait.c"
