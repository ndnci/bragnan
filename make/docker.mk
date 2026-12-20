.PHONY: docker-build docker-build-aio docker-build-multiarch

IMAGE_REPO ?= bragnan
IMAGE_TAG ?= dev
PLATFORMS ?= linux/amd64,linux/arm64

# BuildKit compiles outside the guard's control group: it is told how many jobs fit instead.
BUILD_JOBS = $(addprefix --build-arg CARGO_BUILD_JOBS=,$(shell scripts/guard.sh jobs))

docker-build: ## Build the server, web and all-in-one images for the local architecture
	@$(GUARD) docker build $(BUILD_JOBS) -f deploy/docker/server.Dockerfile -t $(IMAGE_REPO)-server:$(IMAGE_TAG) .
	@$(GUARD) docker build -f deploy/docker/web.Dockerfile -t $(IMAGE_REPO)-web:$(IMAGE_TAG) .
	@$(MAKE) --no-print-directory docker-build-aio

docker-build-aio: ## Build the all-in-one image from the server and web images of docker-build
	@$(GUARD) docker build -f deploy/docker/all-in-one.Dockerfile --build-arg SERVER_IMAGE=$(IMAGE_REPO)-server:$(IMAGE_TAG) \
		--build-arg WEB_IMAGE=$(IMAGE_REPO)-web:$(IMAGE_TAG) -t $(IMAGE_REPO):$(IMAGE_TAG) .

docker-build-multiarch: ## Build amd64+arm64 images with buildx (does not push; CI publishes tags)
	@$(GUARD) docker buildx build --platform $(PLATFORMS) $(BUILD_JOBS) -f deploy/docker/server.Dockerfile -t $(IMAGE_REPO)-server:$(IMAGE_TAG) .
	@$(GUARD) docker buildx build --platform $(PLATFORMS) -f deploy/docker/web.Dockerfile -t $(IMAGE_REPO)-web:$(IMAGE_TAG) .
