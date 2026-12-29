# syntax=docker/dockerfile:1
# Bragnan server image: the API (default command), the worker, the `bragnan` CLI and the code
# sandbox controller (`bragnan-sandbox`, ADR-0025).
#   docker build -f deploy/docker/server.Dockerfile -t bragnan-server .
# Pull requests build it to install it and test it, with --build-arg PROFILE=release-quick: the same
# programs without link-time optimization, which is most of the time of this build (ADR-0130).
# The worker and the CLI run local embedding models (ADR-0062) with ONNX Runtime, loaded at run
# time from the official release below; leave them out with --build-arg FEATURES=
# Where this version's release is, so the server can download the Python app runtime from it
# (ADR-0049): --build-arg BRAGNAN_REPOSITORY_URL=https://github.com/OWNER/NAME
# The app catalog the instance uses unless its configuration names another (ADR-0065):
#   --build-arg BRAGNAN_DEFAULT_APP_REGISTRY_URL=https://... \
#   --build-arg BRAGNAN_DEFAULT_APP_REGISTRY_PUBLIC_KEY=<base64 Ed25519 key>

ARG RUST_IMAGE=rust:1.101.0-trixie
ARG RUNTIME_IMAGE=debian:trixie-slim
ARG FEATURES="local-embeddings"
# The profile of Cargo.toml the programs are compiled with: `release` for every published image.
ARG PROFILE=release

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

# What reads the sound of recordings and videos (ADR-0167): ffmpeg with the decoders of sound alone, no network, no
# playlist, no picture and nothing under the GPL. Its source is the official release, checked against its checksum,
# itself taken from the archive whose signature was verified (FCF986EA15E6E293A5644F10B4322F04D67658D8).
FROM ${RUST_IMAGE} AS ffmpeg
ARG FFMPEG_VERSION=9.1
ARG FFMPEG_SHA256=1a4d394ae63d190a526cd052eb4415c156b5c5e2df37efab41a7de0b8fde2433
COPY deploy/docker/ffmpeg-sound.sh /tmp/
RUN set -eu; \
    curl -fsSL "https://ffmpeg.org/releases/ffmpeg-$FFMPEG_VERSION.tar.xz" -o /tmp/ffmpeg.tar.xz; \
    echo "$FFMPEG_SHA256  /tmp/ffmpeg.tar.xz" | sha256sum -c -; \
    mkdir /tmp/ffmpeg; \
    tar -C /tmp/ffmpeg --strip-components=1 -xJf /tmp/ffmpeg.tar.xz; \
    cd /tmp/ffmpeg; \
    sh /tmp/ffmpeg-sound.sh; \
    mkdir -p /out/lib /out/doc; \
    install -m 0755 ffmpeg /out/lib/ffmpeg; \
    cp LICENSE.md COPYING.LGPLv2.1 /tmp/ffmpeg-sound.sh /out/doc/; \
    echo "https://ffmpeg.org/releases/ffmpeg-$FFMPEG_VERSION.tar.xz" >/out/doc/SOURCE

# The dependencies are compiled in a layer of their own (cargo-chef), which changes only with the
# manifests, the lock file or the toolchain: with a build cache, only Bragnan's own crates are left
# to compile. cargo-chef is the official release, checked against its checksum.
FROM ${RUST_IMAGE} AS chef
ARG TARGETARCH
ARG CARGO_CHEF_VERSION=0.1.78
# sha256 of cargo-chef-{x86_64,aarch64}-unknown-linux-gnu.tar.xz, published on the release page.
ARG CARGO_CHEF_SHA256_AMD64=70ef940ef90d04d122f0176fdb8d6c39069191b484a1eaa29b327370c2e1c3c0
ARG CARGO_CHEF_SHA256_ARM64=a47e13fba89c2895f5a5c3d0844acd2a5fd416eceb3a6f9dfb26e28155099f4e
RUN set -eu; \
    case "${TARGETARCH:-amd64}" in \
      amd64) arch=x86_64; sum="$CARGO_CHEF_SHA256_AMD64" ;; \
      arm64) arch=aarch64; sum="$CARGO_CHEF_SHA256_ARM64" ;; \
      *) echo "unsupported architecture ${TARGETARCH}" >&2; exit 1 ;; \
    esac; \
    name="cargo-chef-$arch-unknown-linux-gnu"; \
    curl -fsSL "https://github.com/LukeMathWalker/cargo-chef/releases/download/v$CARGO_CHEF_VERSION/$name.tar.xz" -o /tmp/chef.tar.xz; \
    echo "$sum  /tmp/chef.tar.xz" | sha256sum -c -; \
    tar -C /tmp -xJf /tmp/chef.tar.xz; \
    install -m 0755 "/tmp/$name/cargo-chef" /usr/local/cargo/bin/cargo-chef; \
    rm -rf /tmp/chef.tar.xz "/tmp/$name"
