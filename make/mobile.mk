.PHONY: mobile mobile-android mobile-setup mobile-stop

# The phone app beside `make dev` (scripts/mobile.sh, docs/operations/mobile.md).

mobile: ## The phone app on your own phone, with Expo Go: shows the code to scan (needs make dev beside it)
	@scripts/mobile.sh phone

mobile-android: ## The phone app in an Android emulator, installed the first time (needs make dev beside it)
	@scripts/mobile.sh android

mobile-setup: ## Only install the Android emulator and its tools in ~/Android/Sdk (YES=1 does not ask)
	@scripts/mobile.sh setup

mobile-stop: ## Stop the Android emulator (what it holds is kept)
	@scripts/mobile.sh stop
