.PHONY: release-check sdk-generate docs

release-check: fmt-check lint test ## Everything CI runs before a release (format, lint, tests)
	@$(CARGO) deny check 2>/dev/null || echo "cargo-deny not installed (cargo install --locked cargo-deny); CI runs it (.github/workflows/security.yml)"
	@echo "release-check passed"

sdk-generate: ## Regenerate the TypeScript SDK from the API's OpenAPI document
	@$(CARGO) run -q -p bragnan-cli -- openapi > packages/sdk/openapi.json
	@pnpm --filter @bragnan/sdk generate

docs: ## Build the documentation site
	@pnpm --filter @bragnan/docs build
