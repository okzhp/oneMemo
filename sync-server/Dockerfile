# syntax=docker/dockerfile:1

FROM --platform=$BUILDPLATFORM rust:1-bookworm AS builder
ARG TARGETARCH
WORKDIR /workspace

RUN if [ "$TARGETARCH" = "arm64" ]; then \
      apt-get update \
      && apt-get install -y --no-install-recommends gcc-aarch64-linux-gnu libc6-dev-arm64-cross \
      && rm -rf /var/lib/apt/lists/* \
      && rustup target add aarch64-unknown-linux-gnu; \
    fi

COPY sync-protocol ./sync-protocol
COPY sync-server ./sync-server

WORKDIR /workspace/sync-server
RUN if [ "$TARGETARCH" = "arm64" ]; then \
      export CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER=aarch64-linux-gnu-gcc; \
      export CC_aarch64_unknown_linux_gnu=aarch64-linux-gnu-gcc; \
      export AR_aarch64_unknown_linux_gnu=aarch64-linux-gnu-ar; \
      (cargo build --release --target aarch64-unknown-linux-gnu --locked || cargo build --release --target aarch64-unknown-linux-gnu) \
      && cp target/aarch64-unknown-linux-gnu/release/onememo-sync-server /workspace/onememo-sync-server; \
    else \
      (cargo build --release --locked || cargo build --release) \
      && cp target/release/onememo-sync-server /workspace/onememo-sync-server; \
    fi

FROM debian:bookworm-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /app
COPY --from=builder /workspace/onememo-sync-server /usr/local/bin/onememo-sync-server
RUN mkdir -p /data

ENV BIND_ADDR=0.0.0.0:8787
ENV DATA_DIR=/data
ENV RUST_LOG=info

VOLUME ["/data"]
EXPOSE 8787

ENTRYPOINT ["/usr/local/bin/onememo-sync-server"]
