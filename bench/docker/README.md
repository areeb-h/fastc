# Docker images: Z27, Go and Rust

The same JSON server three times: `GET /hello/{name}` answers a greeting,
`GET /healthz` answers 204, SIGTERM stops it cleanly. Each final image is
`FROM scratch` and holds one self-contained program, run by user 65532.

| Image | Program | On disk | To download |
|---|---:|---:|---:|
| Z27 0.3.3, musl | 389 kB | 587 kB | 193 kB |
| Rust 1.97, axum 0.8, musl | 849 kB | 1.3 MB | 442 kB |
| Go 1.27.5, net/http | 6.6 MB | 9.5 MB | 2.86 MB |
| Z27 0.3.3 with SQLite built in (`z27-sqlite`) | | 4.63 MB | 1.56 MB |

Measured on 30 December 2026 on Linux x86-64 with Docker 29.1. "On disk" and
"to download" are what `docker images` shows as disk usage and content size.
Rust is built for size (`opt-level = "z"`, LTO, one codegen unit, no
unwinding, stripped), Go with `-trimpath -ldflags="-s -w"` and without cgo.
The Go and Rust programs were built outside Docker and copied into the
image, which gives the same final image as a build stage.

Memory in use, from `docker stats`, two CPUs and a limit of 128 MiB:

| Image | Just started | After 3,000 requests |
|---|---:|---:|
| Rust | 1.1 MiB | 1.1 MiB |
| Z27, one worker for each of the machine's four CPUs | 1.6 MiB | 1.5 MiB |
| Go | 2.1 MiB | 6.9 MiB |

Not measured: speed. The machine was busy, and musl's memory allocator can be
slower than glibc's, so measure your own program before you choose.

The Z27 programs are built in the image of [`docker/`](../../docker/README.md).
Until it is on ghcr.io, make it yourself first:

```sh
docker build -f docker/Dockerfile -t z27 .
docker build --build-arg Z27=z27 -t hello-z27 bench/docker/z27
docker run --rm -p 8080:8080 hello-z27
```
