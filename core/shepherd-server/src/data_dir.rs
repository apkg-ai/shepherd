use std::ffi::OsString;
use std::fs::{self, DirBuilder};
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::PathBuf;

use anyhow::{Context, bail};

#[cfg(test)]
mod tests;

/// Platform default (plan/13). Relative or empty `XDG_DATA_HOME` values are
/// ignored, as the XDG Base Directory spec requires; HOME is only a fallback.
pub fn default_data_dir(
    home: Option<OsString>,
    xdg_data_home: Option<OsString>,
) -> anyhow::Result<PathBuf> {
    let absolute = |value: Option<OsString>| value.map(PathBuf::from).filter(|p| p.is_absolute());
    let home_dir = || absolute(home).context("HOME is unset or not absolute; pass --data-dir");
    if cfg!(target_os = "macos") {
        return Ok(home_dir()?.join("Library/Application Support/Shepherd/v1"));
    }
    match absolute(xdg_data_home) {
        Some(base) => Ok(base.join("shepherd/v1")),
        None => Ok(home_dir()?.join(".local/share/shepherd/v1")),
    }
}

/// Creates missing directories as 0700. An existing directory is never
/// re-permissioned: if others could reach it, the owner must decide.
pub fn ensure_private_dir(dir: PathBuf) -> anyhow::Result<PathBuf> {
    DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&dir)
        .with_context(|| format!("failed to create data dir {}", dir.display()))?;
    let mode = fs::metadata(&dir)
        .with_context(|| format!("failed to inspect data dir {}", dir.display()))?
        .permissions()
        .mode();
    if mode & 0o077 != 0 {
        bail!(
            "data dir {} is accessible by group or others (mode {:o}); \
             run `chmod 700 {}` once you have checked its contents",
            dir.display(),
            mode & 0o777,
            dir.display()
        );
    }
    Ok(dir)
}
