.PHONY: docker-build docker-build-multiarch

IMAGE_REPO ?= ghcr.io/OWNER/bragnan
IMAGE_TAG ?= dev

docker-build: ## Build the server image for the local architecture
	@docker build -f deploy/docker/server.Dockerfile -t $(IMAGE_REPO)-server:$(IMAGE_TAG) .

docker-build-multiarch: ## Build amd64+arm64 server images with buildx (does not push)
	@docker buildx build --platform linux/amd64,linux/arm64 -f deploy/docker/server.Dockerfile -t $(IMAGE_REPO)-server:$(IMAGE_TAG) .
