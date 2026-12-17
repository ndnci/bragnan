# syntax=docker/dockerfile:1
# Bragnan sandbox runtime: what untrusted programs run in (ADR-0025). Python 3, Node.js and Bash,
# nothing else of Bragnan. The controller starts it as `nobody`, read-only, without network or
# capabilities. Add libraries by building your own image FROM this one and setting
# BRAGNAN_SANDBOX_IMAGE.
#   docker build -f deploy/docker/sandbox-runtime.Dockerfile -t bragnan-sandbox-runtime .

ARG RUNTIME_IMAGE=debian:trixie-slim
FROM ${RUNTIME_IMAGE}
# upgrade: the Debian security fixes published since the base image was built.
# The date is part of the layer, so that a build cache never keeps yesterday's packages.
ARG UPDATES_OF=""
RUN apt-get update \
    && apt-get upgrade -y \
    && apt-get install -y --no-install-recommends python3 nodejs bash coreutils tar ca-certificates \
    && rm -rf /var/lib/apt/lists/*
COPY deploy/docker/sandbox-run.sh /usr/local/bin/bragnan-run
COPY deploy/docker/sandbox-node-proxy.cjs /usr/local/lib/bragnan/node-proxy.cjs
RUN chmod 0755 /usr/local/bin/bragnan-run && chmod 0644 /usr/local/lib/bragnan/node-proxy.cjs
USER 65534:65534
WORKDIR /work
CMD ["/usr/local/bin/bragnan-run"]
