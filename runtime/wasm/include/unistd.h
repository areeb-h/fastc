#ifndef FC_WASM_UNISTD_H
#define FC_WASM_UNISTD_H
#include <stddef.h>
_Noreturn void _exit(int code);
int getentropy(void *buf, size_t len);
#endif
