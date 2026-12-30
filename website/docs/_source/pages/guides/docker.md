---
title: Docker and deployment
description: Put a Z27 server in a Docker image of a few hundred kilobytes, run it locked down, and see how the image compares with Go and Rust.
---
A Z27 server compiles to one program, so its image needs nothing else: no shell, no package manager, no runtime. The one below is a **111 kB** download.

:::warning Don't use it in production yet
Z27 is experimental. Use this guide for trials, demos and internal tools you can afford to lose. [How secure is Z27?](../reference/security.html) says why.
:::

## The program

Two addresses: one that greets, and one that says the server is up.

@example guides/docker.fc test

## The Dockerfile

Save the program as `main.fc` and this beside it as `Dockerfile`:

```dockerfile
FROM ghcr.io/areeb-h/z27:0.3.3 AS build
COPY . .
RUN fastc test main.fc
RUN fastc build main.fc -o /server

FROM scratch
COPY --from=build /server /server
USER 65532
EXPOSE 8080
ENTRYPOINT ["/server"]
```

The first stage is a workshop. It runs your tests, so a program that fails them never becomes an image, and it is thrown away. The second stage starts empty and takes only the finished program.

The workshop is Z27's own image: the compiler, a C compiler and SQLite on Alpine Linux, a 59 MB download. There is nothing to install, so the first build is nearly as quick as the next one. Always write the version. `latest` exists, but it changes under you.

## Build it and run it

```sh
$ docker build -t hello .
$ docker run --rm -p 8080:8080 hello
$ curl localhost:8080/hello/Ada
{"message":"Hello, Ada!"}
```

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

The build image has SQLite ready, and it goes into your one file too. The only difference is a folder to keep the database in:

```dockerfile
FROM ghcr.io/areeb-h/z27:0.3.3 AS build
COPY . .
RUN fastc test main.fc
RUN fastc build main.fc -o /server && mkdir /data

FROM scratch
COPY --from=build /server /server
COPY --from=build --chown=65532:65532 /data /data
USER 65532
VOLUME /data
EXPOSE 8080
ENTRYPOINT ["/server", "--db", "/data/todos.db"]
```

```sh
$ docker build -t todos .
$ docker run -d -p 8080:8080 --read-only --cap-drop ALL -v todos:/data todos
```

That is the [to-do API](http.html) with its database engine, as a **564 kB** download. The volume keeps the data when the container is replaced.

A program that uses PostgreSQL needs the system's `libpq`, which this build image doesn't have. Build that one with an [installed Z27](../getting-started/install.html) and `libpq-dev`, and run it on a system that has `libpq5`.

## Next to Go and Rust

The same server in each language, each as one self-contained program in an empty image:

| | Program | Image to download | Memory at rest | After 3,000 requests |
|---|---:|---:|---:|---:|
| **Z27** 0.3.3 | 217 kB | **111 kB** | 1.3 MiB | 2.0 MiB |
| **Rust** 1.97, axum | 849 kB | 442 kB | **1.1 MiB** | **1.1 MiB** |
| **Go** 1.27.5, net/http | 6.6 MB | 2.86 MB | 2.1 MiB | 6.9 MiB |

Z27's image is a quarter of Rust's and a twenty-fifth of Go's. Rust uses the least memory. Rust was built for size, not with its defaults, which give a larger program.

What it means in practice:

- **All three can ship in an empty image**, so all three avoid the packages, and the security notices, that come with a full system.
- **Small images start sooner on a new machine**, because there is less to fetch. Between 111 kB and 2.86 MB you'll rarely notice; against an image of 100 MB or more you will.
- **Go and Rust are far ahead in what surrounds them:** years of production use, scanners that read what's inside a program, and ARM. Z27's compiler runs on Linux x86-64 only today, so an ARM server needs another language for now.
- **After a change, Go builds faster** once its build cache is set up. Z27 compiles its web library again each time.

Measured on 30 December 2026. The programs, Dockerfiles and exact conditions are in [bench/docker](https://github.com/areeb-h/fastc/tree/main/bench/docker). Speed wasn't measured here.
