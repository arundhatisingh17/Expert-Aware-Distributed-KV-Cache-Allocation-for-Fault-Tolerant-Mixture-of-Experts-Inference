FROM rust:1.100-bookworm AS build
RUN apt-get update && apt-get install -y --no-install-recommends protobuf-compiler
WORKDIR /app
COPY Cargo.toml Cargo.lock ./
RUN mkdir src && echo 'fn main() {}' > src/main.rs && cargo fetch --locked
COPY build.rs .
COPY proto proto
COPY src src
RUN cargo build --locked --release

FROM debian:bookworm-slim
RUN mkdir /data && chown 10001:10001 /data
COPY --from=build /app/target/release/edge-raft-store /usr/local/bin/edge
USER 10001:10001
ENV EDGE_DIR=/data
ENTRYPOINT ["edge"]
