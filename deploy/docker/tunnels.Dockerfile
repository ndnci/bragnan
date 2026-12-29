# syntax=docker/dockerfile:1
# Bragnan tunnels (ADR-0137, docs/guide/ways-out.md): keeps the WireGuard and Tailscale tunnels of the
# ways out open, for the server alone. Everything runs in user space: no root, no capability, no network
# device, so that it needs nothing from the machine. Both programs are built here, each from the commit of its release.
# Multi-arch (amd64, arm64).
#   docker build -f deploy/docker/tunnels.Dockerfile -t bragnan-tunnels .

ARG RUST_IMAGE=rust:1.101.0-trixie
ARG RUNTIME_IMAGE=debian:trixie-slim
ARG GO_IMAGE=golang:1.27.5-trixie
# Built here rather than downloaded: the last releases (Tailscale v1.106.7, wireproxy v1.1.3) were built with a Go and a
# golang.org/x/net that have fixed HIGH vulnerabilities. Same sources, pinned by commit. Back to the released programs once
# they ship with the fixes (the image scan says so).
ARG TAILSCALE_VERSION=v1.106.7
ARG TAILSCALE_COMMIT=d2641f8fb86254fe12d145ff57e6846603ef0257
ARG WIREPROXY_VERSION=v1.1.3
ARG WIREPROXY_COMMIT=31a9a34498267d7fb8aeff05aba79d929b15eb39
ARG X_NET=v0.65.0
ARG X_CRYPTO=v0.62.0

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

FROM ${GO_IMAGE} AS programs
ARG TAILSCALE_VERSION
ARG TAILSCALE_COMMIT
ARG WIREPROXY_VERSION
ARG WIREPROXY_COMMIT
ARG X_NET
ARG X_CRYPTO
ENV CGO_ENABLED=0
WORKDIR /src
# The tag comes with the commit: Go writes its version in the program, and the image scan compares the known flaws with it.
RUN set -eu; \
    sources() { \
      git init -q "$1"; \
      git -C "$1" fetch -q --depth 1 "$2" "refs/tags/$3:refs/tags/$3"; \
      git -C "$1" checkout -q "$4"; \
      [ "$(git -C "$1" rev-parse "$3^{commit}")" = "$4" ]; \
      cd "$1"; \
      go get "golang.org/x/net@$X_NET" "golang.org/x/crypto@$X_CRYPTO"; \
    }; \
    mkdir -p /out; \
    (sources tailscale https://github.com/tailscale/tailscale.git "$TAILSCALE_VERSION" "$TAILSCALE_COMMIT"; \
      v="${TAILSCALE_VERSION#v}"; \
      go build -mod=mod -trimpath -o /out/ \
        -ldflags "-s -w -X tailscale.com/version.longStamp=$v -X tailscale.com/version.shortStamp=$v -X tailscale.com/version.gitCommitStamp=$TAILSCALE_COMMIT" \
        ./cmd/tailscale ./cmd/tailscaled); \
    (sources wireproxy https://github.com/windtf/wireproxy.git "$WIREPROXY_VERSION" "$WIREPROXY_COMMIT"; \
      go build -mod=mod -trimpath -o /out/ -ldflags "-s -w -X main.version=$WIREPROXY_VERSION" ./cmd/wireproxy); \
    /out/tailscale version; \
    /out/wireproxy --version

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
COPY --from=programs /out/ /usr/local/bin/
COPY --from=build /out/ /usr/local/bin/
COPY deploy/docker/tunnels/licenses/ /usr/share/doc/bragnan-tunnels/
ENV BRAGNAN_TUNNELS_BIND=0.0.0.0:8098 \
    BRAGNAN_LOG_FORMAT=json
USER 10001:10001
EXPOSE 8098
HEALTHCHECK --interval=30s --timeout=5s --start-period=10s --retries=3 CMD ["bragnan-tunnels", "check"]
ENTRYPOINT ["/usr/bin/tini", "--"]
CMD ["bragnan-tunnels"]
