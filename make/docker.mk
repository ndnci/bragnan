.PHONY: docker-build docker-build-multiarch

IMAGE_REPO ?= bragnan
IMAGE_TAG ?= dev
PLATFORMS ?= linux/amd64,linux/arm64

docker-build: ## Build the server and web images for the local architecture
	@docker build -f deploy/docker/server.Dockerfile -t $(IMAGE_REPO)-server:$(IMAGE_TAG) .
	@docker build -f deploy/docker/web.Dockerfile -t $(IMAGE_REPO)-web:$(IMAGE_TAG) .

docker-build-multiarch: ## Build amd64+arm64 images with buildx (does not push; CI publishes tags)
	@docker buildx build --platform $(PLATFORMS) -f deploy/docker/server.Dockerfile -t $(IMAGE_REPO)-server:$(IMAGE_TAG) .
	@docker buildx build --platform $(PLATFORMS) -f deploy/docker/web.Dockerfile -t $(IMAGE_REPO)-web:$(IMAGE_TAG) .
