.PHONY: db-migrate db-status db-psql seed-demo test-db-clean

db-migrate: ## Apply pending database migrations
	@$(WITH_ENV) $(GUARD) $(CARGO) run -q -p bragnan-cli -- db migrate

db-status: ## Show applied and pending migrations
	@$(WITH_ENV) $(GUARD) $(CARGO) run -q -p bragnan-cli -- db status

db-psql: ## Open psql on the dev database (owner role)
	@$(COMPOSE) exec postgres psql -U bragnan_owner -d bragnan

seed-demo: ## Load clearly fictional demo data (refused when BRAGNAN_MODE=production)
	@$(WITH_ENV) $(GUARD) $(CARGO) run -q -p bragnan-cli -- demo seed

test-db-clean: ## Drop every per-test and evaluation database (bragnan_test_*, bragnan_eval_*) nobody is connected to
	@$(COMPOSE) exec -T postgres psql -U postgres -At -c \
	  "SELECT format('DROP DATABASE IF EXISTS %I;', d.datname) FROM pg_database d WHERE d.datname ~ '^bragnan_(test|eval)_' AND NOT EXISTS (SELECT 1 FROM pg_stat_activity a WHERE a.datname = d.datname)" \
	  | $(COMPOSE) exec -T postgres psql -U postgres -q -v ON_ERROR_STOP=0 >/dev/null; echo "done"
