FROM golang:1.26-alpine AS build
RUN apk add --no-cache wrk
WORKDIR /src
COPY main.go train.go ./
RUN go mod init bench \
  && go get github.com/gin-gonic/gin@v1.13.0 \
  && go mod tidy
# A short run that shows the compiler which code is busy: Go reads `default.pgo` by itself.
RUN CGO_ENABLED=0 go build -tags train -o bench-train . \
  && printf 'wrk.method = "POST"\nwrk.body = [[{"name":"Notebook","email":"ana@example.com","quantity":2}]]\nwrk.headers["Content-Type"] = "application/json"\n' > /write.lua \
  && { timeout 25 ./bench-train & } \
  && sleep 2 \
  && wrk -t2 -c20 -d10s http://127.0.0.1:8080/orders/7 \
  && wrk -t2 -c20 -d10s -s /write.lua http://127.0.0.1:8080/orders/7/items \
  && wait \
  && test -s default.pgo
RUN CGO_ENABLED=0 go build -ldflags='-s -w' -o /bench . \
  && go list -m -f '{{.Version}}' github.com/gin-gonic/gin | tr -d v > /version

FROM alpine:3
COPY --from=build /version /version
COPY --from=build /bench /bench
CMD ["/bench"]
