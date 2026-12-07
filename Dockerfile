# The TalkSphere server image. It initializes a node on first start and then serves it; see docs_user/server.md.
#   docker build -t talksphere .
#   docker run -d --name talksphere -p 7000:7000 -v talksphere:/data talksphere
FROM rust:1-trixie AS build
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY src ./src
RUN cargo build --release --locked --bin talksphere

FROM debian:trixie-slim
COPY --from=build /src/target/release/talksphere /usr/local/bin/talksphere
COPY --chmod=755 docker/entrypoint.sh /usr/local/bin/entrypoint
COPY --chmod=755 docker/ctl.sh /usr/local/bin/ctl
# The node runs as an unprivileged user that owns its data; a new named volume inherits this ownership.
RUN useradd --system --uid 10001 --home-dir /data talksphere \
    && install -d -o talksphere -g talksphere -m 700 /data
USER talksphere
VOLUME ["/data"]
EXPOSE 7000
HEALTHCHECK --interval=30s --timeout=10s --start-period=10s CMD ctl status >/dev/null || exit 1
ENTRYPOINT ["entrypoint"]
