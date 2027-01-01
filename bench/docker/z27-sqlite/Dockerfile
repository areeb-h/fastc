ARG Z27=ghcr.io/areeb-h/z27:0.3.4
FROM $Z27 AS build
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
