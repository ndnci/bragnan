.PHONY: try dev-vm dev-vm-logs vm-shell vm-stop vm-destroy vm-status

# The disposable dev VM (ADR-0037, scripts/vm.sh): Lima, downloaded into .tools/, nothing shared.

try: ## Production-like install in the dev VM (http://localhost:3180); resumes, keeps the data
	@scripts/vm.sh try

dev-vm: ## The make dev loop inside the dev VM, where real models are allowed (http://localhost:3100)
	@scripts/vm.sh dev

dev-vm-logs: ## Follow the logs of make dev-vm, from another terminal
	@scripts/vm.sh logs

vm-shell: ## A shell in the dev VM
	@scripts/vm.sh shell

vm-stop: ## Stop the dev VM (everything in it is kept)
	@scripts/vm.sh stop

vm-destroy: ## Delete the dev VM and its data, after a confirmation (YES=1 skips it)
	@scripts/vm.sh destroy

vm-status: ## Lima, the dev VM and the size it gets on this computer
	@scripts/vm.sh status
