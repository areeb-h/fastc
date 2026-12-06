/*
 * fastc/result.h — errors as values: Result(T), Option(T), try(), unwrap().
 *
 *   typedef Result(i64) I64Result;
 *
 *   I64Result parse_port(Str s) {
 *       i64 n = try(I64Result, str_parse_i64(s));      // early-returns on error
 *       if (n < 1 || n > 65535) return Err(I64Result, ERR_INVALID, "port out of range");
 *       return Ok(I64Result, n);
 *   }
 */
#ifndef FASTC_RESULT_H
#define FASTC_RESULT_H

#include "core.h"

typedef enum {
    ERR_NONE = 0,
    ERR_INVALID,
    ERR_PARSE,
    ERR_OVERFLOW,
    ERR_NOT_FOUND,
    ERR_IO,
    ERR_USER = 1000, /* your own codes start here */
} ErrorCode;

/* code == 0 means "no error". file/line record where Err() was created. */
typedef struct {
    i32 code;
    const char *msg;
    const char *file;
    i32 line;
} Error;

const char *error_name(i32 code);

#define Result(T) struct { T value; Error err; }
#define Option(T) struct { T value; bool some; }

/* For functions that can fail but return nothing. */
typedef struct { Error err; } Status;
#define SUCCESS ((Status){ 0 })

#define Ok(R, ...) ((R){ .value = (__VA_ARGS__) })
#define Err(R, code_, msg_) \
    ((R){ .err = { .code = (code_), .msg = (msg_), .file = __FILE__, .line = __LINE__ } })

#define is_ok(r)  ((r).err.code == 0)
#define is_err(r) ((r).err.code != 0)

/* Evaluate a Result; on error return it (converted to R) from the current
 * function, otherwise yield its value. */
#define try(R, expr) ({                                                   \
    __typeof__(expr) fc__r = (expr);                                      \
    if (fc__r.err.code != 0) return (R){ .err = fc__r.err };              \
    fc__r.value;                                                          \
})

/* Like try(), for a Status or a Result whose value you don't need. */
#define check(R, expr) do {                                               \
    __typeof__(expr) fc__r = (expr);                                      \
    if (fc__r.err.code != 0) return (R){ .err = fc__r.err };              \
} while (0)

/* Yield the value or panic with the error and where it came from. */
#define unwrap(expr) ({                                                   \
    __typeof__(expr) fc__r = (expr);                                      \
    if (fc__r.err.code != 0) fc_panic_unwrap(__FILE__, __LINE__, fc__r.err); \
    fc__r.value;                                                          \
})

#define unwrap_or(expr, fallback) ({                                      \
    __typeof__(expr) fc__r = (expr);                                      \
    fc__r.err.code != 0 ? (fallback) : fc__r.value;                       \
})

#define Some(O, ...) ((O){ .value = (__VA_ARGS__), .some = true })
#define None(O)      ((O){ .some = false })
#define is_some(o)   ((o).some)
#define is_none(o)   (!(o).some)

#define some_or(expr, fallback) ({                                        \
    __typeof__(expr) fc__o = (expr);                                      \
    fc__o.some ? fc__o.value : (fallback);                                \
})

#define unwrap_some(expr) ({                                              \
    __typeof__(expr) fc__o = (expr);                                      \
    if (!fc__o.some) fc_panic_at(__FILE__, __LINE__, "unwrap_some() on None"); \
    fc__o.value;                                                          \
})

_Noreturn void fc_panic_unwrap(const char *file, int line, Error err);

#endif
