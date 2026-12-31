FROM golang:1.26-alpine AS build
WORKDIR /src
COPY main.go ./
RUN go mod init bench \
  && go get github.com/gin-gonic/gin@v1.13.0 \
  && go mod tidy \
  && CGO_ENABLED=0 go build -ldflags='-s -w' -o /bench . \
  && go list -m -f '{{.Version}}' github.com/gin-gonic/gin | tr -d v > /version

FROM alpine:3
COPY --from=build /version /version
COPY --from=build /bench /bench
CMD ["/bench"]
