# syntax=docker/dockerfile:1
# Bragnan manager image (ADR-0063, docs/operations/manager.md): the service that runs the closed list
# of actions an administrator starts from the interface (update, back up, install a part) with the
# install.sh of the install folder. It needs the container engine's CLI and Compose, and the
# programs install.sh uses (bash, curl, tar, age, sha256sum, awk).
#   docker build -f deploy/docker/manager.Dockerfile -t bragnan-manager .

ARG RUST_IMAGE=rust:1.100.1-trixie
ARG RUNTIME_IMAGE=debian:trixie-slim
ARG DOCKER_CLI_IMAGE=docker:29.10.2-cli
ARG GO_IMAGE=golang:1.27.5-trixie
# Compose is built here rather than taken from the CLI image: the latest release (v5.8.1) was built
# with Go 1.27.4 and golang.org/x/net 0.60.0, both with fixed HIGH vulnerabilities. Same source,
# pinned by commit, built with the fixed Go and x/net. Back to the CLI image's copy once a release
# ships with them (the image scan says so).
ARG COMPOSE_VERSION=v5.8.1
ARG COMPOSE_COMMIT=60046ef6022f64924562cb01806aaee0353ea5a1
ARG COMPOSE_X_NET=v0.64.0

FROM ${RUST_IMAGE} AS build
# The signed release list this build follows, and its key (H-003, docs/operations/updates.md):
# compiled in, so update checks need no setting. Empty: no update checks unless configured.
ARG BRAGNAN_DEFAULT_UPDATE_MANIFEST_URL=""
ARG BRAGNAN_DEFAULT_UPDATE_PUBLIC_KEY=""
WORKDIR /src
# How many crates to compile at once; cargo's own choice (every processor) when it is not given.
ARG CARGO_BUILD_JOBS
COPY . .
RUN --mount=type=cache,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,target=/src/target,sharing=locked \
    set -eu; \
    cargo build --release --locked -p bragnan-manager; \
    mkdir -p /out; \
    cp target/release/bragnan-manager /out/

# The Docker CLI is a static binary: taken from the official image.
FROM ${DOCKER_CLI_IMAGE} AS docker-cli

FROM ${GO_IMAGE} AS compose
ARG COMPOSE_VERSION
ARG COMPOSE_COMMIT
ARG COMPOSE_X_NET
WORKDIR /src/compose
RUN set -eu; \
    git init -q .; \
    git remote add origin https://github.com/docker/compose.git; \
    git fetch -q --depth 1 origin "$COMPOSE_COMMIT"; \
    git checkout -q FETCH_HEAD; \
    go get "golang.org/x/net@$COMPOSE_X_NET"; \
    go mod tidy; \
    CGO_ENABLED=0 go build -trimpath -tags e2e \
      -ldflags "-s -w -X github.com/docker/compose/v5/internal.Version=$COMPOSE_VERSION" \
      -o /out/docker-compose ./cmd; \
    /out/docker-compose version

FROM ${RUNTIME_IMAGE}
# upgrade: the Debian security fixes published since the base image was built.
# The date is part of the layer, so that a build cache never keeps yesterday's packages.
ARG UPDATES_OF=""
RUN apt-get update \
    && apt-get upgrade -y \
    && apt-get install -y --no-install-recommends ca-certificates tini bash curl tar gzip age \
       coreutils gawk sed \
    && rm -rf /var/lib/apt/lists/*
COPY --from=docker-cli /usr/local/bin/docker /usr/local/bin/docker
COPY --from=compose /out/docker-compose /usr/local/libexec/docker/cli-plugins/docker-compose
COPY --from=build /out/ /usr/local/bin/
ENV BRAGNAN_MANAGER_BIND=0.0.0.0:8097 \
    BRAGNAN_LOG_FORMAT=json
EXPOSE 8097
# Runs as the user compose.yml gives it (root by default, with the engine's group): install.sh
# writes the install folder, which root owns.
ENTRYPOINT ["/usr/bin/tini", "--"]
CMD ["bragnan-manager"]
