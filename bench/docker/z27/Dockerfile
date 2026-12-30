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
