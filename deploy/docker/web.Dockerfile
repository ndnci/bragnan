# syntax=docker/dockerfile:1
# Bragnan web app (Next.js standalone server).
#   docker build -f deploy/docker/web.Dockerfile -t bragnan-web .
# The API address is fixed when the app is built (Next.js bakes rewrites in); the default matches
# the `api` service of deploy/compose/compose.yml.

ARG NODE_IMAGE=node:24-trixie-slim

FROM ${NODE_IMAGE} AS build
ARG BRAGNAN_API_URL=http://api:8080
ENV NEXT_TELEMETRY_DISABLED=1 \
    COREPACK_ENABLE_DOWNLOAD_PROMPT=0
RUN corepack enable
WORKDIR /src
COPY . .
RUN --mount=type=cache,target=/root/.local/share/pnpm/store,sharing=locked \
    pnpm install --frozen-lockfile --filter "@bragnan/web..."
RUN BRAGNAN_API_URL="$BRAGNAN_API_URL" pnpm --filter @bragnan/web build

FROM ${NODE_IMAGE}
# upgrade: the Debian security fixes published since the base image was built. The server runs
# with node alone: npm, npx and corepack (and the packages they carry) are removed.
# The date is part of the layer, so that a build cache never keeps yesterday's packages.
ARG UPDATES_OF=""
RUN apt-get update \
    && apt-get upgrade -y \
    && rm -rf /var/lib/apt/lists/* \
    && rm -rf /usr/local/lib/node_modules /usr/local/bin/npm /usr/local/bin/npx /usr/local/bin/corepack /opt/yarn-* /usr/local/bin/yarn /usr/local/bin/yarnpkg
# Read at run time too: the first render loads the signed-in person from the API.
ARG BRAGNAN_API_URL=http://api:8080
ENV BRAGNAN_API_URL=$BRAGNAN_API_URL \
    NODE_ENV=production \
    NEXT_TELEMETRY_DISABLED=1 \
    PORT=3000 \
    HOSTNAME=0.0.0.0
WORKDIR /app
COPY --from=build --chown=node:node /src/apps/web/.next/standalone ./
COPY --from=build --chown=node:node /src/apps/web/.next/static ./apps/web/.next/static
COPY --from=build --chown=node:node /src/apps/web/public ./apps/web/public
USER node
EXPOSE 3000
HEALTHCHECK --interval=15s --timeout=3s --start-period=20s --retries=5 \
    CMD ["node", "-e", "fetch('http://127.0.0.1:3000/login').then(r=>process.exit(r.ok?0:1),()=>process.exit(1))"]
CMD ["node", "apps/web/server.js"]
