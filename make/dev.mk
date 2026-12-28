.PHONY: setup up down restart ps logs dev dev-logs dev-api dev-worker dev-web

setup: ## Check prerequisites, create .env with random secrets (never overwrites), install JS deps
	@scripts/setup.sh

up: ## Start dev infrastructure (PostgreSQL + pgvector) in the background
	@test -f $(ENV_FILE) || { echo "Missing $(ENV_FILE): run 'make setup' first" >&2; exit 1; }
	@$(COMPOSE) up -d --wait
	@$(COMPOSE) ps

down: ## Stop dev infrastructure (volumes and data are kept)
	@$(COMPOSE) down

restart: ## Restart dev infrastructure
	@$(COMPOSE) restart

ps: ## Show dev infrastructure status
	@$(COMPOSE) ps

logs: ## Follow dev infrastructure logs (SERVICE=postgres to filter)
	@$(COMPOSE) logs -f --tail=200 $(SERVICE)

dev: up ## Run infra + API + worker + web app in watch mode, ends on a summary (LOGS=1 shows every log line)
	@scripts/dev.sh

dev-logs: ## Follow the logs of make dev (target/dev-logs/)
	@tail -n 100 -F target/dev-logs/api.log target/dev-logs/worker.log target/dev-logs/web.log

dev-api: ## Run only the API (uses .env)
	@$(WITH_ENV) $(GUARD_SERVER) $(CARGO) run -p bragnan-api

dev-worker: ## Run only the worker (uses .env)
	@$(WITH_ENV) $(GUARD_SERVER) $(CARGO) run -p bragnan-worker

dev-web: ## Run only the web app (Next.js dev server on :3000)
	@$(GUARD_SERVER) pnpm --filter @bragnan/web dev

.PHONY: translate
translate: ## Write the texts missing from the other languages (LOCALE=code for one; needs a Vercel AI Gateway key)
	node scripts/translate.mjs $(LOCALE)
