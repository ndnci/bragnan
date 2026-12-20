.PHONY: doctor guard-status backup restore clean prune-build

doctor: ## Diagnose the local environment (tools, ports, infra, config)
	@scripts/doctor.sh

guard-status: ## What a heavy command would get on this computer now, and the one that is running
	@scripts/guard.sh status

backup: ## Back up database + object storage (+ encryption if BACKUP_AGE_RECIPIENT is set)
	@scripts/backup.sh

restore: ## Restore a backup: make restore FILE=backups/xxx.tar[.age] (asks for confirmation)
	@scripts/restore.sh "$(FILE)"

clean: ## Remove JS build outputs (never touches data/ or volumes)
	@find apps packages -maxdepth 3 -type d \( -name .next -o -name dist -o -name .turbo \) -prune -exec rm -rf {} + 2>/dev/null || true
	@echo "JS build outputs removed. Rust artifacts: see 'make prune-build'."

prune-build: ## Dry-run cleanup of old Rust build artifacts (APPLY=1 to delete; MAX_AGE_DAYS=14)
	@scripts/prune-build.sh
