#define _POSIX_C_SOURCE 200809L
#include "file_io.h"
#include <fcntl.h>
#include <unistd.h>
#include <sys/stat.h>
#include <errno.h>
#include <string.h>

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
