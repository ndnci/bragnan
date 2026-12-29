# syntax=docker/dockerfile:1
# The workshop image (ADR-0090): what a person's workshop runs in. Python, Node.js, Git, a C
# compiler, and three installers that need no root: uv (PyPI), npm, micromamba (conda-forge).
# The sandbox controller starts it as `nobody`, read-only but for the person's home, and pulls it
# when an administrator turns the workshop on.
#   docker build -f deploy/docker/sandbox-workshop.Dockerfile -t bragnan-sandbox-workshop .

ARG RUNTIME_IMAGE=debian:trixie-slim
ARG NODE_IMAGE=node:24-trixie-slim
FROM ${NODE_IMAGE} AS node
# npm reads what it downloads with `tar`, and ships an older one than the last it can use (8 has another API, that
# npm does not know: what it leaves is in .trivyignore.yaml). An npm that comes with a newer one keeps its own.
ARG NPM_TAR=7.5.24
RUN set -eu; \
    tar_of_npm=/usr/local/lib/node_modules/npm/node_modules/tar; \
    has="$(node -p "require('$tar_of_npm/package.json').version")"; \
    if [ "$(printf '%s\n' "$has" "$NPM_TAR" | sort -V | tail -n 1)" != "$has" ]; then \
      cd /tmp; \
      npm pack --silent "tar@$NPM_TAR"; \
      rm -rf "$tar_of_npm"; \
      mkdir "$tar_of_npm"; \
      tar -xzf "tar-$NPM_TAR.tgz" -C "$tar_of_npm" --strip-components=1; \
      rm "tar-$NPM_TAR.tgz"; \
    fi; \
    npm --version

FROM ${RUNTIME_IMAGE}
ARG TARGETARCH=amd64
ARG UV_VERSION=0.14.0
ARG MICROMAMBA_VERSION=2.10.0-0
# upgrade: the Debian security fixes published since the base image was built.
# The date is part of the layer, so that a build cache never keeps yesterday's packages.
ARG UPDATES_OF=""
RUN apt-get update \
    && apt-get upgrade -y \
    && apt-get install -y --no-install-recommends python3 python3-venv bash coreutils findutils tar gzip \
       xz-utils bzip2 zstd unzip zip file procps less curl ca-certificates git build-essential pkg-config \
       python3-dev libatomic1 \
    && rm -rf /var/lib/apt/lists/*
COPY --from=node /usr/local/bin/node /usr/local/bin/node
COPY --from=node /usr/local/lib/node_modules/npm /usr/local/lib/node_modules/npm
RUN ln -s ../lib/node_modules/npm/bin/npm-cli.js /usr/local/bin/npm \
    && ln -s ../lib/node_modules/npm/bin/npx-cli.js /usr/local/bin/npx
# Both are checked against the digests their releases publish.
RUN set -eu; \
    case "$TARGETARCH" in \
      amd64) uv_arch=x86_64; mamba_arch=64; \
        uv_sum=5ef099434875a9c9178db4c6d058b829f9b0619aaf9258ee38dec848acc216b9; \
        mamba_sum=443d1d661dae658b6759b11202ab3f914678e4a0fff571d27c0d574182d1b520 ;; \
      arm64) uv_arch=aarch64; mamba_arch=aarch64; \
        uv_sum=8c02faed8eca1fba99194a9ee56c4795ff78d894bb28559cc2898257d7a88fef; \
        mamba_sum=5a4b89f59e08f077d2110b791b803ee0984478e2768fe3274d9300ee6bff603d ;; \
      *) echo "no uv or micromamba for $TARGETARCH" >&2; exit 1 ;; \
    esac; \
    curl -fsSL -o /tmp/uv.tar.gz "https://github.com/astral-sh/uv/releases/download/$UV_VERSION/uv-$uv_arch-unknown-linux-gnu.tar.gz"; \
    curl -fsSL -o /usr/local/bin/micromamba "https://github.com/mamba-org/micromamba-releases/releases/download/$MICROMAMBA_VERSION/micromamba-linux-$mamba_arch"; \
    echo "$uv_sum  /tmp/uv.tar.gz" | sha256sum -c -; \
    echo "$mamba_sum  /usr/local/bin/micromamba" | sha256sum -c -; \
    tar -xzf /tmp/uv.tar.gz -C /usr/local/bin --strip-components=1; \
    rm /tmp/uv.tar.gz; \
    chmod 0755 /usr/local/bin/uv /usr/local/bin/uvx /usr/local/bin/micromamba
COPY deploy/docker/workshop/driver.py /usr/local/lib/bragnan/workshop.py
COPY deploy/docker/workshop/keep.sh /usr/local/bin/bragnan-workshop-keep
# A new volume takes the owner of the folder it covers.
RUN chmod 0755 /usr/local/bin/bragnan-workshop-keep \
    && install -d -o 65534 -g 65534 -m 0700 /home/workshop /home/automation /snapshots \
    && install -d -o 65534 -g 65534 -m 0755 /opt/kits
USER 65534:65534
WORKDIR /home/workshop
CMD ["/usr/bin/python3", "-I", "/usr/local/lib/bragnan/workshop.py"]
