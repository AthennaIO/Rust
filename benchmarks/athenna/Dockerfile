# Built from the root of the repository: `docker build -f benchmarks/athenna/Dockerfile .`
FROM rust:1-slim-trixie AS build
WORKDIR /src
COPY . .
# The profile that the guide recommends for production. Here and not in the `Cargo.toml` of the
# repository, where it would change every other program.
ENV CARGO_PROFILE_RELEASE_LTO=true CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1
RUN cargo build --release -p bench \
  && sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1 > /version

FROM debian:trixie-slim
WORKDIR /app
ENV APP_ENV=production APP_KEY=only-for-the-benchmark-32-letter APP_URL=http://127.0.0.1 \
  HOST=0.0.0.0 PORT=8080 LOG_HTTP=false
COPY --from=build /version /version
COPY --from=build /src/target/release/bench /bench
CMD ["/bench", "serve"]
