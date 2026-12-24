.PHONY: build build-rust build-web check fmt fmt-check lint

build: build-rust build-web ## Build Rust binaries (release) and the web app

build-rust: ## Build Rust binaries in release mode
	@$(GUARD) $(CARGO) build --workspace --release --locked

build-web: ## Build JS packages and the web app
	@$(GUARD) pnpm -r --filter './apps/*' --filter './packages/*' build

check: ## Fast feedback: cargo check + TypeScript typecheck
	@$(GUARD) $(CARGO) check --workspace --all-targets
	@if [ -f pnpm-lock.yaml ]; then $(GUARD) pnpm -r typecheck; fi

fmt: ## Format Rust and TS/JSON/MD sources
	@$(CARGO) fmt --all
	@$(CARGO) fmt --manifest-path apps/desktop/src-tauri/Cargo.toml
	@if [ -f pnpm-lock.yaml ]; then $(GUARD) pnpm exec prettier --write --log-level warn .; fi

fmt-check: ## Verify formatting without changing files
	@$(CARGO) fmt --all -- --check
	@$(CARGO) fmt --manifest-path apps/desktop/src-tauri/Cargo.toml -- --check
	@if [ -f pnpm-lock.yaml ]; then $(GUARD) pnpm exec prettier --check --log-level warn .; fi

lint: ## Clippy (deny warnings) + ESLint + requirements matrix paths
	@$(GUARD) $(CARGO) clippy --workspace --all-targets --locked -- -D warnings
	@if [ -f pnpm-lock.yaml ]; then $(GUARD) pnpm -r lint; fi
	@scripts/check-requirements-matrix.sh

.PHONY: apps-examples
apps-examples: ## Build and package the example apps (examples/apps/dist)
	@scripts/build-example-apps.sh

# The Python app runtime (ADR-0049), built in a pinned image; the Python app tests load it.
PYTHON_RUNTIME := target/python-runtime/bragnan-python-runtime.wasm
$(PYTHON_RUNTIME): runtimes/python/SHA256 runtimes/python/Cargo.toml runtimes/python/Cargo.lock $(wildcard runtimes/python/src/*.rs)
	@scripts/python-runtime.sh

.PHONY: python-runtime
python-runtime: ## Build the Python app runtime (needs Docker; checked against runtimes/python/SHA256)
	@scripts/python-runtime.sh
