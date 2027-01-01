# Built from the root of the repository: `docker build -f benchmarks/athenna/Dockerfile .`
FROM rust:1-slim-trixie AS build
RUN apt-get update && apt-get install -y --no-install-recommends wrk \
  && cargo install --locked cargo-pgo
WORKDIR /src
COPY . .
RUN rustup component add llvm-tools
# The profile that the guide recommends for production. Here and not in the `Cargo.toml` of the
# repository, where it would change every other program.
ENV CARGO_PROFILE_RELEASE_LTO=true CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1
# A short run that shows the compiler which code is busy, and then the program of production.
RUN cargo pgo build -- -p bench
RUN printf 'wrk.method = "POST"\nwrk.body = [[{"name":"Notebook","email":"ana@example.com","quantity":2}]]\nwrk.headers["Content-Type"] = "application/json"\n' > /write.lua \
  && { APP_ENV=production APP_KEY=only-for-the-benchmark-32-letter APP_URL=http://127.0.0.1 \
    HOST=0.0.0.0 PORT=8080 LOG_HTTP=false timeout 25 target/*/release/bench serve & } \
  && sleep 2 \
  && wrk -t2 -c20 -d10s http://127.0.0.1:8080/orders/7 \
  && wrk -t2 -c20 -d10s -s /write.lua http://127.0.0.1:8080/orders/7/items \
  && wait
RUN cargo pgo optimize build -- -p bench \
  && sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1 > /version

FROM debian:trixie-slim
WORKDIR /app
ENV APP_ENV=production APP_KEY=only-for-the-benchmark-32-letter APP_URL=http://127.0.0.1 \
  HOST=0.0.0.0 PORT=8080 LOG_HTTP=false
COPY --from=build /version /version
COPY --from=build /src/target/*/release/bench /bench
CMD ["/bench", "serve"]
