# Build context: the repository root (see docker-compose.yml). Two stages: a release build of the node, then a slim image
# that holds only the binary, python3 and the demo scripts. Nothing from the host (keys, runtime state, target/) enters it.
FROM rust:1 AS build
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY src ./src
RUN cargo build --release --locked --bin talksphere

FROM debian:stable-slim
RUN apt-get update && apt-get install -y --no-install-recommends python3 ca-certificates \
    && rm -rf /var/lib/apt/lists/*
COPY --from=build /src/target/release/talksphere /usr/local/bin/talksphere
COPY demo/lib /demo
COPY interop/python/node_api_client.py /demo/node_api_client.py
WORKDIR /demo
ENV PYTHONUNBUFFERED=1 RUST_LOG=warn
# Node roots live in /data (a volume per container) and cross-container files in /shared (one shared volume).
VOLUME ["/data", "/shared"]
