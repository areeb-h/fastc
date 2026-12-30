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
- **`docker/cc`** is the C compiler as fastc calls it: static, stripped, built
  for size. Set `CC=gcc` for a program that has to use shared libraries.
- **`docker/first.fc`** is built once inside the image, so that the parts all
  programs share are already compiled.
- **Publishing** is `.github/workflows/image.yml`, started by hand with the
  version of a release. It builds that release's source.

The image holds other people's software under their own licences: GCC and
binutils (GPL-3.0, which doesn't reach the programs they compile), musl (MIT),
BusyBox (GPL-2.0), SQLite (public domain). Alpine publishes the sources of its
packages at <https://gitlab.alpinelinux.org/alpine/aports>.
