# Bragnan — developer and operator entry point. Run `make` or `make help`.
.DEFAULT_GOAL := help
SHELL := /usr/bin/env bash
.SHELLFLAGS := -euo pipefail -c
MAKEFLAGS += --no-print-directory

ROOT := $(abspath $(dir $(lastword $(MAKEFILE_LIST))))

# ---- Documented variables (override on the command line: `make test CARGO_MODE=docker`) ----
## CARGO_MODE: auto | native | docker. auto uses native cargo when a C toolchain exists, else the Rust image.
CARGO_MODE ?= auto
## COMPOSE_DEV: compose file for development infrastructure.
COMPOSE_DEV ?= deploy/compose/compose.dev.yml
## ENV_FILE: environment file loaded by compose and the binaries.
ENV_FILE ?= .env
## NODE_BIN: directory with node/pnpm (defaults to nvm Node 24 if present).
NODE_BIN ?= $(firstword $(wildcard $(HOME)/.nvm/versions/node/v24*/bin))

ifeq ($(CARGO_MODE),auto)
  ifneq ($(shell command -v cc 2>/dev/null),)
    CARGO := $(or $(shell command -v cargo 2>/dev/null),$(HOME)/.cargo/bin/cargo)
  else
    CARGO := $(ROOT)/scripts/cargo-docker.sh
  endif
else ifeq ($(CARGO_MODE),native)
  CARGO := $(or $(shell command -v cargo 2>/dev/null),$(HOME)/.cargo/bin/cargo)
else
  CARGO := $(ROOT)/scripts/cargo-docker.sh
  export BRAGNAN_CARGO_DOCKER := 1
endif

ifneq ($(NODE_BIN),)
  export PATH := $(NODE_BIN):$(PATH)
endif

# In front of every heavy command: one at a time, within half of this computer (scripts/guard.sh).
GUARD := scripts/guard.sh run --
# The same limits for a server that runs for hours: it does not take the turn of a build.
GUARD_SERVER := scripts/guard.sh run --alongside --

COMPOSE := docker compose --env-file $(ENV_FILE) -f $(COMPOSE_DEV)
# Loads .env into the environment of a recipe line.
WITH_ENV := set -a; [ -f $(ENV_FILE) ] && . ./$(ENV_FILE); set +a;

include make/dev.mk
include make/mobile.mk
include make/build.mk
include make/test.mk
include make/db.mk
include make/docker.mk
include make/release.mk
include make/maintenance.mk
include make/vm.mk

.PHONY: help
help: ## Show this help
	@printf "\n\033[1mBragnan\033[0m — Not another chatbot. Your own intelligence.\n\n"
	@printf "Usage: make <target> [VAR=value]\n"
	@awk 'BEGIN {FS = ":.*?## "} /^[a-zA-Z0-9_-]+:.*?## / {printf "  \033[36m%-18s\033[0m %s\n", $$1, $$2}' $(MAKEFILE_LIST) | sort
	@printf "\nVariables:\n"
	@grep -hE '^## [A-Z_]+:' $(MAKEFILE_LIST) | sed 's/^## /  /'
	@printf "\nCargo runs via: %s\n\n" "$(CARGO)"
