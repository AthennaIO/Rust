# What gives the load, and what measures the time to start.
FROM golang:1.26-alpine AS build
COPY ready.go /src/
RUN cd /src && CGO_ENABLED=0 go build -ldflags='-s -w' -o /ready ready.go

FROM alpine:3
RUN apk add --no-cache wrk curl
COPY --from=build /ready /tools/ready
COPY write.lua /tools/
