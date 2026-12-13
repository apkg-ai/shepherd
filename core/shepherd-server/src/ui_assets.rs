use std::path::{Path, PathBuf};

use anyhow::{Context, bail};

#[cfg(test)]
mod tests;

/// An explicit directory wins; otherwise the release layout beside the
/// executable (plan/13), never the working directory.
pub fn resolve(explicit: Option<PathBuf>, exe: &Path) -> anyhow::Result<PathBuf> {
    let dir = match explicit {
        Some(dir) => dir,
        None => packaged_dir(exe)?,
    };
    if !dir.join("index.html").is_file() {
        bail!(
            "UI assets not found: {} is missing; a release install keeps them in \
             share/shepherd/ui beside bin/, so reinstall from the archive or pass \
             --ui-dir (SHEPHERD_UI_DIR)",
            dir.join("index.html").display()
        );
    }
    Ok(dir)
}

fn packaged_dir(exe: &Path) -> anyhow::Result<PathBuf> {
    // Canonical, so a symlink to bin/shepherd-server still finds its own share/.
    let exe = exe
        .canonicalize()
        .with_context(|| format!("failed to resolve executable {}", exe.display()))?;
    let root = exe
        .parent()
        .and_then(Path::parent)
        .with_context(|| format!("{} is not inside a bin/ directory", exe.display()))?;
    Ok(root.join("share/shepherd/ui"))
}
