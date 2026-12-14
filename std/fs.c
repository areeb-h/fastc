/* The std.fs shim (ADR 0074; ADR 0042, section 8): whole files read and
 * written through file descriptors. Failing calls return -1 and leave
 * errno for fastc_fs_reason and fastc_fs_error. EINTR is retried here
 * and never reaches fastc. */
#include <errno.h>
#include <fcntl.h>
#include <stdint.h>
#include <sys/stat.h>
#include <unistd.h>

static inline __attribute__((unused)) int fastc_fs_open_read(const char *path) {
    for (;;) {
        int fd = open(path, O_RDONLY | O_CLOEXEC);
        if (fd >= 0 || errno != EINTR) return fd;
    }
}

/* Creates the file, or empties it. */
static inline __attribute__((unused)) int fastc_fs_open_write(const char *path) {
    for (;;) {
        int fd = open(path, O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC, 0666);
        if (fd >= 0 || errno != EINTR) return fd;
    }
}

/* The size of a regular file; 0 for anything read to its end instead (a
 * pipe, a terminal); -1 for a directory or a failed fstat. */
static inline __attribute__((unused)) int64_t fastc_fs_size(int fd) {
    struct stat st;
    if (fstat(fd, &st) != 0) return -1;
    if (S_ISDIR(st.st_mode)) {
        errno = EISDIR;
        return -1;
    }
    return S_ISREG(st.st_mode) ? (int64_t)st.st_size : 0;
}

static inline __attribute__((unused)) ssize_t fastc_fs_read(int fd, void *buf, size_t n) {
    for (;;) {
        ssize_t got = read(fd, buf, n);
        if (got >= 0 || errno != EINTR) return got;
    }
}

/* Writes all `n` bytes, or returns -1. */
static inline __attribute__((unused)) ssize_t fastc_fs_write(int fd, const void *data, size_t n) {
    size_t done = 0;
    while (done < n) {
        ssize_t wrote = write(fd, (const char *)data + done, n - done);
        if (wrote < 0) {
            if (errno == EINTR) continue;
            return -1;
        }
        done += (size_t)wrote;
    }
    return (ssize_t)done;
}

/* The last failure: 1 not found, 2 denied, 3 a directory, 0 other. */
static inline __attribute__((unused)) int fastc_fs_reason(void) {
    switch (errno) {
    case ENOENT: case ENOTDIR: return 1;
    case EACCES: case EPERM: case EROFS: return 2;
    case EISDIR: return 3;
    default: return 0;
    }
}

static inline __attribute__((unused)) int fastc_fs_error(void) {
    return errno;
}
