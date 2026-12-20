.PHONY: release-check release-prepare release-assets release-notes sdk-generate docs docs-dev screenshots

release-check: fmt-check lint test ## Everything CI runs before a release (format, lint, tests)
	@$(CARGO) deny check 2>/dev/null || echo "cargo-deny not installed (cargo install --locked cargo-deny); CI runs it (.github/workflows/security.yml)"
	@echo "release-check passed"

release-prepare: ## Set VERSION everywhere and close the changelog section (commits nothing)
	@test -n "$(VERSION)" || { echo "usage: make release-prepare VERSION=1.2.0"; exit 1; }
	@scripts/release-prepare.sh "$(VERSION)"

release-assets: ## Build the release files of VERSION into dist/release (what the workflow attaches)
	@test -n "$(VERSION)" || { echo "usage: make release-assets VERSION=1.2.0"; exit 1; }
	@scripts/release-assets.sh "$(VERSION)"

release-notes: ## Print the notes of VERSION (changelog section, commits, install and checks)
	@test -n "$(VERSION)" || { echo "usage: make release-notes VERSION=1.2.0"; exit 1; }
	@scripts/release-notes.sh "v$(VERSION)"

sdk-generate: ## Regenerate the TypeScript SDK from the API's OpenAPI document
	@$(GUARD) $(CARGO) run -q -p bragnan-cli -- openapi > packages/sdk/openapi.json
	@pnpm --filter @bragnan/sdk generate

docs: ## Build the documentation site into docs/.vitepress/dist (fails on dead links)
	@$(GUARD) pnpm --filter @bragnan/docs build

docs-dev: ## Serve the documentation site with live reload
	@$(GUARD_SERVER) pnpm --filter @bragnan/docs dev

screenshots: ## Capture the README and docs screenshots (light and dark) from a fresh demo instance
	@scripts/screenshots.sh
