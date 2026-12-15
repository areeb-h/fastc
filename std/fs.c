/* The std.fs shim (ADR 0074; ADR 0042, section 8): whole files read and
 * written through file descriptors. Failing calls return -1 and leave
 * errno for fastc_fs_reason and fastc_fs_error. EINTR is retried here
 * and never reaches fastc. */
#include <errno.h>
#include <fcntl.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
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

/* What is at `path` (ADR 0094): 1 a regular file, 2 a directory, 3 a
 * symbolic link (only when `follow` is 0), 0 anything else; -1 when
 * stat or lstat fails. */
static inline __attribute__((unused)) int fastc_fs_entry(const char *path, int follow) {
    struct stat st;
    if ((follow ? stat(path, &st) : lstat(path, &st)) != 0) return -1;
    if (S_ISREG(st.st_mode)) return 1;
    if (S_ISDIR(st.st_mode)) return 2;
    if (S_ISLNK(st.st_mode)) return 3;
    return 0;
}

/* `path` made absolute, with every symbolic link, `.` and `..` resolved,
 * copied into `buf` (ADR 0094): its length, or -1. A result longer than
 * `n` bytes fails with ENAMETOOLONG. */
static inline __attribute__((unused)) ssize_t fastc_fs_canonical(const char *path, void *buf, size_t n) {
    char *real = realpath(path, NULL);
    if (!real) return -1;
    size_t len = strlen(real);
    if (len > n) {
        free(real);
        errno = ENAMETOOLONG;
        return -1;
    }
    memcpy(buf, real, len);
    free(real);
    return (ssize_t)len;
}

/* The last failure, one errno per answer (ADR 0094): 1 ENOENT, 2 EACCES,
 * 3 EISDIR, 4 ENOTDIR, 0 any other. */
static inline __attribute__((unused)) int fastc_fs_reason(void) {
    switch (errno) {
    case ENOENT: return 1;
    case EACCES: return 2;
    case EISDIR: return 3;
    case ENOTDIR: return 4;
    default: return 0;
    }
}

/* The errno each answer stands for, so std.fs needs no table of its own. */
static inline __attribute__((unused)) int fastc_fs_code(int reason) {
    switch (reason) {
    case 1: return ENOENT;
    case 2: return EACCES;
    case 3: return EISDIR;
    case 4: return ENOTDIR;
    default: return 0;
    }
}

/* The system's text for `code` (strerror_r), copied into `buf`: its
 * length, cut at `n` bytes. */
static inline __attribute__((unused)) ssize_t fastc_fs_describe(int code, void *buf, size_t n) {
    char tmp[256];
#if defined(__GLIBC__) && defined(_GNU_SOURCE)
    const char *text = strerror_r(code, tmp, sizeof tmp);
#else
    const char *text = strerror_r(code, tmp, sizeof tmp) == 0 ? tmp : "Unknown error";
#endif
    size_t len = strlen(text);
    if (len > n) len = n;
    memcpy(buf, text, len);
    return (ssize_t)len;
}

static inline __attribute__((unused)) int fastc_fs_error(void) {
    return errno;
}
