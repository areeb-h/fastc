# The build image

`docker/Dockerfile` makes the image people start their own Dockerfile from:
the compiler, a C compiler (GCC), musl and SQLite, on Alpine Linux. A program
built in it is one static file, so what they ship is `FROM scratch`.

```sh
docker build -f docker/Dockerfile -t z27 .
```

- **One pinned base.** Rust's official Alpine image builds the compiler, and
  the same image without Rust is the system it runs on. Nothing is installed
  while building.
- **`docker/cc`** is the C compiler as fastc calls it: static, stripped, and
  built for size (`-Os`). That can cost speed in programs that calculate a lot.
  `CC=gcc` gives fastc's usual settings and a program that needs musl beside it.
- **`docker/first.fc`** is tested and built inside the image as its last step,
  so an image that can't do that is never made.

## What it doesn't have

- **PostgreSQL's client library.** A program that uses `std.postgres` can't be
  built in it.
- **Git.** `apk add git` first, if `fastc.toml` has git dependencies.
- **A home for other users.** It builds as root. With another `USER`, set
  `HOME` to a folder that user can write to, such as `/tmp`.

## Publishing

`.github/workflows/image.yml`, started by hand on `main` with the version of a
release, builds that release's source with today's recipe. A version is given
once and never changes. `latest` is the newest release. Names like
`build-123-1` are from single runs; don't use them.

The image goes out with a signed record of the run that built it:

```sh
gh attestation verify oci://ghcr.io/areeb-h/z27:0.3.3 --repo areeb-h/fastc
```

It names the commit of the recipe. The commit of the compiler's source is in
the image's label `org.opencontainers.image.revision`.

A fault in GCC, musl or SQLite is cured by a new Z27 release with a newer base
image, as versions never change. Build your program again with it: musl and
SQLite are inside the program.

## Licences

Z27's own licence is beside this file in the image, in
`/usr/share/licenses/z27/`. The image also holds other people's software under
their own terms, among them GCC and binutils (GPL-3.0; it doesn't reach the
programs they compile), GMP, MPFR and MPC (LGPL-3.0), musl (MIT), BusyBox and
apk-tools (GPL-2.0), OpenSSL (Apache-2.0), zlib (zlib licence) and SQLite (public domain).
Alpine publishes the source of its packages at
<https://gitlab.alpinelinux.org/alpine/aports>.

A program built here contains musl. If you give it to others, include
[musl's copyright notice](https://git.musl-libc.org/cgit/musl/tree/COPYRIGHT).
