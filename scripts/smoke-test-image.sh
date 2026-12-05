#!/bin/sh
# Smoke-tests an imulup image: checks the binary runs, then, as the step user with the Pulumi CLI
# version the image defaults to, creates a project from a Pulumi template and previews it. That
# exercises the language toolchain the way a PR's plan would.
#
#   scripts/smoke-test-image.sh imulup:python python
#   scripts/smoke-test-image.sh imulup:latest yaml
set -eu
image=$1
template=$2

docker run --rm "$image" --version

docker run --rm --user imulup-runner --entrypoint sh "$image" -ec '
  arch=$(uname -m)
  case "$arch" in x86_64) arch=x64 ;; aarch64) arch=arm64 ;; esac
  curl -fsSL "https://get.pulumi.com/releases/sdk/pulumi-v${IMULUP_PULUMI_VERSION}-linux-${arch}.tar.gz" \
    | tar -xz -C /tmp
  export PATH="/tmp/pulumi:$PATH" \
    PULUMI_BACKEND_URL=file:///tmp/state \
    PULUMI_CONFIG_PASSPHRASE=smoke-test \
    PULUMI_SKIP_UPDATE_CHECK=true \
    CI=true
  mkdir /tmp/state /tmp/project
  cd /tmp/project
  pulumi new "$1" --yes --name smoke --stack dev --non-interactive
  pulumi preview --non-interactive
  echo "smoke test passed: $1 as $(id -un)"
' sh "$template"
