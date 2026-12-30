---
title: Docker and deployment
description: Put a Z27 server in a Docker image of a few hundred kilobytes, run it locked down, and see how the image compares with Go and Rust.
---
A Z27 server compiles to one program, so its image needs nothing else: no shell, no package manager, no runtime. The one below is a **193 kB** download.

:::warning Don't use it in production yet
Z27 is experimental. Use this guide for trials, demos and internal tools you can afford to lose. [How secure is Z27?](../reference/security.html) says why.
:::

## The program

Two addresses: one that greets, and one that says the server is up.

@example guides/docker.fc test

## The Dockerfile

Save the program as `main.fc` and this beside it as `Dockerfile`:

```dockerfile
# Build: a compiler, the C library to build in, and Z27.
FROM ubuntu:24.04 AS build
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates curl gcc libc6-dev musl-tools
ENV FASTC_VERSION=v0.3.3
RUN curl -fsSL https://raw.githubusercontent.com/areeb-h/fastc/$FASTC_VERSION/scripts/install.sh -o install.sh \
 && FASTC_BIN_DIR=/usr/local/bin sh install.sh
# Everything the program needs goes into its one file.
RUN printf '#!/bin/sh\nexec musl-gcc "$@" -static-pie -s\n' > /usr/local/bin/cc-static \
 && chmod +x /usr/local/bin/cc-static

WORKDIR /app
COPY . .
RUN fastc test main.fc
RUN CC=cc-static fastc build main.fc -o /server

# Ship: that file and nothing else.
FROM scratch
COPY --from=build /server /server
USER 65532:65532
EXPOSE 8080
ENTRYPOINT ["/server"]
```

The first stage is a workshop. It runs your tests, so a program that fails them never becomes an image, and it is thrown away. The second stage starts empty and takes only the finished program. Ubuntu 24.04 is in the workshop because it's the system Z27's releases are built and tested on; none of it is in what you ship.

## Build it and run it

```sh
$ docker build -t hello .
$ docker run --rm -p 8080:8080 hello
$ curl localhost:8080/hello/Ada
{"message":"Hello, Ada!"}
```

The first build downloads the tools, about 32 seconds of it on our test machine. Docker keeps that step, so after a change to your program only the tests and the build run again.

## Run it locked down

The program needs no privileges and writes no files, so take both away:

```sh
$ docker run -d --name hello -p 8080:8080 \
    --read-only --cap-drop ALL --security-opt no-new-privileges \
    --memory 128m --cpus 2 --pids-limit 64 hello
```

- **User:** the image runs as user 65532, never as root.
- **Stopping:** `docker stop` sends SIGTERM. The server stops taking requests and ends with status 0.
- **Health:** the image has no shell or `curl`, so let what runs it ask: point the HTTP probe of Kubernetes or your load balancer at `/healthz`.
- **Workers:** there is one process for each core of the machine, also when `--cpus` allows fewer. Add `--workers 2` at the end of the command to match.
- **Logs:** one JSON line for each request, on standard error, so `docker logs` shows them.
- **HTTPS:** the server speaks plain HTTP. Put a proxy such as Caddy, nginx or your cloud's load balancer in front.
- **Updates:** the C library is inside the program. To get its security fixes, build the image again with `--no-cache` and deploy it.

## With SQLite

SQLite can go into the program too. Three things change: install `libsqlite3-dev` in place of `musl-tools`, build with `gcc` in place of `musl-gcc`, and give the image a folder to keep the database in:

```dockerfile
# The C library and SQLite go into the program's one file.
RUN printf '#!/bin/sh\nexec gcc "$@" -static-pie -s\n' > /usr/local/bin/cc-static \
 && chmod +x /usr/local/bin/cc-static

WORKDIR /app
COPY . .
RUN fastc test main.fc
RUN CC=cc-static fastc build main.fc -o /server
RUN mkdir /data

FROM scratch
COPY --from=build /server /server
COPY --from=build --chown=65532:65532 /data /data
USER 65532:65532
VOLUME /data
EXPOSE 8080
ENTRYPOINT ["/server", "--db", "/data/todos.db"]
```

```sh
$ docker build -t todos .
$ docker run -d -p 8080:8080 --read-only --cap-drop ALL -v todos:/data todos
```

That is the [to-do API](http.html) with its database engine, as a **1.56 MB** download. The volume keeps the data when the container is replaced. This variant contains glibc, whose licence (LGPL) asks something of you if you give the program to others without its source; musl's (MIT) and SQLite's (public domain) don't.

A program that uses PostgreSQL needs the system's `libpq`. Ship that one on `ubuntu:24.04` with `libpq5` installed, and without the `cc-static` step.

## Next to Go and Rust

The same server in each language, each as one self-contained program in an empty image:

| | Program | Image to download | Memory at rest | After 3,000 requests |
|---|---:|---:|---:|---:|
| **Z27** 0.3.3 | 389 kB | **193 kB** | 1.6 MiB | 1.5 MiB |
| **Rust** 1.97, axum | 849 kB | 442 kB | **1.1 MiB** | **1.1 MiB** |
| **Go** 1.27.5, net/http | 6.6 MB | 2.86 MB | 2.1 MiB | 6.9 MiB |

Z27's image is less than half of Rust's and a fifteenth of Go's. Rust uses the least memory. Rust was built for size, not with its defaults, which give a larger program.

What it means in practice:

- **All three can ship in an empty image**, so all three avoid the packages, and the security notices, that come with a full system.
- **Small images start sooner on a new machine**, because there is less to fetch. Between 193 kB and 2.86 MB you'll rarely notice; against an image of 100 MB or more you will.
- **Go and Rust are far ahead in what surrounds them:** years of production use, scanners that read what's inside a program, official build images, and ARM. Z27's compiler runs on Linux x86-64 only today, so an ARM server needs another language for now.

Measured on 30 December 2026. The programs, Dockerfiles and exact conditions are in [bench/docker](https://github.com/areeb-h/fastc/tree/main/bench/docker). Speed wasn't measured here.
