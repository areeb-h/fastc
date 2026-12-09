# Loopback transport research

transport.c is an isolated Linux socket shim, not linked into Fastc yet.
Nonblocking close-on-exec IPv4 loopback listener, backlog 64, monotonic
absolute deadlines, bounded caller-owned read/write buffers, partial I/O,
EINTR/EAGAIN handling and SIGPIPE suppression. Caller owns descriptors,
must close exactly once, and must close after any partial-write failure.
No thread safety or descriptor lifetime enforcement yet. Deadline is a
polling bound, not a hard real-time guarantee. No TLS or public bind.

framing.fc scans CRLFCRLF incrementally with a cursor and four-state
automaton; it accepts a growing immutable prefix, not arbitrary chunks.
State must originate from the previous call, starting at (0,0); range
checks do not authenticate a forged state or changed prefix. Delimiter
detection is not validation: pass the exact head to parse_head, then
enforce declared body length, reject buffered surplus and close after
one response. No body reader, response writer or ABI bridge yet.

Deferred validation: compile both components, test every delimiter split,
32 KiB boundary, malformed heads, EOF, deadline, partial I/O, disconnect,
descriptor cleanup and binary bodies. No tests executed. Do not expose
this prototype to untrusted network traffic.
