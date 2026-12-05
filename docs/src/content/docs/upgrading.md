---
title: Upgrade notes
description: What changed in each imulup release, and what to do when you upgrade.
---

imulup follows [semantic versioning](https://semver.org/). Before 1.0, a minor release (0.4 to 0.5) can include
breaking changes, and a patch release (0.5.0 to 0.5.1) doesn't. Read the notes for every minor version you skip. Each
version is a [release](https://github.com/imulup/imulup/releases) on GitHub, and
[`CHANGELOG.md`](https://github.com/imulup/imulup/blob/main/CHANGELOG.md) lists every change.

A breaking change is anything that can stop an existing setup working: removed or renamed flags and `IMULUP_*`
variables, `imulup.yaml` fields and comment commands, changes to what an image tag contains, and data directory
changes. This page explains each one and what to do about it.

To upgrade a Docker deployment, change the image tag and recreate the container. State in `/data` carries over.

```sh
docker compose -f deploy/compose.yaml pull
docker compose -f deploy/compose.yaml up -d
```

## Unreleased

- **New:** [Pulumi versions](/pulumi/versions/). Set `pulumi_version` in `imulup.yaml`, per repository or per
  project, or `--pulumi-version` on the server. imulup then downloads that Pulumi CLI, verifies its checksum, and
  caches it under `<data-dir>/tools/`.

- **New:** [prebuilt binaries](/install/binary/) for Linux (x86-64, arm64, statically linked), with a shell
  installer, on each [GitHub release](https://github.com/imulup/imulup/releases).
- **Changed: the Docker images.** They no longer bundle the Pulumi CLI, and they're built on slim language images
  instead of `pulumi/pulumi-*`. See [Docker](/install/docker/#images).

When upgrading:

1. **`imulup:<version>` and `latest` are now the `base` image**, with no language runtime. It used to have every
   language. If your programs aren't Pulumi YAML, switch to a language tag such as `<version>-nodejs`, or
   [build your own image](/install/docker/#adding-tools) from `base`.
2. **The images download the Pulumi CLI on first use.** They set `IMULUP_PULUMI_VERSION` to the Pulumi version
   they were built with, so the first plan after an upgrade downloads it (about 100 MB) into `/data/tools/`. The host
   needs access to `get.pulumi.com`, or a mirror set with `IMULUP_PULUMI_DOWNLOAD_URL`. For hosts without internet
   access, see [Pulumi versions](/pulumi/versions/#mirrors-and-air-gapped-hosts).
3. **The images are now based on Debian 13 (trixie).** Language versions match Pulumi's own images: Node.js 26,
   Python 3.13, Go 1.26, .NET 8 and Java 21. Workflows that depend on other versions need a custom image.

Outside Docker, nothing changes unless you set a Pulumi version.

## 0.4.0

- **Fixed:** `pulumi install` and other tools that list parent directories failed with
  `open /data: permission denied`. The data directory is now mode `0755`, so the step user can list it.
  `state.json` stays `0600`.

Nothing to do: imulup fixes the mode at startup.

## 0.3.0

- **New:** [automerge](/usage/automerge/). imulup can merge a PR once every planned project is applied,
  with `--automerge`, `--automerge-method`, or `automerge:` in `imulup.yaml`.

Automerge is off by default. To use it with a GitHub App, change **Contents** to *Read and write*, and accept the new
permission on each installation.

## 0.2.0

This release changes how imulup runs. Read it before upgrading from 0.1.

- **New:** [GitHub App](/github/app/) authentication, with `--gh-app-id` and `--gh-app-key-file`, using
  per-repository, least-privilege installation tokens.
- **New:** [privilege separation](/security/privilege-separation/). The Docker images now run the server
  as `imulup` and PR code as `imulup-runner`.
- **Changed:** imulup refuses to start if the app key file is readable by group or others.
- **Changed:** imulup refuses an `imulup.yaml` that is a symlink.
- **Changed:** imulup marks itself non-dumpable on Linux.
- **Changed:** `--gh-user` is optional with a GitHub App. It defaults to `<app-slug>[bot]`.

When upgrading:

1. **Steps no longer run as root in the images.** Workflows that install packages system-wide (`pip install`,
   `npm install -g`, `apt-get`) fail. Use a virtualenv or project-local installs (see
   [Workflows](/usage/workflows/#installing-dependencies)), or bake tools into a custom image.
2. **Files that steps need must be readable by `imulup-runner`** (uid 10002), for example a mounted cloud credentials
   file.
3. **The container must start as root.** If you run it with `--user`, or `runAsUser` in Kubernetes, remove that.
   To keep the old behavior, set `IMULUP_SERVER_USER=` and `IMULUP_STEP_USER=` to empty values. That isn't
   recommended.
4. **Existing data is migrated.** imulup re-owns the existing `/data` contents for the new users at startup.

## 0.1.0

The first release.
