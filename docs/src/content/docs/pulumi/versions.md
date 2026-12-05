---
title: Pulumi versions
description: Pin the Pulumi CLI version per server, repository or project, and have imulup download it.
---

By default, imulup runs whichever `pulumi` is on its `PATH`, or the one `--pulumi-bin` points to. You can instead pin a
version, and imulup downloads that version of the Pulumi CLI, checks it, and caches it.

The [Docker images](/install/docker/) don't include the Pulumi CLI. They set `IMULUP_PULUMI_VERSION` to the version
they were built with, so they download it on first use, and repos can still pick another version.

## Choosing a version

Versions can be set in three places. The most specific one wins:

1. **Per project**, with `pulumi_version` on the project in `imulup.yaml`
2. **Per repository**, with `pulumi_version` at the top of `imulup.yaml`
3. **For the whole server**, with `--pulumi-version` / `IMULUP_PULUMI_VERSION`

If none of these is set, imulup runs `--pulumi-bin`, as before.

```yaml title="imulup.yaml"
version: 1
pulumi_version: 3.277.0          # every project in this repo

projects:
  - dir: network
    stack: prod
  - dir: legacy
    stack: prod
    pulumi_version: 3.200.0      # this project only
```

Versions must be exact, such as `3.277.0` or `3.278.0-alpha.1`. A leading `v` is accepted. Ranges and `latest`
aren't supported, so a plan and its apply always use the same CLI.

Because `imulup.yaml` is read from the PR, a PR can change the version it runs with. You can review a version bump
like any other change, and the plan shows its effect before anyone applies it.

## How the CLI is used

For a project with a version, imulup:

- runs the built-in `preview` and `up` steps with that CLI, ignoring `--pulumi-bin`, and
- puts its directory first on the `PATH` of every step. `run:` steps such as `pulumi install` or
  `pulumi stack select` then use the same version.

The download includes Pulumi's language hosts for Node.js, Python, Go, .NET and YAML. The language runtimes
themselves (`node`, `python`, `go`, `dotnet`, a JDK) still have to be installed on the host or in the image.

## Downloads and the cache

The first time a version is needed, imulup (as the server user):

1. downloads `pulumi-<version>-checksums.txt` and `pulumi-v<version>-<os>-<arch>.tar.gz` from
   `https://get.pulumi.com/releases/sdk/`
2. checks the archive's SHA-256 against the checksums file, and refuses it if they differ
3. unpacks it into `<data-dir>/tools/pulumi/<version>/`

Later runs reuse the cached copy. A download is about 100 MB, and an unpacked version takes about 270 MB on disk. If
two jobs need the same new version at once, imulup downloads it only once.

If the download or the check fails, the project fails with the reason in the PR comment, and nothing runs. The next
plan tries again.

imulup doesn't delete old versions. To reclaim space, stop imulup and delete directories under
`<data-dir>/tools/pulumi/`.

### Security

- With [privilege separation](/security/privilege-separation/), the cache belongs to the server user. Steps can run
  the CLI but can't change it. Otherwise one PR could replace the `pulumi` binary that another PR's apply runs.
- The checksums file comes from the same server as the archive. The check catches corruption and tampering on the
  way, but not a compromised download server.

## Mirrors and air-gapped hosts

To download from somewhere other than `get.pulumi.com`, set `--pulumi-download-url` / `IMULUP_PULUMI_DOWNLOAD_URL` to a
server with the same layout:

```text
<url>/releases/sdk/pulumi-3.277.0-checksums.txt
<url>/releases/sdk/pulumi-v3.277.0-linux-x64.tar.gz
<url>/releases/sdk/pulumi-v3.277.0-linux-arm64.tar.gz
```

On a host with no internet access, you can also seed the cache yourself. Unpack the release so that
`<data-dir>/tools/pulumi/<version>/pulumi/pulumi` exists, owned by the server user, with mode `0755`. imulup then never
downloads that version.

## Platforms

imulup downloads Linux and macOS builds for x86-64 and arm64. On other platforms, leave the version unset and use
`--pulumi-bin`.
