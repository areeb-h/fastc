#ifndef FC_WASM_STDLIB_H
#define FC_WASM_STDLIB_H
#include <stddef.h>
void *malloc(size_t n);
void *calloc(size_t n, size_t size);
void *realloc(void *p, size_t n);
void free(void *p);
_Noreturn void abort(void);
_Noreturn void exit(int code);
double strtod(const char *s, char **end);
int atoi(const char *s);
int atexit(void (*fn)(void));
char *getenv(const char *name);
#endif
