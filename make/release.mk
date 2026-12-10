.PHONY: release-check sdk-generate docs docs-dev screenshots

release-check: fmt-check lint test ## Everything CI runs before a release (format, lint, tests)
	@$(CARGO) deny check 2>/dev/null || echo "cargo-deny not installed (cargo install --locked cargo-deny); CI runs it (.github/workflows/security.yml)"
	@echo "release-check passed"

sdk-generate: ## Regenerate the TypeScript SDK from the API's OpenAPI document
	@$(CARGO) run -q -p bragnan-cli -- openapi > packages/sdk/openapi.json
	@pnpm --filter @bragnan/sdk generate

docs: ## Build the documentation site into docs/.vitepress/dist (fails on dead links)
	@pnpm --filter @bragnan/docs build

docs-dev: ## Serve the documentation site with live reload
	@pnpm --filter @bragnan/docs dev

screenshots: ## Capture the README and docs screenshots (light and dark) from a fresh demo instance
	@scripts/screenshots.sh
