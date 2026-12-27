# syntax=docker/dockerfile:1
# Bragnan voice service (VO-001, ADR-0031): whisper.cpp for speech to text, Piper for text to
# speech, sherpa-onnx to tell voices apart (ADR-0226), behind a small Node server. Runs as a non-root user (uid 10001, like the server image, so
# the shared token file works the same way), read-only, with models on a volume;
# it needs no internet (the Bragnan server sends it the models an administrator chooses).
# Multi-arch (amd64, arm64). Every downloaded source is checked against its SHA-256.
#   docker build -f deploy/docker/voice.Dockerfile -t bragnan-voice .

ARG BUILD_IMAGE=debian:trixie-slim
ARG NODE_IMAGE=node:24-trixie-slim

FROM ${BUILD_IMAGE} AS whisper
ARG WHISPER_VERSION=1.8.2
ARG WHISPER_SHA256=bcee25589bb8052d9e155369f6759a05729a2022d2a8085c1aa4345108523077
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl cmake make g++ \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /src
RUN set -eu; \
    curl -fsSL -o whisper.tar.gz "https://github.com/ggml-org/whisper.cpp/archive/refs/tags/v${WHISPER_VERSION}.tar.gz"; \
    echo "${WHISPER_SHA256}  whisper.tar.gz" | sha256sum -c -; \
    tar -xzf whisper.tar.gz --strip-components=1; \
    # One build for every CPU of the architecture: the best variant is chosen when it starts.
    cmake -B build -DCMAKE_BUILD_TYPE=Release -DBUILD_SHARED_LIBS=ON -DGGML_NATIVE=OFF \
      -DGGML_BACKEND_DL=ON -DGGML_CPU_ALL_VARIANTS=ON -DWHISPER_BUILD_TESTS=OFF \
      -DWHISPER_BUILD_EXAMPLES=ON -DWHISPER_BUILD_SERVER=ON; \
    cmake --build build --config Release -j"$(nproc)" --target whisper-server; \
    # The CPU variants are looked for beside the program.
    mkdir -p /out/bin; \
    cp build/bin/whisper-server /out/bin/; \
    find build -name '*.so*' -exec cp -P {} /out/bin/ \;

FROM ${BUILD_IMAGE} AS piper
ARG TARGETARCH
ARG PIPER_VERSION=2023.11.14-2
ARG PIPER_SHA256_AMD64=a50cb45f355b7af1f6d758c1b360717877ba0a398cc8cbe6d2a7a3a26e225992
ARG PIPER_SHA256_ARM64=fea0fd2d87c54dbc7078d0f878289f404bd4d6eea6e7444a77835d1537ab88eb
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /out
RUN set -eu; \
    case "${TARGETARCH:-amd64}" in \
      amd64) file=piper_linux_x86_64.tar.gz; sum="${PIPER_SHA256_AMD64}" ;; \
      arm64) file=piper_linux_aarch64.tar.gz; sum="${PIPER_SHA256_ARM64}" ;; \
      *) echo "unsupported architecture ${TARGETARCH}"; exit 1 ;; \
    esac; \
    curl -fsSL -o piper.tar.gz "https://github.com/rhasspy/piper/releases/download/${PIPER_VERSION}/${file}"; \
    echo "${sum}  piper.tar.gz" | sha256sum -c -; \
    tar -xzf piper.tar.gz; \
    rm piper.tar.gz

FROM ${BUILD_IMAGE} AS sherpa
ARG TARGETARCH
ARG SHERPA_VERSION=2.0.4
ARG SHERPA_SHA256=0e843137db4beaf61519041dbb3e319055e1c5e6f89f89f47fe69f8f3a806c8a
ARG SHERPA_SHA256_AMD64=12ea991d3532b9f0780071e52d706ff744b3badacd54600652ea667e9a98c7ab
ARG SHERPA_SHA256_ARM64=ac29f524c3746ad7f3ec97c5a6ee90fdae5b4bcf74c08aae558f8f89f3d26a19
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /out
RUN set -eu; \
    case "${TARGETARCH:-amd64}" in \
      amd64) native=sherpa-onnx-linux-x64; sum="${SHERPA_SHA256_AMD64}" ;; \
      arm64) native=sherpa-onnx-linux-arm64; sum="${SHERPA_SHA256_ARM64}" ;; \
      *) echo "unsupported architecture ${TARGETARCH}"; exit 1 ;; \
    esac; \
    # The library and its native part, one beside the other, as it looks for it.
    get() { \
      curl -fsSL -o package.tgz "https://registry.npmjs.org/$1/-/$1-${SHERPA_VERSION}.tgz"; \
      echo "$2  package.tgz" | sha256sum -c -; \
      mkdir "$1"; \
      tar -xzf package.tgz -C "$1" --strip-components=1 --no-same-owner; \
      rm package.tgz; \
    }; \
    get sherpa-onnx-node "${SHERPA_SHA256}"; \
    get "$native" "$sum"

FROM ${NODE_IMAGE}
# upgrade: the Debian security fixes published since the base image was built. The service runs
# with node alone: npm, npx and corepack (and the packages they carry) are removed.
# The date is part of the layer, so that a build cache never keeps yesterday's packages.
ARG UPDATES_OF=""
RUN apt-get update \
    && apt-get upgrade -y \
    && apt-get install -y --no-install-recommends ffmpeg libgomp1 tini \
    && rm -rf /var/lib/apt/lists/* \
    && rm -rf /usr/local/lib/node_modules /usr/local/bin/npm /usr/local/bin/npx /usr/local/bin/corepack /opt/yarn-* /usr/local/bin/yarn /usr/local/bin/yarnpkg \
    && useradd --system --uid 10001 --user-group --home-dir /var/lib/bragnan-voice --create-home bragnan-voice
COPY --from=whisper /out/ /opt/whisper/
COPY --from=piper /out/piper/ /opt/piper/
COPY --from=sherpa /out/ /opt/sherpa/
WORKDIR /opt/bragnan-voice
COPY services/voice/catalog.json ./
COPY services/voice/src/ ./src/
RUN chmod -R a+rX /opt/whisper /opt/piper /opt/sherpa /opt/bragnan-voice
ENV VOICE_BIND=0.0.0.0:8096 \
    VOICE_MODELS_DIR=/var/lib/bragnan-voice/models \
    VOICE_WHISPER=/opt/whisper/bin/whisper-server \
    VOICE_PIPER=/opt/piper/piper \
    VOICE_FFMPEG=/usr/bin/ffmpeg \
    VOICE_SHERPA=/opt/sherpa/sherpa-onnx-node/sherpa-onnx.js \
    LD_LIBRARY_PATH=/opt/whisper/bin
USER 10001:10001
EXPOSE 8096
HEALTHCHECK --interval=30s --timeout=3s --start-period=10s --retries=3 \
    CMD ["node", "-e", "fetch('http://127.0.0.1:8096/healthz').then(r=>process.exit(r.ok?0:1),()=>process.exit(1))"]
ENTRYPOINT ["/usr/bin/tini", "--"]
CMD ["node", "/opt/bragnan-voice/src/server.mjs"]
