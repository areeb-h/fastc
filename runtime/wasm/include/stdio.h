/* Freestanding stdio for the browser build of fastc (ADR 0076): standard
 * output and error are buffers the host reads after a call. */
#ifndef FC_WASM_STDIO_H
#define FC_WASM_STDIO_H
#include <stdarg.h>
#include <stddef.h>
typedef struct FcWasmFile FILE;
extern FILE *stdin, *stdout, *stderr;
#define EOF (-1)
int getchar(void);
int fputc(int c, FILE *f);
int putchar(int c);
int fputs(const char *s, FILE *f);
size_t fwrite(const void *p, size_t size, size_t n, FILE *f);
int fflush(FILE *f);
#define _IOFBF 0
#define _IOLBF 1
#define _IONBF 2
int setvbuf(FILE *f, char *buf, int mode, size_t size);
int fprintf(FILE *f, const char *fmt, ...);
int vfprintf(FILE *f, const char *fmt, va_list ap);
int printf(const char *fmt, ...);
int snprintf(char *out, size_t n, const char *fmt, ...);
int vsnprintf(char *out, size_t n, const char *fmt, va_list ap);
#endif
