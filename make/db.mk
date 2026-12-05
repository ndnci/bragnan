.PHONY: db-migrate db-status db-psql seed-demo test-db-clean

db-migrate: ## Apply pending database migrations
	@$(WITH_ENV) $(CARGO) run -q -p bragnan-cli -- db migrate

db-status: ## Show applied and pending migrations
	@$(WITH_ENV) $(CARGO) run -q -p bragnan-cli -- db status

db-psql: ## Open psql on the dev database (owner role)
	@$(COMPOSE) exec postgres psql -U bragnan_owner -d bragnan

seed-demo: ## Load clearly fictional demo data (refused when BRAGNAN_MODE=production)
	@$(WITH_ENV) $(CARGO) run -q -p bragnan-cli -- demo seed

test-db-clean: ## Drop leftover per-test databases (bragnan_test_*) on the dev server
	@$(COMPOSE) exec -T postgres psql -U postgres -At -c \
	  "SELECT format('DROP DATABASE IF EXISTS %I;', datname) FROM pg_database WHERE datname LIKE 'bragnan\_test\_%'" \
	  | $(COMPOSE) exec -T postgres psql -U postgres -q -v ON_ERROR_STOP=0 >/dev/null; echo "done"
