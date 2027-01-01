FROM rust:1-slim-trixie AS build
RUN apt-get update && apt-get install -y --no-install-recommends build-essential cmake pkg-config
WORKDIR /src
COPY . .
RUN cargo build --release \
  && sed -n '/^name = "laravel-rust"$/{n;s/version = "\(.*\)"/\1/p;}' Cargo.lock > /version

FROM debian:trixie-slim
WORKDIR /app
ENV APP_ENV=production APP_DEBUG=false APP_URL=http://127.0.0.1 \
  APP_KEY=base64:b25seS1mb3ItdGhlLWJlbmNobWFyay0zMi1sZXR0ZXI= \
  SERVER_HOST=0.0.0.0 SERVER_PORT=8080
COPY --from=build /version /version
COPY --from=build /src/target/release/bench-laravel-rust /bench
CMD ["/bench"]
