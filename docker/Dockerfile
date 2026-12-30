# The image Z27 programs are built in: the compiler and everything it needs
# to turn a program into one static file. Build it from the repository's root:
#
#   docker build -f docker/Dockerfile -t z27 .
#
# Rust's own Alpine image already holds the C compiler and musl, so nothing
# is installed: one pinned base gives the whole image.
FROM rust:1-alpine@sha256:8d4d01b8a90fa378730b35ca7a07c6dae02c95a3b4ca5e4905807206f26ae997 AS build
WORKDIR /src
COPY . .
RUN cargo build --release --locked -p fastc --no-default-features \
 && strip -o /fastc target/release/fastc

# The same system without Rust, and without what a Z27 build never reads.
FROM rust:1-alpine@sha256:8d4d01b8a90fa378730b35ca7a07c6dae02c95a3b4ca5e4905807206f26ae997 AS system
RUN rm -rf /usr/local/cargo /usr/local/rustup \
 && cd /usr/lib \
 && rm -rf lib*tsan* liblsan* libhwasan* libgomp* libitm* libasan.a libubsan.a \
           gcc/*/*/plugin gcc/*/*/install-tools gcc/*/*/libcaf* gcc/*/*/libgcov.a \
 && rm -f /usr/bin/dwp /usr/bin/gcov* /usr/bin/lto-dump
# SQLite, for programs that import std.sqlite: it goes into their one file.
COPY crates/data/sqlite/sqlite3.c crates/data/sqlite/sqlite3.h /tmp/
RUN cd /tmp \
 && gcc -Os -fPIE -ffunction-sections -fdata-sections -DSQLITE_OMIT_LOAD_EXTENSION -c sqlite3.c \
 && ar rcs /usr/lib/libsqlite3.a sqlite3.o \
 && mv sqlite3.h /usr/include/ \
 && rm sqlite3.*

FROM scratch
LABEL org.opencontainers.image.source="https://github.com/areeb-h/fastc" \
      org.opencontainers.image.description="Builds Z27 programs into one static file"
COPY --from=system / /
COPY --from=build /fastc /usr/local/bin/fastc
COPY docker/cc /usr/local/bin/cc
ENV CC=/usr/local/bin/cc
COPY LICENSE NOTICE docker/README.md /usr/share/licenses/z27/
# An image that can't test and build a server isn't finished.
COPY docker/first.fc /tmp/first/main.fc
RUN cd /tmp/first && fastc test main.fc && fastc build main.fc -o first && rm -rf /tmp/first /root/.cache
WORKDIR /app
