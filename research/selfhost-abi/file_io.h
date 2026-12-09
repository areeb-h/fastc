#ifndef FASTC_FILE_IO_H
#define FASTC_FILE_IO_H
#include <stddef.h>
#include <stdint.h>
/* Caller owns buffers; pointers must refer to valid nonoverlapping storage.
 * On failure *written is zero; output contents are unspecified.
 * Reads regular files only, with a hard 8 MiB capacity limit. */
enum { FC_IO_OK, FC_IO_INVALID, FC_IO_LIMIT, FC_IO_SYSTEM };
int32_t fc_io_read_v1(const uint8_t *path, size_t path_len,
                      uint8_t *output, size_t capacity, size_t *written);
/* Replace a directory entry atomically using a private sibling temporary.
 * No crash-durability guarantee; existing permissions are not preserved.
 * Parent directories must be trusted. */
int32_t fc_io_write_v1(const uint8_t *path, size_t path_len,
                       const uint8_t *input, size_t length);
#endif
