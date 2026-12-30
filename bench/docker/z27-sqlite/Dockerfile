FROM ubuntu:24.04 AS build
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates curl gcc libc6-dev libsqlite3-dev
ENV FASTC_VERSION=v0.3.3
RUN curl -fsSL https://raw.githubusercontent.com/areeb-h/fastc/$FASTC_VERSION/scripts/install.sh -o install.sh \
 && FASTC_BIN_DIR=/usr/local/bin sh install.sh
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
