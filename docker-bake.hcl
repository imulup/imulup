# Builds every imulup image variant.
#
#   docker buildx bake --load              # all variants, local platform, loaded into docker
#   docker buildx bake --load nodejs       # one variant
#   VERSION=0.2.0 REGISTRY=ghcr.io/acme docker buildx bake --push \
#     --set '*.platform=linux/amd64,linux/arm64'
#
# Tags produced for VERSION=0.2.0:
#   base:   imulup:0.2.0, imulup:latest
#   <lang>: imulup:0.2.0-<lang>, imulup:<lang>
#
# No image bundles the Pulumi CLI; PULUMI_VERSION becomes the images' default IMULUP_PULUMI_VERSION.

variable "REGISTRY" {
  default = ""
}

variable "IMAGE" {
  default = "imulup"
}

variable "VERSION" {
  default = "dev"
}

variable "PULUMI_VERSION" {
  default = "3.277.0"
}

variable "LANGUAGES" {
  default = ["nodejs", "python", "go", "dotnet", "java"]
}

function "repo" {
  params = []
  result = REGISTRY == "" ? IMAGE : "${REGISTRY}/${IMAGE}"
}

group "default" {
  targets = ["base", "lang"]
}

target "_common" {
  context    = "."
  dockerfile = "Dockerfile"
  args = {
    PULUMI_VERSION = PULUMI_VERSION
  }
  labels = {
    "org.opencontainers.image.version" = VERSION
  }
}

target "base" {
  inherits = ["_common"]
  args = {
    VARIANT = "base"
  }
  tags = ["${repo()}:${VERSION}", "${repo()}:latest"]
}

target "lang" {
  name     = lang
  inherits = ["_common"]
  matrix = {
    lang = LANGUAGES
  }
  args = {
    VARIANT = lang
  }
  tags = ["${repo()}:${VERSION}-${lang}", "${repo()}:${lang}"]
}
