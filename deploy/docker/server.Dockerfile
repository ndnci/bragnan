# syntax=docker/dockerfile:1
# Bragnan server image: the API (default command), the worker, the `bragnan` CLI and the code
# sandbox controller (`bragnan-sandbox`, ADR-0025).
#   docker build -f deploy/docker/server.Dockerfile -t bragnan-server .
# Local embeddings (ONNX Runtime loaded at run time): --build-arg FEATURES=local-embeddings
# Where this version's release is, so the server can download the Python app runtime from it
# (ADR-0049): --build-arg BRAGNAN_REPOSITORY_URL=https://github.com/OWNER/NAME
# The app catalog the instance uses unless its configuration names another (ADR-0065):
#   --build-arg BRAGNAN_DEFAULT_APP_REGISTRY_URL=https://... \
#   --build-arg BRAGNAN_DEFAULT_APP_REGISTRY_PUBLIC_KEY=<base64 Ed25519 key>

ARG RUST_IMAGE=rust:1.100.1-trixie
ARG RUNTIME_IMAGE=debian:trixie-slim

FROM ${RUST_IMAGE} AS build
ARG FEATURES=""
ARG BRAGNAN_REPOSITORY_URL=""
ARG BRAGNAN_DEFAULT_APP_REGISTRY_URL=""
ARG BRAGNAN_DEFAULT_APP_REGISTRY_PUBLIC_KEY=""
WORKDIR /src
COPY . .
RUN --mount=type=cache,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,target=/src/target,sharing=locked \
    set -eu; \
    worker_features=""; cli_features=""; \
    if [ -n "$FEATURES" ]; then worker_features="--features bragnan-worker/$FEATURES"; cli_features="--features bragnan-cli/$FEATURES"; fi; \
    cargo build --release --locked -p bragnan-api; \
    cargo build --release --locked -p bragnan-worker $worker_features; \
    cargo build --release --locked -p bragnan-cli $cli_features; \
    cargo build --release --locked -p bragnan-sandbox; \
    mkdir -p /out; \
    cp target/release/bragnan-api target/release/bragnan-worker target/release/bragnan \
       target/release/bragnan-sandbox /out/

FROM ${RUNTIME_IMAGE}
# upgrade: the Debian security fixes published since the base image was built.
# The date is part of the layer, so that a build cache never keeps yesterday's packages.
ARG UPDATES_OF=""
RUN apt-get update \
    && apt-get upgrade -y \
    && apt-get install -y --no-install-recommends ca-certificates tini \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --user-group --home-dir /var/lib/bragnan --create-home bragnan
COPY --from=build /out/ /usr/local/bin/
ENV BRAGNAN_STORAGE_DIR=/var/lib/bragnan \
    BRAGNAN_BIND_ADDR=0.0.0.0:8080 \
    BRAGNAN_LOG_FORMAT=json
WORKDIR /var/lib/bragnan
USER 10001:10001
EXPOSE 8080
HEALTHCHECK --interval=15s --timeout=3s --start-period=30s --retries=5 \
    CMD ["bragnan", "status", "--url", "http://127.0.0.1:8080"]
ENTRYPOINT ["/usr/bin/tini", "--"]
CMD ["bragnan-api"]
