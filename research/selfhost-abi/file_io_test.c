#define _POSIX_C_SOURCE 200809L
#include "file_io.h"
#include <assert.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
int main(void) {
    char path[] = "/tmp/fastc-io-XXXXXX";
    int fd = mkstemp(path);
    assert(fd >= 0);
    assert(write(fd, "abc", 3) == 3);
    assert(close(fd) == 0);
    uint8_t out[4] = {0};
    size_t n = 99;
    assert(fc_io_read_v1((uint8_t *)path, strlen(path), out, 3, &n) == FC_IO_OK);
    assert(n == 3 && !memcmp(out, "abc", 3));
    assert(fc_io_read_v1((uint8_t *)path, strlen(path), out, 2, &n) == FC_IO_LIMIT && n == 0);
    assert(fc_io_read_v1((uint8_t *)path, strlen(path)+1, out, 3, &n) == FC_IO_INVALID && n == 0);
    assert(fc_io_read_v1((uint8_t *)path, strlen(path), NULL, 0, &n) == FC_IO_LIMIT && n == 0);
    assert(fc_io_read_v1((uint8_t *)path, strlen(path), out, 3, NULL) == FC_IO_INVALID);
    assert(fc_io_read_v1((uint8_t *)path, strlen(path), out, 8u*1024u*1024u+1u, &n) == FC_IO_LIMIT && n == 0);
    char linkpath[128];
    size_t len = strlen(path);
    assert(len + 6 < sizeof linkpath);
    memcpy(linkpath, path, len);
    memcpy(linkpath + len, ".link", 6);
    assert(symlink(path, linkpath) == 0);
    assert(fc_io_read_v1((uint8_t *)linkpath, strlen(linkpath), out, 3, &n) == FC_IO_SYSTEM && n == 0);
    assert(unlink(linkpath) == 0);
    assert(unlink(path) == 0);
    assert(fc_io_read_v1((uint8_t *)path, strlen(path), out, 3, &n) == FC_IO_SYSTEM && n == 0);
    return 0;
}
