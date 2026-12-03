//! Downloads, verifies, and caches the Pulumi CLI versions that repos ask for (`pulumi_version`).
//!
//! Versions live in `<data-dir>/tools/pulumi/<version>/pulumi/`. imulup (the server user) writes
//! them; PR code only reads and runs them. Steps from every PR share one step user, so if they could
//! write here, one PR could plant a tampered `pulumi` for another PR's apply.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;
use tokio::sync::Mutex as AsyncMutex;
use tracing::info;

/// The Pulumi CLI archive is ~100 MB; anything far larger is not a Pulumi release.
const MAX_ARCHIVE_BYTES: u64 = 1 << 30;

pub struct PulumiVersions {
    dir: PathBuf,
    base_url: String,
    http: reqwest::Client,
    /// One install at a time per version.
    installing: std::sync::Mutex<HashMap<String, Arc<AsyncMutex<()>>>>,
}

/// Checks a version is a plain `X.Y.Z` (optionally with a `-prerelease` suffix) and strips a
/// leading `v`. Versions become path components and URL segments, so nothing else is allowed.
pub fn validate_version(version: &str) -> Result<&str> {
    let v = version.strip_prefix('v').unwrap_or(version);
    let (core, pre) = match v.split_once('-') {
        Some((core, pre)) => (core, Some(pre)),
        None => (v, None),
    };
    let numeric = core.split('.').collect::<Vec<_>>();
    let core_ok = numeric.len() == 3
        && numeric
            .iter()
            .all(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    let pre_ok = pre.is_none_or(|p| {
        !p.is_empty()
            && p.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
    });
    ensure!(
        core_ok && pre_ok,
        "invalid Pulumi version `{version}` (expected an exact version such as 3.277.0)"
    );
    Ok(v)
}

/// The release archive name for this platform, e.g. `pulumi-v3.277.0-linux-x64.tar.gz`.
pub fn archive_name(version: &str) -> Result<String> {
    let os = match std::env::consts::OS {
        "linux" => "linux",
        "macos" => "darwin",
        other => bail!("downloading Pulumi isn't supported on {other}"),
    };
    let arch = match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        other => bail!("downloading Pulumi isn't supported on {other}"),
    };
    Ok(format!("pulumi-v{version}-{os}-{arch}.tar.gz"))
}

/// Finds `name`'s SHA-256 in a `sha256sum`-style checksums file.
fn checksum_for(sums: &str, name: &str) -> Option<String> {
    sums.lines().find_map(|line| {
        let mut parts = line.split_whitespace();
        let hash = parts.next()?;
        let file = parts.next()?.trim_start_matches('*');
        (file == name && hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()))
            .then(|| hash.to_ascii_lowercase())
    })
}

