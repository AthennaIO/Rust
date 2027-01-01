FROM rust:1-slim-trixie AS build
RUN apt-get update && apt-get install -y --no-install-recommends wrk \
  && rustup component add llvm-tools && cargo install --locked cargo-pgo
WORKDIR /src
COPY . .
# A short run that shows the compiler which code is busy, and then the program of production.
RUN cargo pgo build
RUN printf 'wrk.method = "POST"\nwrk.body = [[{"name":"Notebook","email":"ana@example.com","quantity":2}]]\nwrk.headers["Content-Type"] = "application/json"\n' > /write.lua \
  && { timeout 25 target/*/release/bench-axum & } \
  && sleep 2 \
  && wrk -t2 -c20 -d10s http://127.0.0.1:8080/orders/7 \
  && wrk -t2 -c20 -d10s -s /write.lua http://127.0.0.1:8080/orders/7/items \
  && wait
RUN cargo pgo optimize \
  && sed -n '/^name = "axum"$/{n;s/version = "\(.*\)"/\1/p;}' Cargo.lock > /version

FROM debian:trixie-slim
COPY --from=build /version /version
COPY --from=build /src/target/*/release/bench-axum /bench
CMD ["/bench"]
