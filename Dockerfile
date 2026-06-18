# Base images are pinned by multi-arch manifest-list digest for reproducible,
# supply-chain protected builds. Refresh a digest with:
#   docker buildx imagetools inspect rust:1.83-bookworm
#   docker buildx imagetools inspect debian:bookworm-slim
FROM rust:1.83-bookworm@sha256:a45bf1f5d9af0a23b26703b3500d70af1abff7f984a7abef5a104b42c02a292b AS planner

RUN cargo install cargo-chef --version 0.1.71 --locked
WORKDIR /src
COPY . .
RUN cargo chef prepare --recipe-path recipe.json

FROM rust:1.83-bookworm@sha256:a45bf1f5d9af0a23b26703b3500d70af1abff7f984a7abef5a104b42c02a292b AS builder

RUN cargo install cargo-chef --version 0.1.71 --locked
WORKDIR /src
# Build dependencies from the cargo-chef recipe first so they land in an image
# layer that stays cached across source-only changes (recipe.json is
# content-addressed: it only changes when manifests or Cargo.lock change).
# rust-toolchain.toml and .cargo/config.toml must be present so the cook uses
# the same toolchain and rustflags as the final build; otherwise the cooked
# dependency artifacts are fingerprint-invalidated and rebuilt.
COPY rust-toolchain.toml rust-toolchain.toml
COPY .cargo .cargo
COPY --from=planner /src/recipe.json recipe.json
RUN cargo chef cook --release --recipe-path recipe.json
COPY . .
RUN cargo build --release -p aiondb-server --bin aiondb

FROM debian:bookworm-slim@sha256:7b140f374b289a7c2befc338f42ebe6441b7ea838a042bbd5acbfca6ec875818

LABEL org.opencontainers.image.title="AionDB" \
      org.opencontainers.image.description="Local evaluation image for the AionDB database server" \
      org.opencontainers.image.licenses="BUSL-1.1" \
      org.opencontainers.image.source="https://github.com/ayoubnabil/aiondb" \
      org.opencontainers.image.documentation="https://github.com/ayoubnabil/aiondb/tree/main/packaging" \
      org.opencontainers.image.url="https://aiondb.xyz/"

RUN useradd --system --home /var/lib/aiondb --create-home --shell /usr/sbin/nologin aiondb \
    && apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates tini wget \
    && mkdir -p /var/lib/aiondb/data \
    && chown -R aiondb:aiondb /var/lib/aiondb \
    && rm -rf /var/lib/apt/lists/*

COPY --from=builder /src/target/release/aiondb /usr/local/bin/aiondb

# SECURITY NOTE: this image is for LOCAL EVALUATION only.
#
#   * No default bootstrap credentials are baked in. Operators MUST provide
#     AIONDB_BOOTSTRAP_USER and AIONDB_BOOTSTRAP_PASSWORD at `docker run` time.
#   * The container binds pgwire on 0.0.0.0 inside the container so that
#     `docker run -p 5432:5432` can reach it from the host. Because TLS is not
#     auto-provisioned, AIONDB_ALLOW_PLAINTEXT_PUBLIC=1 is set so the server
#     starts. Plaintext credentials and queries on 5432 are NOT acceptable for
#     production. To harden: bind to 127.0.0.1 (drop the publish flag and use
#     `docker exec`), or mount TLS cert+key and set AIONDB_PGWIRE_TLS_MODE=require
#     with AIONDB_PGWIRE_TLS_CERT_PATH / AIONDB_PGWIRE_TLS_KEY_PATH.
#   * AIONDB_ALLOW_UNENCRYPTED_STORAGE=1 means data is written to disk
#     unencrypted; mount an encrypted volume in production-like deployments.
ENV AIONDB_PGWIRE_LISTEN_ADDR=0.0.0.0:5432
ENV AIONDB_OBSERVABILITY_BIND=127.0.0.1
ENV AIONDB_OBSERVABILITY_PORT=9187
ENV AIONDB_STORAGE_DATA_DIR=/var/lib/aiondb/data
ENV AIONDB_STORAGE_BACKEND=durable
ENV AIONDB_PGWIRE_TLS_MODE=disable
ENV AIONDB_ALLOW_PLAINTEXT_PUBLIC=1
ENV AIONDB_ALLOW_UNENCRYPTED_STORAGE=true

VOLUME ["/var/lib/aiondb/data"]
EXPOSE 5432

HEALTHCHECK --interval=10s --timeout=3s --start-period=10s --retries=3 \
  CMD wget -q -O - http://127.0.0.1:9187/readyz >/dev/null || exit 1

USER aiondb
ENTRYPOINT ["tini", "--", "aiondb"]
CMD ["--data-dir", "/var/lib/aiondb/data", "--storage-backend", "durable"]
