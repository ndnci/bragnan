# syntax=docker/dockerfile:1
# Bragnan in one container (ADR-0036): PostgreSQL with pgvector, the API, the worker and the web
# app, supervised by s6-overlay, with everything they keep in one volume, /data.
#
#   docker run -d --name bragnan -p 3000:3000 -v bragnan-data:/data ghcr.io/<owner>/bragnan
#
# It is assembled from the server and web images of the same version (nothing is compiled
# again), so it runs exactly the code of the multi-container install:
#   docker build -f deploy/docker/all-in-one.Dockerfile \
#     --build-arg SERVER_IMAGE=bragnan-server:dev --build-arg WEB_IMAGE=bragnan-web:dev -t bragnan:dev .
# Not included: the code sandbox and the voice service (they need the container engine or their
# own images); use the installer for those.

ARG SERVER_IMAGE=bragnan-server:dev
ARG WEB_IMAGE=bragnan-web:dev
ARG RUNTIME_IMAGE=debian:trixie-slim

FROM ${SERVER_IMAGE} AS server
FROM ${WEB_IMAGE} AS web

FROM ${RUNTIME_IMAGE}
ARG TARGETARCH
ARG S6_OVERLAY_VERSION=3.2.3.2
# Checksums published with s6-overlay v3.2.3.2 (s6-overlay-*.tar.xz.sha256).
ARG S6_SHA256_NOARCH=5379750ed30a84bbd2e2dd74847ba6b5bd29cd0b2e3ea2ec58049b57eb2eda12
ARG S6_SHA256_X86_64=e6befcc96a437a3831386ecfc51808c5d3e939dc5fe3c02ae9284599e8aa2408
ARG S6_SHA256_AARCH64=b17f17a82e7a515c682a91edaf2ffdabb73f891981b6c1fd712115693a2f8b4c

# PostgreSQL 17 and pgvector from Debian (the same major version as the Compose install), age for
# encrypted backups; the Debian security fixes published since the base image was built.
# The date is part of the layer, so that a build cache never keeps yesterday's packages.
ARG UPDATES_OF=""
RUN set -eux; \
    apt-get update; \
    apt-get upgrade -y; \
    apt-get install -y --no-install-recommends ca-certificates xz-utils curl age \
      postgresql-17 postgresql-17-pgvector postgresql-contrib; \
    case "${TARGETARCH:-amd64}" in \
      amd64) arch=x86_64; sum="$S6_SHA256_X86_64" ;; \
      arm64) arch=aarch64; sum="$S6_SHA256_AARCH64" ;; \
      *) echo "unsupported architecture ${TARGETARCH}" >&2; exit 1 ;; \
    esac; \
    base="https://github.com/just-containers/s6-overlay/releases/download/v${S6_OVERLAY_VERSION}"; \
    curl -fsSL "$base/s6-overlay-noarch.tar.xz" -o /tmp/noarch.tar.xz; \
    curl -fsSL "$base/s6-overlay-$arch.tar.xz" -o /tmp/arch.tar.xz; \
    echo "$S6_SHA256_NOARCH  /tmp/noarch.tar.xz" | sha256sum -c -; \
    echo "$sum  /tmp/arch.tar.xz" | sha256sum -c -; \
    tar -C / -Jxpf /tmp/noarch.tar.xz; \
    tar -C / -Jxpf /tmp/arch.tar.xz; \
    rm -f /tmp/*.tar.xz; \
    apt-get purge -y curl xz-utils; \
    apt-get autoremove -y; \
    rm -rf /var/lib/apt/lists/*; \
    useradd --system --uid 10001 --user-group --home-dir /data/objects --no-create-home bragnan; \
    useradd --system --uid 1000 --user-group --home-dir /app --no-create-home node

# The server binaries (the `bragnan` command is wrapped: rootfs/usr/local/bin/bragnan) and the web
# app with its Node.js runtime.
COPY --from=server /usr/local/bin/bragnan-api /usr/local/bin/bragnan-worker /usr/local/bin/bragnan /usr/local/lib/bragnan/
COPY --from=server /usr/local/lib/onnxruntime/ /usr/local/lib/onnxruntime/
COPY --from=server /usr/share/doc/onnxruntime/ /usr/share/doc/onnxruntime/
COPY --from=web /usr/local/bin/node /usr/local/bin/node
COPY --from=web --chown=node:node /app /app
COPY deploy/compose/initdb/01-roles.sh /usr/local/share/bragnan/01-roles.sh
COPY deploy/docker/all-in-one/rootfs/ /

ENV PATH=/usr/lib/postgresql/17/bin:/command:$PATH \
    ORT_DYLIB_PATH=/usr/local/lib/onnxruntime/libonnxruntime.so \
    S6_BEHAVIOUR_IF_STAGE2_FAILS=2 \
    S6_CMD_WAIT_FOR_SERVICES_MAXTIME=0 \
    S6_SERVICES_GRACETIME=20000 \
    S6_VERBOSITY=1 \
    BRAGNAN_MODE=production \
    BRAGNAN_PUBLIC_URL=http://localhost:3000 \
    BRAGNAN_BIND_ADDR=127.0.0.1:8080 \
    BRAGNAN_STORAGE_DIR=/data/objects \
    BRAGNAN_MASTER_KEY_FILE=/data/secrets/master.key \
    BRAGNAN_TRUST_PROXY_HEADERS=true \
    BRAGNAN_LOG_FORMAT=pretty

VOLUME ["/data"]
EXPOSE 3000
# The web app and, through its proxy, the API and its database.
HEALTHCHECK --interval=20s --timeout=5s --start-period=120s --retries=5 \
    CMD ["/usr/local/bin/node", "-e", "fetch('http://127.0.0.1:3000/readyz').then(r=>process.exit(r.ok?0:1),()=>process.exit(1))"]
ENTRYPOINT ["/init"]
