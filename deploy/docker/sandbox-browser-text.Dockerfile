# syntax=docker/dockerfile:1
# The browser of the sandbox that only reads (ADR-0153): Lightpanda, for very small servers. It draws no page, so
# nobody watches it or takes it over. The driver is the one of sandbox-browser.Dockerfile. Multi-arch (amd64, arm64).
#   docker build -f deploy/docker/sandbox-browser-text.Dockerfile -t bragnan-sandbox-browser-text .

ARG NODE_IMAGE=node:24-trixie-slim
FROM ${NODE_IMAGE}
WORKDIR /opt/bragnan-browser
ENV BROWSER_ENGINE=text
COPY services/browser/package.json ./
# npm and what comes with it are not used afterwards: they go in the same layer, with their own flaws.
RUN npm install --omit=dev --no-audit --no-fund --no-package-lock --ignore-scripts \
    && rm -rf /root/.npm /usr/local/lib/node_modules /usr/local/bin/npm /usr/local/bin/npx /usr/local/bin/corepack \
        /opt/yarn-* /usr/local/bin/yarn /usr/local/bin/yarnpkg
# upgrade: the Debian security fixes published since the base image was built.
# The date is part of the layer, so that a build cache never keeps yesterday's packages.
ARG UPDATES_OF=""
RUN apt-get update \
    && apt-get upgrade -y \
    && apt-get install -y --no-install-recommends ca-certificates tini tzdata \
    && rm -rf /var/lib/apt/lists/*
# Lightpanda, as its makers publish it (AGPL-3.0, its source is at the address in its label): a program of its own,
# that the driver starts. Each file is checked against what was published for this version,
# and asked for four times at most: a download that fails once does not fail the image.
ARG LIGHTPANDA=1.0.10
ARG TARGETARCH
ENV BROWSER_VERSION=${LIGHTPANDA}
LABEL org.bragnan.lightpanda.source="https://github.com/lightpanda-io/browser/tree/${LIGHTPANDA}"
RUN set -eu; \
    case "${TARGETARCH:-$(dpkg --print-architecture)}" in \
      amd64) arch=x86_64; sum=72b2d02b9deddbd168e9aef5ee57636fd016585413d26f6d5846d48944343e82 ;; \
      arm64) arch=aarch64; sum=3e48324f29e8894e37794f32d6169b8f5a69bbbeda4744389f8511f0ce6c1260 ;; \
      *) echo "Lightpanda is not published for this processor" >&2; exit 1 ;; \
    esac; \
    get() { \
      node -e 'const [, from, to] = process.argv; fetch(from).then(async (r) => { if (!r.ok) throw new Error(`HTTP ${r.status}`); require("node:fs").writeFileSync(to, Buffer.from(await r.arrayBuffer())); }).catch((e) => { console.error(from, e); process.exit(1); })' "$1" "$2"; \
    }; \
    fetched() { for wait in 2 5 15; do if get "$1" "$2"; then return 0; fi; sleep "$wait"; done; get "$1" "$2"; }; \
    fetched "https://github.com/lightpanda-io/browser/releases/download/${LIGHTPANDA}/lightpanda-${arch}-linux" /usr/local/bin/lightpanda; \
    echo "$sum  /usr/local/bin/lightpanda" | sha256sum -c -; \
    chmod 0755 /usr/local/bin/lightpanda; \
    mkdir -p /usr/share/doc/bragnan-browser-text; \
    fetched "https://raw.githubusercontent.com/lightpanda-io/browser/${LIGHTPANDA}/LICENSE" /usr/share/doc/bragnan-browser-text/lightpanda-LICENSE; \
    echo "8486a10c4393cee1c25392769ddd3b2d6c242d6ec7928e1414efff7dfb2f07ef  /usr/share/doc/bragnan-browser-text/lightpanda-LICENSE" | sha256sum -c -
COPY services/browser/src/ ./src/
COPY deploy/docker/sandbox-node-proxy.cjs /usr/local/lib/bragnan/node-proxy.cjs
RUN chmod -R a+rX /opt/bragnan-browser /usr/local/lib/bragnan
USER 65534:65534
WORKDIR /tmp
ENTRYPOINT ["tini", "--", "node", "/opt/bragnan-browser/src/driver.mjs"]
