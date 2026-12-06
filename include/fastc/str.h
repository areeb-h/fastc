/*
 * fastc/str.h — length-carrying strings.
 *
 * Str is a borrowed view (pointer + length), never NUL-terminated by contract.
 * StrBuf is an owned, growable buffer that is always NUL-terminated.
 *
 *   Str name = S("world");
 *   owned(strbuf) StrBuf b = strbuf_new(heap);
 *   strbuf_appendf(&b, "hello, " STR_FMT "!", STR_ARG(name));
 *   puts(strbuf_cstr(&b));
 */
#ifndef FASTC_STR_H
#define FASTC_STR_H

#include "alloc.h"
#include "result.h"

typedef struct {
    const char *ptr;
    usize len;
} Str;

/* Str from a string literal (length computed at compile time). */
#define S(lit) ((Str){ .ptr = "" lit, .len = sizeof(lit) - 1 })

/* printf("name: " STR_FMT "\n", STR_ARG(s)); */
#define STR_FMT "%.*s"
#define STR_ARG(s) (int)(s).len, (s).ptr

typedef Option(usize) OptIndex;
typedef Result(i64) I64Result;

Str  str_from_cstr(const char *cstr);
bool str_eq(Str a, Str b);
int  str_cmp(Str a, Str b);                  /* <0, 0, >0 like strcmp */
bool str_starts_with(Str s, Str prefix);
bool str_ends_with(Str s, Str suffix);
OptIndex str_find(Str haystack, Str needle);
Str  str_trim(Str s);                        /* strip ASCII whitespace */
u64  str_hash(Str s);                        /* FNV-1a */
I64Result str_parse_i64(Str s);              /* ERR_PARSE / ERR_OVERFLOW */

/* Iterate pieces separated by sep. Empty pieces are kept ("a,,b" -> a, "", b).
 *   Str rest = line, field;
 *   while (str_split_next(&rest, S(","), &field)) { ... }              */
bool str_split_next(Str *rest, Str sep, Str *piece);

/* Iterate whitespace-separated words; empty words are skipped. */
bool str_next_word(Str *rest, Str *word);

/* Owned copies (NUL-terminated, so .ptr is also a valid C string). */
Str  str_clone(Allocator a, Str s);
Str  str_lower(Allocator a, Str s);
void str_free(Allocator a, Str s);           /* free a str_clone/str_lower result */

/* ---------------------------------------------------------------- StrBuf */

typedef struct {
    char *ptr;
    usize len, cap;
    Allocator al;
} StrBuf;

#define strbuf_new(alloc) { .al = (alloc) }

void strbuf_append(StrBuf *b, Str s);
void strbuf_append_char(StrBuf *b, char c);
void strbuf_appendf(StrBuf *b, const char *fmt, ...) __attribute__((format(printf, 2, 3)));
Str  strbuf_str(const StrBuf *b);
const char *strbuf_cstr(const StrBuf *b);
void strbuf_clear(StrBuf *b);
void strbuf_drop(StrBuf *b);

void fc_drop_strbuf(void *strbuf);

#endif
