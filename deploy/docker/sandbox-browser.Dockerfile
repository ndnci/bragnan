# syntax=docker/dockerfile:1
# Bragnan sandbox browser (ADR-0028): Chromium driven by Playwright, started by the sandbox
# controller as a session, as `nobody`, read-only, without capabilities, and with no way out but
# the session's egress proxy. Multi-arch like its base (amd64, arm64).
#   docker build -f deploy/docker/sandbox-browser.Dockerfile -t bragnan-sandbox-browser .

ARG PLAYWRIGHT_IMAGE=mcr.microsoft.com/playwright:v1.65.2-noble
FROM ${PLAYWRIGHT_IMAGE}
WORKDIR /opt/bragnan-browser
# The driver's dependencies: Playwright at the exact version of the browsers in the base image,
# and the QR code reader for two-step keys (ADR-0042), at the versions of services/browser.
RUN npm install --omit=dev --no-audit --no-fund --ignore-scripts \
        playwright-core@1.65.2 jsqr@1.4.0 pngjs@7.0.0 \
    && rm -rf /root/.npm
COPY services/browser/src/ ./src/
COPY deploy/docker/sandbox-node-proxy.cjs /usr/local/lib/bragnan/node-proxy.cjs
RUN chmod -R a+rX /opt/bragnan-browser /usr/local/lib/bragnan
ENV PLAYWRIGHT_BROWSERS_PATH=/ms-playwright
USER 65534:65534
WORKDIR /tmp
ENTRYPOINT ["node", "/opt/bragnan-browser/src/driver.mjs"]
