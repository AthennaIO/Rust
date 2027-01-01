FROM rust:1-slim-trixie AS build
RUN apt-get update && apt-get install -y --no-install-recommends build-essential cmake pkg-config \
    wrk \
  && rustup component add llvm-tools && cargo install --locked cargo-pgo
WORKDIR /src
COPY . .
# A short run that shows the compiler which code is busy, and then the program of production.
RUN cargo pgo build
RUN printf 'wrk.method = "POST"\nwrk.body = [[{"name":"Notebook","email":"ana@example.com","quantity":2}]]\nwrk.headers["Content-Type"] = "application/json"\n' > /write.lua \
  && { APP_ENV=production APP_DEBUG=false APP_URL=http://127.0.0.1 \
    APP_KEY=base64:b25seS1mb3ItdGhlLWJlbmNobWFyay0zMi1sZXR0ZXI= SERVER_HOST=0.0.0.0 SERVER_PORT=8080 \
    timeout 25 target/*/release/bench-laravel-rust & } \
  && sleep 2 \
  && wrk -t2 -c20 -d10s http://127.0.0.1:8080/orders/7 \
  && wrk -t2 -c20 -d10s -s /write.lua http://127.0.0.1:8080/orders/7/items \
  && wait
RUN cargo pgo optimize \
  && sed -n '/^name = "laravel-rust"$/{n;s/version = "\(.*\)"/\1/p;}' Cargo.lock > /version

FROM debian:trixie-slim
WORKDIR /app
ENV APP_ENV=production APP_DEBUG=false APP_URL=http://127.0.0.1 \
  APP_KEY=base64:b25seS1mb3ItdGhlLWJlbmNobWFyay0zMi1sZXR0ZXI= \
  SERVER_HOST=0.0.0.0 SERVER_PORT=8080
COPY --from=build /version /version
COPY --from=build /src/target/*/release/bench-laravel-rust /bench
CMD ["/bench"]
