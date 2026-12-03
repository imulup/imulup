# syntax=docker/dockerfile:1
#
# One Dockerfile for every imulup image. VARIANT picks the language toolchain:
#   base                                no language runtime: Pulumi YAML programs, or a base to build on
#   nodejs | python | go | dotnet | java
# No image bundles the Pulumi CLI. imulup downloads the version in IMULUP_PULUMI_VERSION (or a repo's
# `pulumi_version`) into /data/tools on first use. Use docker-bake.hcl to build every variant.
#
# Language versions follow Pulumi's own images (pulumi/pulumi-docker-containers).
ARG VARIANT=base
ARG PULUMI_VERSION=3.277.0
ARG NODE_VERSION=26
ARG PYTHON_VERSION=3.13
ARG GO_VERSION=1.26.10
ARG DOTNET_VERSION=8.0
ARG JAVA_VERSION=21

FROM rust:1-bookworm AS build
WORKDIR /src
# Build dependencies first so source-only changes reuse this layer.
COPY Cargo.toml Cargo.lock ./
# Cargo.toml declares a test target, so its file must exist for the manifest to parse.
RUN mkdir src tests && echo 'fn main() {}' > src/main.rs && touch src/lib.rs \
    && echo 'fn main() {}' > tests/privsep.rs \
    && cargo build --release --locked \
    && rm -rf src
COPY src ./src
RUN touch src/main.rs src/lib.rs && cargo build --release --locked

# --- Language toolchains -------------------------------------------------------------------------

FROM debian:trixie-slim AS base-runtime

FROM node:${NODE_VERSION}-trixie-slim AS nodejs-runtime
RUN npm install --global --no-fund --no-audit pnpm@10 yarn@1 && npm cache clean --force

FROM python:${PYTHON_VERSION}-slim-trixie AS python-runtime
# Pulumi.yaml can pick pip, uv or poetry as the Python toolchain.
RUN pip install --no-cache-dir uv poetry

FROM golang:${GO_VERSION}-trixie AS go-toolchain
FROM debian:trixie-slim AS go-runtime
COPY --from=go-toolchain /usr/local/go /usr/local/go
ENV GOPATH=/go \
    CGO_ENABLED=0 \
    PATH=/usr/local/go/bin:/go/bin:$PATH
RUN mkdir -p /go

FROM mcr.microsoft.com/dotnet/sdk:${DOTNET_VERSION} AS dotnet-toolchain
FROM debian:trixie-slim AS dotnet-runtime
RUN apt-get update && apt-get install -y --no-install-recommends libssl3t64 libstdc++6 zlib1g \
    && rm -rf /var/lib/apt/lists/*
COPY --from=dotnet-toolchain /usr/share/dotnet /usr/share/dotnet
RUN ln -s /usr/share/dotnet/dotnet /usr/local/bin/dotnet
ENV DOTNET_ROOT=/usr/share/dotnet \
    DOTNET_SYSTEM_GLOBALIZATION_INVARIANT=1 \
    DOTNET_ROLL_FORWARD=Major \
    DOTNET_CLI_TELEMETRY_OPTOUT=1 \
    DOTNET_NOLOGO=1

FROM debian:trixie-slim AS java-runtime
ARG JAVA_VERSION
RUN apt-get update && apt-get install -y --no-install-recommends \
       "openjdk-${JAVA_VERSION}-jdk-headless" maven gradle \
    && rm -rf /var/lib/apt/lists/*

# --- imulup ------------------------------------------------------------------------------------

FROM ${VARIANT}-runtime
ARG VARIANT
ARG PULUMI_VERSION
# git for checkouts, curl for health checks.
RUN apt-get update && apt-get install -y --no-install-recommends git ca-certificates curl \
    && rm -rf /var/lib/apt/lists/*
# imulup starts as root to read its secrets, then runs as `imulup`. PR code (checkouts and
# steps) runs as `imulup-runner`, which can't read imulup's secrets, state, or process. The
# fixed, high ids avoid matching the owner of files bind-mounted from the host.
RUN groupadd --system --gid 10001 imulup \
    && useradd --system --uid 10001 --gid imulup --home-dir /nonexistent --no-create-home \
       --shell /usr/sbin/nologin imulup \
    && groupadd --gid 10002 imulup-runner \
    && useradd --uid 10002 --gid imulup-runner --create-home --home-dir /home/imulup-runner \
       --shell /bin/sh imulup-runner \
    && if [ -d /go ]; then chown imulup-runner:imulup-runner /go; fi
COPY --from=build /src/target/release/imulup /usr/local/bin/imulup
LABEL org.opencontainers.image.title="imulup" \
      org.opencontainers.image.description="Atlantis-style pull request automation for Pulumi" \
      org.opencontainers.image.source="https://github.com/imulup/imulup" \
      io.imulup.variant="${VARIANT}" \
      io.imulup.pulumi-version="${PULUMI_VERSION}"
ENV IMULUP_DATA_DIR=/data \
    IMULUP_SERVER_USER=imulup \
    IMULUP_STEP_USER=imulup-runner \
    IMULUP_PULUMI_VERSION=${PULUMI_VERSION}
VOLUME /data
EXPOSE 4141
ENTRYPOINT ["/usr/local/bin/imulup"]
