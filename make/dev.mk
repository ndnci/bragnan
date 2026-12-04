.PHONY: setup up down restart ps logs dev dev-api dev-worker dev-web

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

dev: up ## Run infra + API + worker + web app in watch mode (Ctrl-C stops the processes, not the infra)
	@scripts/dev.sh

dev-api: ## Run only the API (uses .env)
	@$(WITH_ENV) $(CARGO) run -p bragnan-api

dev-worker: ## Run only the worker (uses .env)
	@$(WITH_ENV) $(CARGO) run -p bragnan-worker

dev-web: ## Run only the web app (Next.js dev server on :3000)
	@pnpm --filter @bragnan/web dev
