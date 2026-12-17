# syntax=docker/dockerfile:1
# Bragnan manager image (ADR-0063, docs/operations/manager.md): the service that runs the closed list
# of actions an administrator starts from the interface (update, back up, install a part) with the
# install.sh of the install folder. It needs the container engine's CLI and Compose, and the
# programs install.sh uses (bash, curl, tar, age, sha256sum, awk).
#   docker build -f deploy/docker/manager.Dockerfile -t bragnan-manager .

ARG RUST_IMAGE=rust:1.100.1-trixie
ARG RUNTIME_IMAGE=debian:trixie-slim
ARG DOCKER_CLI_IMAGE=docker:29.10.2-cli

FROM ${RUST_IMAGE} AS build
# The signed release list this build follows, and its key (H-003, docs/operations/updates.md):
# compiled in, so update checks need no setting. Empty: no update checks unless configured.
ARG BRAGNAN_DEFAULT_UPDATE_MANIFEST_URL=""
ARG BRAGNAN_DEFAULT_UPDATE_PUBLIC_KEY=""
WORKDIR /src
COPY . .
RUN --mount=type=cache,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,target=/src/target,sharing=locked \
    set -eu; \
    cargo build --release --locked -p bragnan-manager; \
    mkdir -p /out; \
    cp target/release/bragnan-manager /out/

# The Docker CLI and its Compose plugin are static binaries: taken from the official image.
FROM ${DOCKER_CLI_IMAGE} AS docker-cli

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
COPY --from=docker-cli /usr/local/libexec/docker/cli-plugins/docker-compose \
     /usr/local/libexec/docker/cli-plugins/docker-compose
COPY --from=build /out/ /usr/local/bin/
ENV BRAGNAN_MANAGER_BIND=0.0.0.0:8097 \
    BRAGNAN_LOG_FORMAT=json
EXPOSE 8097
# Runs as the user compose.yml gives it (root by default, with the engine's group): install.sh
# writes the install folder, which root owns.
ENTRYPOINT ["/usr/bin/tini", "--"]
CMD ["bragnan-manager"]
