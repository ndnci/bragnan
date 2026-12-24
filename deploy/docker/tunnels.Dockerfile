# syntax=docker/dockerfile:1
# Bragnan tunnels (ADR-0137, docs/guide/ways-out.md): keeps the WireGuard and Tailscale tunnels of the
# ways out open, for the server alone. Everything runs in user space: no root, no capability, no network
# device, so that it needs nothing from the machine. Every downloaded program is pinned by its digest.
# Multi-arch (amd64, arm64).
#   docker build -f deploy/docker/tunnels.Dockerfile -t bragnan-tunnels .

ARG RUST_IMAGE=rust:1.100.1-trixie
ARG RUNTIME_IMAGE=debian:trixie-slim
ARG TAILSCALE_IMAGE=tailscale/tailscale:v1.106.6@sha256:b6f00ab1c0a8423591e587847c58ac21f64c043fc644a161a7f85791dbd94f45

FROM ${RUST_IMAGE} AS build
WORKDIR /src
# How many crates to compile at once; cargo's own choice (every processor) when it is not given.
ARG CARGO_BUILD_JOBS
COPY . .
RUN --mount=type=cache,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,target=/src/target,sharing=locked \
    set -eu; \
    cargo build --release --locked -p bragnan-tunnels; \
    mkdir -p /out; \
    cp target/release/bragnan-tunnels /out/

FROM ${TAILSCALE_IMAGE} AS tailscale

FROM ${RUNTIME_IMAGE} AS wireproxy
ARG TARGETARCH
ARG WIREPROXY_VERSION=1.1.3
ARG WIREPROXY_SHA256_AMD64=e88c1d090740373fc606c1bafd81d9a5eadc642cce5667616e20e9d7a444f51c
ARG WIREPROXY_SHA256_ARM64=370e00bd2167960d1ecd1c3c1439715bbaa94a0a110a2040468670c9af6021b6
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /out
RUN set -eu; \
    arch="${TARGETARCH:-amd64}"; \
    case "$arch" in \
      amd64) sum="${WIREPROXY_SHA256_AMD64}" ;; \
      arm64) sum="${WIREPROXY_SHA256_ARM64}" ;; \
      *) echo "unsupported architecture $arch"; exit 1 ;; \
    esac; \
    curl -fsSL -o wireproxy.tar.gz "https://github.com/windtf/wireproxy/releases/download/v${WIREPROXY_VERSION}/wireproxy_linux_$arch.tar.gz"; \
    echo "$sum  wireproxy.tar.gz" | sha256sum -c -; \
    tar -xzf wireproxy.tar.gz wireproxy; \
    rm wireproxy.tar.gz

FROM ${RUNTIME_IMAGE}
# upgrade: the Debian security fixes published since the base image was built.
# The date is part of the layer, so that a build cache never keeps yesterday's packages.
ARG UPDATES_OF=""
RUN apt-get update \
    && apt-get upgrade -y \
    && apt-get install -y --no-install-recommends ca-certificates tini \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --user-group --home-dir /var/lib/bragnan-tunnels --create-home bragnan-tunnels \
    && install -d -o 10001 -g 10001 -m 0700 /var/lib/bragnan-tunnels /run/bragnan-tunnels
COPY --from=tailscale /usr/local/bin/tailscaled /usr/local/bin/tailscale /usr/local/bin/
COPY --from=wireproxy /out/wireproxy /usr/local/bin/wireproxy
COPY --from=build /out/ /usr/local/bin/
COPY deploy/docker/tunnels/licenses/ /usr/share/doc/bragnan-tunnels/
ENV BRAGNAN_TUNNELS_BIND=0.0.0.0:8098 \
    BRAGNAN_LOG_FORMAT=json
USER 10001:10001
EXPOSE 8098
HEALTHCHECK --interval=30s --timeout=5s --start-period=10s --retries=3 CMD ["bragnan-tunnels", "check"]
ENTRYPOINT ["/usr/bin/tini", "--"]
CMD ["bragnan-tunnels"]
