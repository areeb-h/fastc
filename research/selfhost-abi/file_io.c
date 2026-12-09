#define _POSIX_C_SOURCE 200809L
#include "file_io.h"
#include <fcntl.h>
#include <unistd.h>
#include <sys/stat.h>
#include <errno.h>
#include <string.h>
#include <stdlib.h>
#include <stdio.h>

int32_t fc_io_read_v1(const uint8_t *path, size_t path_len,
                      uint8_t *output, size_t capacity, size_t *written) {
    if (!written) return FC_IO_INVALID;
    *written = 0;
    if (!path || !path_len || path_len > 4096 || (!output && capacity))
        return FC_IO_INVALID;
    if (capacity > 8u * 1024u * 1024u) return FC_IO_LIMIT;
    if (memchr(path, 0, path_len)) return FC_IO_INVALID;
    char name[4097];
    memcpy(name, path, path_len);
    name[path_len] = 0;
    int fd = open(name, O_RDONLY | O_CLOEXEC | O_NONBLOCK | O_NOFOLLOW);
    if (fd < 0) return FC_IO_SYSTEM;
    struct stat st;
    int32_t status = FC_IO_SYSTEM;
    size_t n = 0;
    if (fstat(fd, &st) != 0 || !S_ISREG(st.st_mode)) goto done;
    if (st.st_size < 0 || (uintmax_t)st.st_size > capacity) {
        status = FC_IO_LIMIT;
        goto done;
    }
    while (n < capacity) {
        ssize_t got = read(fd, output + n, capacity - n);
        if (got < 0 && errno == EINTR) continue;
        if (got < 0) goto done;
        if (!got) { status = FC_IO_OK; goto done; }
        n += (size_t)got;
    }
    uint8_t extra;
    ssize_t got;
    do { got = read(fd, &extra, 1); } while (got < 0 && errno == EINTR);
    status = got < 0 ? FC_IO_SYSTEM : got ? FC_IO_LIMIT : FC_IO_OK;
done:
    if (close(fd) != 0) status = FC_IO_SYSTEM;
    if (status == FC_IO_OK) *written = n;
    return status;
}

/* Atomic replacement, not a durability guarantee. Parent directory trusted. */
int32_t fc_io_write_v1(const uint8_t *path, size_t path_len,
                       const uint8_t *input, size_t length) {
    if (!path || !path_len || path_len > 4096 || (!input && length))
        return FC_IO_INVALID;
    if (length > 8u * 1024u * 1024u) return FC_IO_LIMIT;
    if (memchr(path, 0, path_len) || path[path_len-1] == '/') return FC_IO_INVALID;
    char name[4097], stage[4112];
    memcpy(name, path, path_len);
    name[path_len] = 0;
    const char *slash = strrchr(name, '/');
    size_t prefix = slash ? (size_t)(slash - name + 1) : 0;
    memcpy(stage, name, prefix);
    memcpy(stage + prefix, ".fastc-XXXXXX", sizeof ".fastc-XXXXXX");
    int fd = mkstemp(stage);
    if (fd < 0) return FC_IO_SYSTEM;
    int32_t status = FC_IO_SYSTEM;
    size_t n = 0;
    if (fcntl(fd, F_SETFD, FD_CLOEXEC) != 0) {
        (void)close(fd);
        (void)unlink(stage);
        return FC_IO_SYSTEM;
    }
    while (n < length) {
        ssize_t got = write(fd, input + n, length - n);
        if (got < 0 && errno == EINTR) continue;
        if (got <= 0) break;
        n += (size_t)got;
    }
    int closed = close(fd);
    if (n == length && closed == 0 && rename(stage, name) == 0)
        status = FC_IO_OK;
    if (status != FC_IO_OK) (void)unlink(stage);
    return status;
}
