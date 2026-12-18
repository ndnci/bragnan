# syntax=docker/dockerfile:1
# Bragnan server image: the API (default command), the worker, the `bragnan` CLI and the code
# sandbox controller (`bragnan-sandbox`, ADR-0025).
#   docker build -f deploy/docker/server.Dockerfile -t bragnan-server .
# The worker and the CLI run local embedding models (ADR-0062) with ONNX Runtime, loaded at run
# time from the official release below; leave them out with --build-arg FEATURES=
# Where this version's release is, so the server can download the Python app runtime from it
# (ADR-0049): --build-arg BRAGNAN_REPOSITORY_URL=https://github.com/OWNER/NAME
# The app catalog the instance uses unless its configuration names another (ADR-0065):
#   --build-arg BRAGNAN_DEFAULT_APP_REGISTRY_URL=https://... \
#   --build-arg BRAGNAN_DEFAULT_APP_REGISTRY_PUBLIC_KEY=<base64 Ed25519 key>

ARG RUST_IMAGE=rust:1.100.1-trixie
ARG RUNTIME_IMAGE=debian:trixie-slim

# ONNX Runtime for the models of memory search: the official release, checked against its checksum.
FROM ${RUST_IMAGE} AS onnxruntime
ARG TARGETARCH
ARG ORT_VERSION=1.31.1
# sha256 of onnxruntime-linux-{x64,aarch64}-1.31.1.tgz, published on the release page.
ARG ORT_SHA256_AMD64=c849e36a1ef3e22d4ff217b9d1ce4a3cf5b9467b975610913ae959ad5b16bdc9
ARG ORT_SHA256_ARM64=5317505e2da99be65f8e2775ba3c2afd6d2961fd78aba1bd8f56159f48820c78
RUN set -eu; \
    case "${TARGETARCH:-amd64}" in \
      amd64) arch=x64; sum="$ORT_SHA256_AMD64" ;; \
      arm64) arch=aarch64; sum="$ORT_SHA256_ARM64" ;; \
      *) echo "unsupported architecture ${TARGETARCH}" >&2; exit 1 ;; \
    esac; \
    name="onnxruntime-linux-$arch-$ORT_VERSION"; \
    curl -fsSL "https://github.com/microsoft/onnxruntime/releases/download/v$ORT_VERSION/$name.tgz" -o /tmp/ort.tgz; \
    echo "$sum  /tmp/ort.tgz" | sha256sum -c -; \
    tar -C /tmp -xzf /tmp/ort.tgz; \
    mkdir -p /out/lib /out/doc; \
    cp "/tmp/$name/lib/libonnxruntime.so.$ORT_VERSION" /out/lib/libonnxruntime.so; \
    cp "/tmp/$name/LICENSE" "/tmp/$name/ThirdPartyNotices.txt" /out/doc/

FROM ${RUST_IMAGE} AS build
ARG FEATURES="local-embeddings"
ARG BRAGNAN_REPOSITORY_URL=""
ARG BRAGNAN_DEFAULT_APP_REGISTRY_URL=""
ARG BRAGNAN_DEFAULT_APP_REGISTRY_PUBLIC_KEY=""
# The signed release list this build follows, and its key (H-003, docs/operations/updates.md):
# compiled in, so update checks need no setting. Empty: no update checks unless configured.
ARG BRAGNAN_DEFAULT_UPDATE_MANIFEST_URL=""
ARG BRAGNAN_DEFAULT_UPDATE_PUBLIC_KEY=""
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
COPY --from=onnxruntime /out/lib/ /usr/local/lib/onnxruntime/
COPY --from=onnxruntime /out/doc/ /usr/share/doc/onnxruntime/
ENV ORT_DYLIB_PATH=/usr/local/lib/onnxruntime/libonnxruntime.so \
    BRAGNAN_STORAGE_DIR=/var/lib/bragnan \
    BRAGNAN_BIND_ADDR=0.0.0.0:8080 \
    BRAGNAN_LOG_FORMAT=json
WORKDIR /var/lib/bragnan
USER 10001:10001
EXPOSE 8080
HEALTHCHECK --interval=15s --timeout=3s --start-period=30s --retries=5 \
    CMD ["bragnan", "status", "--url", "http://127.0.0.1:8080"]
ENTRYPOINT ["/usr/bin/tini", "--"]
CMD ["bragnan-api"]
