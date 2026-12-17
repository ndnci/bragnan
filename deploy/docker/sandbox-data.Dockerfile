# syntax=docker/dockerfile:1
# Bragnan sandbox runtime with common data libraries: the runtime image (sandbox-runtime.Dockerfile)
# plus Debian's Python packages for tables, spreadsheets, PDFs, Word files, images, charts and
# numerical work. Same entry point, same `nobody` user, no network unless the administrator
# allows it. Point the controller at it with BRAGNAN_SANDBOX_IMAGE.
#   docker build -f deploy/docker/sandbox-data.Dockerfile -t bragnan-sandbox-data .

ARG RUNTIME_IMAGE=debian:trixie-slim
FROM ${RUNTIME_IMAGE}
# upgrade: the Debian security fixes published since the base image was built.
# The date is part of the layer, so that a build cache never keeps yesterday's packages.
ARG UPDATES_OF=""
RUN apt-get update \
    && apt-get upgrade -y \
    && apt-get install -y --no-install-recommends python3 nodejs bash coreutils tar ca-certificates \
       python3-numpy python3-pandas python3-scipy python3-openpyxl python3-xlrd python3-matplotlib \
       python3-pypdf python3-docx python3-pil python3-lxml python3-bs4 python3-yaml \
       python3-dateutil python3-tabulate \
    && rm -rf /var/lib/apt/lists/*
# Charts render to files; matplotlib keeps its cache in the run's writable /tmp.
ENV MPLBACKEND=Agg MPLCONFIGDIR=/tmp/matplotlib
# Fails the build if a library does not import.
RUN python3 -c "import numpy, pandas, scipy, openpyxl, xlrd, matplotlib.pyplot, pypdf, docx, PIL, lxml, bs4, yaml, dateutil, tabulate"
COPY deploy/docker/sandbox-run.sh /usr/local/bin/bragnan-run
COPY deploy/docker/sandbox-node-proxy.cjs /usr/local/lib/bragnan/node-proxy.cjs
RUN chmod 0755 /usr/local/bin/bragnan-run && chmod 0644 /usr/local/lib/bragnan/node-proxy.cjs
USER 65534:65534
WORKDIR /work
CMD ["/usr/local/bin/bragnan-run"]
