.PHONY: test test-unit test-integration test-e2e test-demo test-js test-install test-aio test-templates test-release measure

test: test-unit test-integration test-js ## Run all unit + integration tests (needs `make up`)

test-unit: ## Rust unit tests (the bragnan command's own tests use the dev database: `make up`)
	@$(WITH_ENV) TEST_DATABASE_URL="$${TEST_DATABASE_URL:-$$DATABASE_URL}" $(CARGO) test --workspace --lib --bins --locked

test-integration: $(PYTHON_RUNTIME) ## Rust integration tests against PostgreSQL (needs `make up`)
	@$(WITH_ENV) TEST_DATABASE_URL="$${TEST_DATABASE_URL:-$$DATABASE_URL}" $(CARGO) test --workspace --tests --locked

test-js: ## JS/TS unit tests
	@if [ -f pnpm-lock.yaml ]; then pnpm -r test; fi

test-e2e: ## Playwright end-to-end tests of the web app (starts API + web)
	@scripts/e2e.sh

test-demo: ## Playwright tests of the static demo, built with the latest published recording
	@scripts/demo-test.sh

test-install: ## The installer end to end: install, back up, restore, update, uninstall (needs `make docker-build`)
	@scripts/test-install.sh

test-aio: ## The all-in-one image end to end: first admin, restart, backups, restores (needs `make docker-build`)
	@scripts/test-aio.sh

test-templates: ## Deploy the Coolify, Dokploy and OpenShip templates locally (needs `make docker-build`)
	@scripts/test-platform-templates.py

test-release: ## The release tooling: files, notes and version bumps in a throwaway clone (publishes nothing)
	@scripts/test-release.sh

measure: ## Measure memory, CPU, latency and disk of an instance at rest and under load (needs `make docker-build`)
	@scripts/measure-resources.sh
