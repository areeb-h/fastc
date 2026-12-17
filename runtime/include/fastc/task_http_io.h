/* Linux experimental HTTP transport primitives. Borrowed fd and buffers.
 * No allocation, blocking, implicit close or parser semantics.
 * One syscall per turn (including EINTR); caller controls fairness.
 */
#ifndef FASTC_TASK_HTTP_IO_H
#define FASTC_TASK_HTTP_IO_H
#include <sys/socket.h>
#include <errno.h>
#include <stddef.h>
#include <stdint.h>

typedef enum { FC_HTTP_IO_DONE, FC_HTTP_IO_PROGRESS, FC_HTTP_IO_WAIT,
               FC_HTTP_IO_EOF, FC_HTTP_IO_RETRY, FC_HTTP_IO_ERROR } FcHttpIo;
typedef struct { size_t offset; int error; } FcHttpCursor;

static inline FcHttpIo fc_http_send(int fd,const void *data,size_t len,FcHttpCursor *c) {
    if (!c) return FC_HTTP_IO_ERROR;
    if (c->offset>len || (!data && len)) { c->error=EINVAL; return FC_HTTP_IO_ERROR; }
    c->error=0;
    if (c->offset==len) return FC_HTTP_IO_DONE;
    size_t remaining=len-c->offset;
    if (remaining>65536) remaining=65536;
    ssize_t n=send(fd,(const unsigned char *)data+c->offset,remaining,MSG_DONTWAIT|MSG_NOSIGNAL);
    if (n>0) {
        c->offset+=(size_t)n;
        return c->offset==len?FC_HTTP_IO_DONE:FC_HTTP_IO_PROGRESS;
    }
    if (!n) { c->error=EIO; return FC_HTTP_IO_ERROR; }
    if (errno==EAGAIN || errno==EWOULDBLOCK) return FC_HTTP_IO_WAIT;
    if (errno==EINTR) return FC_HTTP_IO_RETRY;
    c->error=errno;
    return FC_HTTP_IO_ERROR;
}

static inline FcHttpIo fc_http_recv(int fd,void *data,size_t cap,FcHttpCursor *c) {
    if (!c) return FC_HTTP_IO_ERROR;
    if (c->offset>cap || (!data && cap)) { c->error=EINVAL; return FC_HTTP_IO_ERROR; }
    c->error=0;
    if (c->offset==cap) return FC_HTTP_IO_DONE;
    size_t remaining=cap-c->offset;
    if (remaining>65536) remaining=65536;
    ssize_t n=recv(fd,(unsigned char *)data+c->offset,remaining,MSG_DONTWAIT);
    if (n>0) {
        c->offset+=(size_t)n;
        return c->offset==cap?FC_HTTP_IO_DONE:FC_HTTP_IO_PROGRESS;
    }
    if (!n) return FC_HTTP_IO_EOF;
    if (errno==EAGAIN || errno==EWOULDBLOCK) return FC_HTTP_IO_WAIT;
    if (errno==EINTR) return FC_HTTP_IO_RETRY;
    c->error=errno;
    return FC_HTTP_IO_ERROR;
}

/* Caller must bound the number and lifetime of rejected connections.
 * Close after completion or failure; never reuse this connection. */
static inline FcHttpIo fc_http_send_overload(int fd,FcHttpCursor *c) {
    static const char response[]="HTTP/1.1 503 Service Unavailable\r\n"
        "Retry-After: 1\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
    return fc_http_send(fd,response,sizeof response-1,c);
}
#endif
