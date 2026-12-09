# syntax=docker/dockerfile:1

FROM rust:1.85-bookworm AS builder
WORKDIR /workspace

COPY sync-protocol ./sync-protocol
COPY sync-server ./sync-server

WORKDIR /workspace/sync-server
RUN cargo build --release --locked || cargo build --release

FROM debian:bookworm-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && useradd -r -u 10001 -m onememo

WORKDIR /app
COPY --from=builder /workspace/sync-server/target/release/onememo-sync-server /usr/local/bin/onememo-sync-server
RUN mkdir -p /data && chown -R onememo:onememo /data

USER onememo
ENV BIND_ADDR=0.0.0.0:8787
ENV DATA_DIR=/data
ENV RUST_LOG=info

VOLUME ["/data"]
EXPOSE 8787

ENTRYPOINT ["/usr/local/bin/onememo-sync-server"]
