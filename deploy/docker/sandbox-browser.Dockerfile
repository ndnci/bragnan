# syntax=docker/dockerfile:1
# Bragnan sandbox browser (ADR-0028, ADR-0151): Chromium with a real window on a virtual screen, driven
# by Playwright, started by the sandbox controller as a session, as `nobody`, read-only, without
# capabilities, and with no way out but the session's egress proxy. Multi-arch (amd64, arm64).
#   docker build -f deploy/docker/sandbox-browser.Dockerfile -t bragnan-sandbox-browser .

ARG NODE_IMAGE=node:24-trixie-slim
FROM ${NODE_IMAGE}
WORKDIR /opt/bragnan-browser
ENV PLAYWRIGHT_BROWSERS_PATH=/opt/browsers
# The driver's dependencies, at the versions of its package.json: Playwright, which chooses the version of
# Chromium, and the QR code reader for two-step keys (ADR-0042).
COPY services/browser/package.json ./
# npm and what comes with it are not used afterwards: they go in the same layer, with their own flaws.
RUN npm install --omit=dev --no-audit --no-fund --no-package-lock --ignore-scripts \
    && rm -rf /root/.npm /usr/local/lib/node_modules /usr/local/bin/npm /usr/local/bin/npx /usr/local/bin/corepack \
        /opt/yarn-* /usr/local/bin/yarn /usr/local/bin/yarnpkg
# upgrade: the Debian security fixes published since the base image was built.
# The date is part of the layer, so that a build cache never keeps yesterday's packages.
ARG UPDATES_OF=""
# Chromium only, with its libraries, and the letters of the languages pages are written in: a page read by
# somebody through the live view shows no empty squares. PulseAudio is the sound card that does not exist, by
# which a call is listened to (ADR-0222); it runs only then.
RUN apt-get update \
    && apt-get upgrade -y \
    && apt-get install -y --no-install-recommends \
        fonts-dejavu-core fonts-liberation fonts-noto-cjk fonts-noto-color-emoji fonts-noto-core \
        pulseaudio pulseaudio-utils tini tzdata xvfb \
    && node node_modules/playwright-core/cli.js install --with-deps --no-shell chromium \
    && rm -rf /var/lib/apt/lists/*
COPY services/browser/src/ ./src/
COPY deploy/docker/sandbox-node-proxy.cjs /usr/local/lib/bragnan/node-proxy.cjs
# /files: what a person gives to a page they drive (ADR-0242). A volume of the container, gone with it.
RUN chmod -R a+rX /opt/bragnan-browser /opt/browsers /usr/local/lib/bragnan \
    && install -d -o 65534 -g 65534 -m 0700 /files
USER 65534:65534
WORKDIR /tmp
# tini: the screen and the many processes of Chromium leave nothing behind.
ENTRYPOINT ["tini", "--", "node", "/opt/bragnan-browser/src/driver.mjs"]
