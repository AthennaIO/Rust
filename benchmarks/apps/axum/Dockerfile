FROM rust:1-slim-trixie AS build
WORKDIR /src
COPY . .
RUN cargo build --release \
  && sed -n '/^name = "axum"$/{n;s/version = "\(.*\)"/\1/p;}' Cargo.lock > /version

FROM debian:trixie-slim
COPY --from=build /version /version
COPY --from=build /src/target/release/bench-axum /bench
CMD ["/bench"]
