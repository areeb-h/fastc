# Native filesystem ABI v1

The native boundary is POSIX-only. Read and write accept byte paths without
embedded NUL, explicit lengths, and caller-owned buffers. Maximum payload
is 8 MiB. Status 0 means success, 1 invalid argument, 2 limit, 3 system error.
Read reports zero bytes on failure; buffer contents may have changed.
Write replaces the destination entry rather than following a final symlink.
Parent directories must be trusted. Concurrent modification is not a snapshot.
No durability guarantee or permission preservation.

Foreign pointers must be valid and nonoverlapping. These functions do not
expose Fastc runtime layouts. The write descriptor is marked close-on-exec;
concurrent fork/exec is not supported by this adapter.

Run `bash research/selfhost-abi/file_io_test.sh` for the native gate.

Language integration must translate status codes into typed failures, keep
buffer ownership inside the runtime, and preserve explicit I/O at call sites.
This is not yet a callable Fastc standard library.

Since 2026-12-14, Fastc programs read and write whole files through
`std.fs` ([ADR 0073](../../docs/adr/0073-std-fs-process.md)), a separate,
simpler shim with typed failures. This research ABI (bounded payloads,
replace-not-follow writes) is not what std.fs uses.
