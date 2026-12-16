//! Which files are worth putting in a full-text index, and how much of one.
//!
//! Not the same question as "can the server preview this": that asks whether
//! there is a lexer, and answers yes for anything the highlighter knows. This
//! asks whether a person would ever search for words inside the file, which is
//! narrower — a lockfile has a lexer and nothing anyone looks for.
//!
//! Measured against a real vault before choosing. With gitignore applied it
//! holds 384 JSON (mostly relationship-intelligence records), 82 `.astro`, 64
//! `.ts`, 25 `.mjs`, 11 HTML and 8 text files: about 419 files and 6.4 MB, with
//! one outlier at 1.8 MB. Doubling the item count is the real cost, and it buys
//! search over roughly half the prose in the vault.

use anyhow::{ensure, Result};
use std::{io::Read, path::Path};

/// Extensions worth indexing.
///
/// An allow-list, not a deny-list: a vault accumulates build output, binaries
/// and vendored trees, and guessing which of those is text means indexing a
/// `.o` file the first time one appears under a name nobody predicted.
///
/// Formatting is pinned: the groupings are how this list stays reviewable, and
/// rustfmt reflows the entries across them.
#[rustfmt::skip]
const INDEXABLE: &[&str] = &[
    // Data and prose
    "txt", "csv", "tsv", "json", "yaml", "yml", "toml", "xml", "rst", "org",
    // Markup the vault authors by hand
    "html", "htm", "astro", "svg",
    // Source
    "rs", "ts", "tsx", "js", "jsx", "mjs", "cjs", "py", "rb", "go", "java", "kt", "swift", "c",
    "h", "cpp", "hpp", "cs", "sh", "bash", "zsh", "fish", "sql", "css", "scss",
];

/// Files whose *name* means "generated" whatever their extension says.
///
/// A lockfile is text, has a lexer, and is pure noise in a search index: it is
/// a machine's record of resolved versions, and matching a package name in one
/// buries the document that actually discusses that package.
const GENERATED_NAMES: &[&str] = &[
    "package-lock.json",
    "bun.lock",
    "bun.lockb",
    "yarn.lock",
    "pnpm-lock.yaml",
    "Cargo.lock",
    "composer.lock",
    "poetry.lock",
];

/// The most of one file that goes into the index.
///
/// Generous enough for anything hand-written — the largest text file in the
/// vault this was measured against is 1.8 MB of generated JSON — and a bound
/// on what one pathological file can do to the index.
pub const MAX_INDEXED_FILE_BYTES: u64 = 1024 * 1024;

/// Whether a file's contents belong in the index.
pub fn is_indexable(relative_path: &std::path::Path) -> bool {
    let name = relative_path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    if GENERATED_NAMES.contains(&name) {
        return false;
    }
    relative_path
        .extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_lowercase)
        .is_some_and(|extension| INDEXABLE.contains(&extension.as_str()))
}

/// Paths visible to file search and MCP browsing. Apply the scan and artifact
/// policies separately so a negation in one cannot undo the other.
pub fn standalone_files(
    loaded: &kataan_core::vault::LoadedVault,
) -> anyhow::Result<Vec<std::path::PathBuf>> {
    let ignore = kataan_core::scan::ScanIgnore::load(&loaded.root, &loaded.index.scan)?;
    let artifacts = kataan_core::ignore::VaultIgnore::load(&loaded.root)?;
    let owned: std::collections::BTreeSet<std::path::PathBuf> = loaded
        .documents
        .values()
        .flat_map(|record| [record.markdown_path.clone(), record.toml_path.clone()])
        .collect();

    let mut paths = kataan_core::walk::vault_files(&loaded.root, &ignore)?;
    paths.retain(|p| {
        let full = loaded.root.join(p);
        if owned.contains(&full) || artifacts.should_ignore_path(&full) {
            return false;
        }
        // A malformed leaf is skipped by the loader. Neither half of its
        // pair is a standalone artifact. Check on disk so case-insensitive
        // filesystems also recognize alternate spellings of a sidecar.
        let companion = match p.extension().and_then(|ext| ext.to_str()) {
            Some(ext) if ext.eq_ignore_ascii_case("toml") => "md",
            Some(ext) if ext.eq_ignore_ascii_case("md") => "toml",
            _ => return true,
        };
        !loaded
            .index
            .type_folders
            .values()
            .any(|dir| p.starts_with(dir))
            || !kataan_core::walk::is_regular_file(&full.with_extension(companion))
    });
    Ok(paths)
}

/// Select only an enumerated, visible spelling. Path equality alone also
/// accepts repeated separators and interior dot components.
pub fn read_standalone_text(
    loaded: &kataan_core::vault::LoadedVault,
    path: &str,
) -> Result<String> {
    let relative = standalone_files(loaded)?
        .into_iter()
        .find(|p| {
            p.to_string_lossy().replace(std::path::MAIN_SEPARATOR, "/") == path && is_indexable(p)
        })
        .ok_or_else(|| anyhow::anyhow!("not a visible standalone text file"))?;
    read_text(&loaded.root, &relative)
}

// Anchor each open in the preceding directory handle. A rename to a symlink
// between enumeration and opening must not redirect us outside the vault.
#[cfg(unix)]
fn open_descendant(root: &Path, relative: &Path) -> Result<std::fs::File> {
    use rustix::fs::{openat, Mode, OFlags};
    let mut current = std::fs::File::open(root)?;
    for component in relative.components() {
        let flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK;
        current = openat(&current, component.as_os_str(), flags, Mode::empty())?.into();
    }
    ensure!(current.metadata()?.is_file(), "expected a regular file");
    Ok(current)
}

/// Both search and direct reads must apply the same link, text and size rules.
pub(super) fn read_text(root: &Path, relative: &Path) -> Result<String> {
    #[cfg(unix)]
    let file = open_descendant(root, relative)?;
    #[cfg(not(unix))]
    let file = std::fs::File::open(root.join(relative))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        ensure!(
            file.metadata()?.nlink() == 1,
            "file has multiple hard links"
        );
    }
    let mut contents = String::new();
    file.take(MAX_INDEXED_FILE_BYTES + 1)
        .read_to_string(&mut contents)?;
    ensure!(
        contents.len() <= MAX_INDEXED_FILE_BYTES as usize && !contents.contains('\0'),
        "expected text up to 1 MiB"
    );
    Ok(contents)
}

#[cfg(test)]
mod tests;
