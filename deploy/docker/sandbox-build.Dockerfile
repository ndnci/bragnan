# syntax=docker/dockerfile:1
# Bragnan app build image (ADR-0032): compiles an app written by the assistant to WebAssembly and
# runs its tests, in the code sandbox. Rust, the wasm32 target, the Bragnan Rust SDK and its
# dependencies, vendored: builds never use the network. The controller starts it as `nobody`,
# read-only, without network or capabilities, when BRAGNAN_SANDBOX_BUILD_IMAGE names it.
#   docker build -f deploy/docker/sandbox-build.Dockerfile -t bragnan-sandbox-build .

ARG RUST_IMAGE=rust:1.101.0-slim-trixie
FROM ${RUST_IMAGE}
RUN rustup target add wasm32-unknown-unknown \
    && rm -rf /usr/local/rustup/toolchains/*/share/doc
COPY sdk/rust/Cargo.toml /opt/bragnan-app/sdk/Cargo.toml
COPY sdk/rust/src/ /opt/bragnan-app/sdk/src/
COPY deploy/app-build/template/ /opt/bragnan-app/template/
COPY deploy/app-build/cargo-config.toml /opt/bragnan-app/cargo-config.toml
# Vendor the fixed dependencies (the only download, at image build time, checked against the
# lock file), then warm a build of both targets so an app build compiles only its own code.
RUN set -eu; \
    cd /opt/bragnan-app/template; \
    cargo vendor --locked --versioned-dirs /opt/bragnan-app/vendor > /dev/null; \
    mkdir -p /work /opt/bragnan-app/home; \
    cp /opt/bragnan-app/cargo-config.toml /opt/bragnan-app/home/config.toml; \
    export CARGO_HOME=/opt/bragnan-app/home; \
    cargo test --locked --offline --no-run -q; \
    cargo build --locked --offline --release --target wasm32-unknown-unknown -q; \
    find /work/target -depth \( -path '*/build/app' -o -name 'app-*' -o -name 'libapp-*' -o -name 'app.*' \
        -o -name incremental \) -exec rm -rf {} +; \
    mv /work/target /opt/bragnan-app/target; \
    chmod -R a+rX /opt/bragnan-app
# upgrade: the Debian security fixes published since the base image was built. After what is long to build, which does not
# depend on them. The date is part of the layer, so that a build cache never keeps yesterday's packages.
ARG UPDATES_OF=""
RUN apt-get update \
    && apt-get upgrade -y \
    && rm -rf /var/lib/apt/lists/*
COPY deploy/docker/sandbox-build.sh /usr/local/bin/bragnan-run
COPY deploy/app-build/build.sh /usr/local/lib/bragnan/app-build.sh
RUN chmod 0755 /usr/local/bin/bragnan-run && chmod 0644 /usr/local/lib/bragnan/app-build.sh
USER 65534:65534
WORKDIR /work
CMD ["/usr/local/bin/bragnan-run"]
