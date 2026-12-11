.PHONY: docker-build docker-build-aio docker-build-multiarch

IMAGE_REPO ?= bragnan
IMAGE_TAG ?= dev
PLATFORMS ?= linux/amd64,linux/arm64

docker-build: ## Build the server, web and all-in-one images for the local architecture
	@docker build -f deploy/docker/server.Dockerfile -t $(IMAGE_REPO)-server:$(IMAGE_TAG) .
	@docker build -f deploy/docker/web.Dockerfile -t $(IMAGE_REPO)-web:$(IMAGE_TAG) .
	@$(MAKE) --no-print-directory docker-build-aio

docker-build-aio: ## Build the all-in-one image from the server and web images of docker-build
	@docker build -f deploy/docker/all-in-one.Dockerfile --build-arg SERVER_IMAGE=$(IMAGE_REPO)-server:$(IMAGE_TAG) \
		--build-arg WEB_IMAGE=$(IMAGE_REPO)-web:$(IMAGE_TAG) -t $(IMAGE_REPO):$(IMAGE_TAG) .

docker-build-multiarch: ## Build amd64+arm64 images with buildx (does not push; CI publishes tags)
	@docker buildx build --platform $(PLATFORMS) -f deploy/docker/server.Dockerfile -t $(IMAGE_REPO)-server:$(IMAGE_TAG) .
	@docker buildx build --platform $(PLATFORMS) -f deploy/docker/web.Dockerfile -t $(IMAGE_REPO)-web:$(IMAGE_TAG) .