WORKDIR /src

# What the dependencies depend on: the manifests (without the workspace's version) and the lock file.
FROM chef AS recipe
COPY . .
RUN cargo chef prepare --recipe-path /recipe.json

# Everything that is compiled before Bragnan's own crates, as a stage of its own: images.yml builds
# it alone to keep, in the build cache, the dependencies of the profile pull requests use.
FROM chef AS deps
ARG FEATURES
ARG PROFILE
# How many crates to compile at once; cargo's own choice (every processor) when it is not given.
ARG CARGO_BUILD_JOBS
COPY --from=recipe /recipe.json /recipe.json
# The same three builds as below. The worker and the CLI share theirs: they have the same features,
# so Bragnan's crates are compiled once for both. The API and the sandbox controller stay apart, to
# carry only what they use.
RUN --mount=type=cache,target=/usr/local/cargo/registry,sharing=locked \
    set -eu; \
    features=""; \
    if [ -n "$FEATURES" ]; then features="--features bragnan-worker/$FEATURES,bragnan-cli/$FEATURES"; fi; \
    cook() { cargo chef cook --profile "$PROFILE" --locked --recipe-path /recipe.json "$@"; }; \
    cook -p bragnan-api; \
    cook -p bragnan-worker -p bragnan-cli $features; \
    cook -p bragnan-sandbox
# The JavaScript app runtime is a workspace of its own, built by crates/apps/build.rs in this folder,
# always with its own release profile.
COPY runtimes/js/ runtimes/js/
RUN --mount=type=cache,target=/usr/local/cargo/registry,sharing=locked \
    cargo build --release --locked --target wasm32-wasip1 --manifest-path runtimes/js/Cargo.toml \
      --target-dir "target/$PROFILE/js-runtime"

FROM deps AS build
ARG FEATURES
ARG PROFILE
ARG CARGO_BUILD_JOBS
# Declared after the dependencies, which do not read them: other values do not compile them again.
ARG BRAGNAN_REPOSITORY_URL=""
ARG BRAGNAN_DEFAULT_APP_REGISTRY_URL=""
ARG BRAGNAN_DEFAULT_APP_REGISTRY_PUBLIC_KEY=""
# The signed release list this build follows, and its key (H-003, docs/operations/updates.md):
# compiled in, so update checks need no setting. Empty: no update checks unless configured.
ARG BRAGNAN_DEFAULT_UPDATE_MANIFEST_URL=""
ARG BRAGNAN_DEFAULT_UPDATE_PUBLIC_KEY=""
# Where the installations of these images are counted, once an administrator said yes (ADR-0125). Empty:
# never, as in any build of one's own.
ARG BRAGNAN_DEFAULT_INSTALL_COUNT_URL=""
# The website of the project, told to OpenRouter by who uses it and left it on (ADR-0240). Empty: only the name.
ARG BRAGNAN_PROJECT_URL=""
COPY . .
RUN --mount=type=cache,target=/usr/local/cargo/registry,sharing=locked \
    set -eu; \
    features=""; \
    if [ -n "$FEATURES" ]; then features="--features bragnan-worker/$FEATURES,bragnan-cli/$FEATURES"; fi; \
    cargo build --profile "$PROFILE" --locked -p bragnan-api; \
    cargo build --profile "$PROFILE" --locked -p bragnan-worker -p bragnan-cli $features; \
    cargo build --profile "$PROFILE" --locked -p bragnan-sandbox; \
    mkdir -p /out; \
    cp "target/$PROFILE/bragnan-api" "target/$PROFILE/bragnan-worker" "target/$PROFILE/bragnan" \
       "target/$PROFILE/bragnan-sandbox" /out/

FROM ${RUNTIME_IMAGE}
# upgrade: the Debian security fixes published since the base image was built.
# The date is part of the layer, so that a build cache never keeps yesterday's packages.
# /run/secrets/bragnan is where the platforms mount the secrets volume: a new volume takes its
# owner, so `bragnan init` writes the vault key there without root (ADR-0107). A folder mounted
# from the host, as the installer does, hides it.
ARG UPDATES_OF=""
RUN apt-get update \
    && apt-get upgrade -y \
    && apt-get install -y --no-install-recommends ca-certificates tini \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --user-group --home-dir /var/lib/bragnan --create-home bragnan \
    && install -d -o 10001 -g 10001 -m 700 /run/secrets/bragnan
COPY --from=build /out/ /usr/local/bin/
COPY --from=onnxruntime /out/lib/ /usr/local/lib/onnxruntime/
COPY --from=onnxruntime /out/doc/ /usr/share/doc/onnxruntime/
COPY --from=ffmpeg /out/lib/ /usr/local/lib/bragnan/
COPY --from=ffmpeg /out/doc/ /usr/share/doc/ffmpeg/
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
