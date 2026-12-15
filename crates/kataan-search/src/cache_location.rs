use std::path::{Component, Path};

/// Even a lookup may create the SQLite cache. Check its location before
/// opening it, including a symlinked cache root and not-yet-created parents.
pub fn check_read_only_cache(vault: &Path) -> anyhow::Result<()> {
    let root = vault.canonicalize()?;
    let path = std::env::current_dir()?.join(super::default_index_path(vault));
    // SQLite follows even a *dangling* link when creating a database. Checking
    // only the canonical path of the nearest existing parent misses that case.
    for suffix in ["", "-wal", "-shm", "-journal"] {
        let mut file = path.as_os_str().to_owned();
        file.push(suffix);
        let metadata = match std::fs::symlink_metadata(file) {
            Ok(metadata) => metadata,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e.into()),
        };
        anyhow::ensure!(
            metadata.is_file(),
            "read-only vault: use a regular, unlinked search cache"
        );
        #[cfg(unix)]
        anyhow::ensure!(
            std::os::unix::fs::MetadataExt::nlink(&metadata) == 1,
            "read-only vault: search cache has multiple hard links"
        );
    }
    let mut existing = path.as_path();
    while !existing.try_exists()? {
        existing = existing
            .parent()
            .ok_or_else(|| anyhow::anyhow!("cannot resolve search cache"))?;
    }
    let suffix = path.strip_prefix(existing)?;
    if suffix.components().any(|c| c == Component::ParentDir)
        || existing.canonicalize()?.join(suffix).starts_with(root)
    {
        anyhow::bail!("read-only vault: set XDG_CACHE_HOME to a directory outside the vault");
    }
    Ok(())
}
