ARG Z27=ghcr.io/areeb-h/z27:0.3.3
FROM $Z27 AS build
COPY . .
RUN fastc test main.fc
RUN fastc build main.fc -o /server

FROM scratch
COPY --from=build /server /server
USER 65532
EXPOSE 8080
ENTRYPOINT ["/server"]
