---
title: Docker
description: The imulup container images, and running them with Docker Compose.
---

Docker is the recommended way to run imulup. The images include a language toolchain, and they come with
[privilege separation](/security/privilege-separation/) already set up.

## Images

Images are published to `ghcr.io/imulup/imulup` for `linux/amd64` and `linux/arm64`. There's one per Pulumi language,
plus a `base` image with no language runtime:

| Tag | Toolchain | Size (amd64) |
| --- | --- | --- |
| `<version>`, `latest` | none: Pulumi YAML programs only | ~290 MB |
| `<version>-nodejs`, `nodejs` | Node.js 26, npm, pnpm 10, Yarn 1 | ~560 MB |
| `<version>-python`, `python` | Python 3.13, pip, uv, Poetry | ~520 MB |
| `<version>-go`, `go` | Go 1.26 | ~640 MB |
| `<version>-dotnet`, `dotnet` | .NET SDK 8.0 | ~1.1 GB |
| `<version>-java`, `java` | OpenJDK 21, Maven, Gradle | ~1 GB |

`<version>` has no `v` prefix, for example `0.5.0-python`. Pin a version tag in production so an upgrade only
happens when you choose it.

All images are based on Debian 13 (trixie), and their language versions match Pulumi's own images. Pulumi YAML programs
work in every image. If a repository mixes languages, or needs other versions or tools, [build your own image](#adding-tools).

### The Pulumi CLI

The images don't include the Pulumi CLI. Each image sets `IMULUP_PULUMI_VERSION` to the Pulumi version it was built
with. imulup downloads that version the first time it plans, checks it, and keeps it in `/data/tools/`, so it survives
restarts as long as `/data` is a volume. Repos can pick another version with `pulumi_version` in `imulup.yaml`. See
[Pulumi versions](/pulumi/versions/).

The host therefore needs access to `get.pulumi.com`, or a mirror. Java programs also download Pulumi's Java language
plugin into the step user's home directory the first time they run after the container starts.

### What's in the image

- `/usr/local/bin/imulup` is the entrypoint. Pass flags as arguments, or set `IMULUP_*` environment variables.
- `IMULUP_DATA_DIR=/data` is declared as a volume. It holds the lock state, git mirrors, PR checkouts and the
  downloaded Pulumi CLIs.
- Port `4141` is exposed.
- There are two users:
  - `imulup` (uid 10001) runs the server.
  - `imulup-runner` (uid 10002, home `/home/imulup-runner`) runs checkouts and workflow steps.

  The image sets `IMULUP_SERVER_USER` and `IMULUP_STEP_USER` to these users. The container must start as root:
  imulup reads its secrets and prepares `/data`, and then drops to `imulup`.

Steps run as `imulup-runner`, so they can't install packages system-wide. Install dependencies into the project or
the runner's home directory instead: a virtualenv, `pip install --user`, a local `node_modules`, and so on. See
[Workflows](/usage/workflows/).

## Docker Compose

The repository has a ready-made Compose setup in [`deploy/`](https://github.com/imulup/imulup/tree/main/deploy):

```sh
cp deploy/.env.example deploy/.env     # fill in the values
cp ~/Downloads/your-app.private-key.pem deploy/github-app.pem
chmod 600 deploy/github-app.pem
docker compose -f deploy/compose.yaml up -d
```

`compose.yaml` looks like this:

```yaml
services:
  imulup:
    image: ghcr.io/imulup/imulup:python
    restart: unless-stopped
    env_file: .env
    environment:
      IMULUP_DATA_DIR: /data
      RUST_LOG: ${RUST_LOG:-info}
    ports:
      - "${IMULUP_PUBLISH_PORT:-4141}:4141"
    volumes:
      - imulup-data:/data
    secrets:
      - gh_app_key
    healthcheck:
      test: ["CMD", "curl", "-fsS", "http://localhost:4141/healthz"]
      interval: 30s
      timeout: 5s
      retries: 3
      start_period: 10s

volumes:
  imulup-data:

secrets:
  gh_app_key:
    file: ./github-app.pem
```

And this is the minimum `.env` for a GitHub App:

```sh
IMULUP_GH_APP_ID=123456
IMULUP_GH_APP_KEY_FILE=/run/secrets/gh_app_key
IMULUP_GH_WEBHOOK_SECRET=...
IMULUP_REPO_ALLOWLIST=my-org/infra
PULUMI_ACCESS_TOKEN=...
```

:::caution
The `secrets:` block only mounts the key file at `/run/secrets/gh_app_key`. You still have to point imulup at it with
`IMULUP_GH_APP_KEY_FILE`. Without that variable, imulup exits with
`the following required arguments were not provided: <--gh-app-key …|--gh-app-key-file …>`.
:::

:::caution
Don't leave unused options set to an empty value, such as `IMULUP_GH_TOKEN=`. An empty variable still counts as set,
so it conflicts with `IMULUP_GH_APP_ID`. Comment out the lines you don't use.
:::

If you authenticate with a [token](/github/token/) instead, set `IMULUP_GH_TOKEN` and `IMULUP_GH_USER`, and
remove both `secrets:` blocks.

To put imulup behind a reverse proxy on the same host, publish it on loopback only with
`IMULUP_PUBLISH_PORT=127.0.0.1:4141`. See [Running in production](/install/production/).

## `docker run`

```sh
docker run -d --name imulup -p 4141:4141 \
  -e IMULUP_GH_APP_ID -e IMULUP_GH_WEBHOOK_SECRET -e IMULUP_REPO_ALLOWLIST -e PULUMI_ACCESS_TOKEN \
  -e IMULUP_GH_APP_KEY_FILE=/run/secrets/app.pem \
  -v /etc/imulup/app.pem:/run/secrets/app.pem:ro \
  -v imulup-data:/data \
  ghcr.io/imulup/imulup:0.5.0-python
```

## Adding tools

To add tools your workflows need, such as a cloud CLI or a second language, build on top of a published image. Start
from `base` and install what you need, or from the closest language image:

```dockerfile
FROM ghcr.io/imulup/imulup:0.5.0-nodejs
RUN apt-get update && apt-get install -y --no-install-recommends awscli \
    && rm -rf /var/lib/apt/lists/*
```

Install tools system-wide as root, as above. Workflow steps run as `imulup-runner` and can't.

To bake the Pulumi CLI into your image instead of downloading it, for a host without internet access, say, install it
on the `PATH` and unset the default version:

```dockerfile
FROM ghcr.io/imulup/imulup:0.5.0-python
RUN curl -fsSL https://get.pulumi.com/ | sh -s -- --version 3.277.0 --install-root /opt/pulumi --no-edit-path
ENV PATH=/opt/pulumi/bin:$PATH \
    IMULUP_PULUMI_VERSION=
```

## Building the images

The images are built from one `Dockerfile` with [Bake](https://docs.docker.com/build/bake/). `PULUMI_VERSION` in
`docker-bake.hcl` sets the images' default Pulumi version.

```sh
docker buildx bake --load                # all variants for the local platform
docker buildx bake --load nodejs         # just one
VERSION=0.5.0 REGISTRY=ghcr.io/acme docker buildx bake --push \
  --set '*.platform=linux/amd64,linux/arm64'
scripts/smoke-test-image.sh imulup:python python   # build a Pulumi template project and preview it
```