impl PulumiVersions {
    pub fn new(data_dir: &Path, base_url: &str) -> Result<Self> {
        let http = reqwest::Client::builder()
            .user_agent(concat!("imulup/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(Duration::from_secs(30))
            .timeout(Duration::from_secs(15 * 60))
            .build()?;
        // Steps run in other directories, so the CLI's path must not be relative.
        let dir = std::path::absolute(data_dir.join("tools").join("pulumi"))?;
        Ok(Self {
            dir,
            base_url: base_url.trim_end_matches('/').to_string(),
            http,
            installing: std::sync::Mutex::default(),
        })
    }

    /// Returns the directory holding the `pulumi` binary for `version`, downloading it first if
    /// needed.
    pub async fn ensure(&self, version: &str) -> Result<PathBuf> {
        let version = validate_version(version)?;
        let bin_dir = self.dir.join(version).join("pulumi");
        if bin_dir.join("pulumi").is_file() {
            return Ok(bin_dir);
        }
        let lock = self
            .installing
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .entry(version.to_string())
            .or_default()
            .clone();
        let _guard = lock.lock().await;
        if !bin_dir.join("pulumi").is_file() {
            self.install(version)
                .await
                .with_context(|| format!("installing Pulumi {version}"))?;
        }
        Ok(bin_dir)
    }

    async fn install(&self, version: &str) -> Result<()> {
        let name = archive_name(version)?;
        let base = &self.base_url;
        let sums_url = format!("{base}/releases/sdk/pulumi-{version}-checksums.txt");
        let archive_url = format!("{base}/releases/sdk/{name}");
        info!(version, "downloading Pulumi from {archive_url}");

        let sums = self
            .get(&sums_url)
            .await?
            .text()
            .await
            .with_context(|| format!("reading {sums_url}"))?;
        let expected = checksum_for(&sums, &name)
            .with_context(|| format!("{sums_url} has no checksum for {name}"))?;

        std::fs::create_dir_all(&self.dir)?;
        // The step user must be able to reach the CLI whatever imulup's umask was.
        if let Some(tools) = self.dir.parent() {
            set_mode(tools, 0o755)?;
        }
        set_mode(&self.dir, 0o755)?;
        // Guarded by the per-version lock; a leftover from an interrupted install is discarded.
        let staging = self.dir.join(format!(".staging-{version}"));
        if staging.exists() {
            std::fs::remove_dir_all(&staging)?;
        }
        std::fs::create_dir(&staging)?;
        let result = self
            .download_and_unpack(&archive_url, &expected, &staging, version)
            .await;
        let _ = std::fs::remove_dir_all(&staging);
        result
    }

    async fn download_and_unpack(
        &self,
        url: &str,
        expected: &str,
        staging: &Path,
        version: &str,
    ) -> Result<()> {
        let archive = staging.join("pulumi.tar.gz");
        let mut resp = self.get(url).await?;
        let mut file = tokio::fs::File::create(&archive).await?;
        let mut hasher = Sha256::new();
        let mut size: u64 = 0;
        while let Some(chunk) = resp
            .chunk()
            .await
            .with_context(|| format!("downloading {url}"))?
        {
            size += chunk.len() as u64;
            ensure!(size <= MAX_ARCHIVE_BYTES, "{url} is larger than 1 GiB");
            hasher.update(&chunk);
            file.write_all(&chunk).await?;
        }
        file.flush().await?;
        drop(file);
        let actual = hex::encode(hasher.finalize());
        ensure!(
            actual == expected,
            "checksum mismatch for {url}: expected {expected}, got {actual}"
        );

        let out = staging.join(version);
        std::fs::create_dir(&out)?;
        let status = tokio::process::Command::new("tar")
            .arg("-xzf")
            .arg(&archive)
            .arg("-C")
            .arg(&out)
            .status()
            .await
            .context("running tar")?;
        ensure!(status.success(), "unpacking {url} failed ({status})");
        let bin = out.join("pulumi").join("pulumi");
        ensure!(
            bin.symlink_metadata().is_ok_and(|m| m.is_file()),
            "{url} doesn't contain pulumi/pulumi"
        );
        make_world_readable(&out)?;
        let target = self.dir.join(version);
        if target.exists() {
            // A broken earlier install: `ensure` found no binary in it.
            std::fs::remove_dir_all(&target)?;
        }
        std::fs::rename(&out, &target)?;
        info!(version, "installed Pulumi");
        Ok(())
    }

    async fn get(&self, url: &str) -> Result<reqwest::Response> {
        let resp = self
            .http
            .get(url)
            .send()
            .await
            .with_context(|| format!("fetching {url}"))?;
        let status = resp.status();
        ensure!(status.is_success(), "fetching {url} returned {status}");
        Ok(resp)
    }
}

fn set_mode(path: &Path, mode: u32) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
            .with_context(|| format!("chmod {}", path.display()))?;
    }
    #[cfg(not(unix))]
    let _ = (path, mode);
    Ok(())
}

/// Lets the step user read and run the unpacked CLI, whatever the umask: directories become
/// `0755`, executables `0755`, other files `0644`. Symlinks are left alone.
fn make_world_readable(root: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut stack = vec![root.to_path_buf()];
        while let Some(path) = stack.pop() {
            let meta = path.symlink_metadata()?;
            let mode = if meta.is_dir() {
                for entry in std::fs::read_dir(&path)? {
                    stack.push(entry?.path());
                }
                0o755
            } else if meta.is_file() {
                if meta.permissions().mode() & 0o111 != 0 {
                    0o755
                } else {
                    0o644
                }
            } else {
                continue;
            };
            set_mode(&path, mode)?;
        }
    }
    #[cfg(not(unix))]
    let _ = root;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert_eq!(validate_version("3.277.0").unwrap(), "3.277.0");
        assert_eq!(validate_version("v3.277.0").unwrap(), "3.277.0");
        assert_eq!(
            validate_version("3.278.0-alpha.1").unwrap(),
            "3.278.0-alpha.1"
        );
        for bad in [
            "",
            "3",
            "3.277",
            "latest",
            "3.277.0/../../x",
            "../3.277.0",
            "3.277.0-",
            "3.x.0",
            "3.277.0 ",
            "3.277.0-a/b",
        ] {
            assert!(validate_version(bad).is_err(), "{bad:?} should be rejected");
        }
    }

    #[test]
    fn checksums() {
        let a = "a".repeat(64);
        let b = "B".repeat(64);
        let sums = format!(
            "{a}  pulumi-v3.1.0-darwin-arm64.tar.gz\n{b} *pulumi-v3.1.0-linux-x64.tar.gz\nnot-a-hash  pulumi-v3.1.0-linux-arm64.tar.gz\n"
        );
        assert_eq!(
            checksum_for(&sums, "pulumi-v3.1.0-darwin-arm64.tar.gz"),
            Some(a)
        );
        assert_eq!(
            checksum_for(&sums, "pulumi-v3.1.0-linux-x64.tar.gz"),
            Some("b".repeat(64))
        );
        assert_eq!(
            checksum_for(&sums, "pulumi-v3.1.0-linux-arm64.tar.gz"),
            None
        );
        assert_eq!(checksum_for(&sums, "pulumi-v3.1.0-windows-x64.zip"), None);
    }
}
