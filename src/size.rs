//! Disk usage of a directory tree: blocks actually allocated (like `du`), symlinks not followed,
//! and a hard-linked file counted once per tree (pnpm and some caches hard-link heavily).

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

/// What a repository without a checkout has right in it.
const BARE: [&str; 3] = ["HEAD", "objects", "refs"];

/// Whether `dir` is a `.git`, or inside one: a submodule's repository there isn't one more.
#[cfg(unix)]
fn in_git(dir: &Path, root: &Path) -> bool {
    dir.strip_prefix(root)
        .is_ok_and(|p| p.as_os_str().is_empty() || p.components().any(|c| c.as_os_str() == ".git"))
}

pub fn disk_usage(root: &Path) -> u64 {
    let mut seen = HashSet::new();
    let mut total = 0u64;
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(rd) = fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let Ok(meta) = e.metadata() else { continue }; // DirEntry::metadata never follows symlinks
            if meta.is_dir() {
                stack.push(e.path());
            }
            total += allocated(&meta, &mut seen);
        }
    }
    total
}

/// What deleting `root` gives back: like [`disk_usage`], but a hard-linked file counts only when every
/// link to it is inside. pnpm and friends link packages from a store that keeps them.
pub fn reclaimable(root: &Path) -> u64 {
    measure(root).0
}

/// [`reclaimable`], and every `.git` and bare repository under `root` seen on the way, but not its
/// own.
#[cfg(unix)]
pub fn measure(root: &Path) -> (u64, Vec<PathBuf>) {
    use std::collections::HashMap;
    use std::os::unix::fs::MetadataExt;
    let mut links: HashMap<(u64, u64), u64> = HashMap::new();
    let mut total = 0u64;
    let mut gits = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(rd) = fs::read_dir(&dir) else { continue };
        let mut bare = 0;
        for e in rd.flatten() {
            let n = e.file_name();
            bare += u8::from(BARE.iter().any(|b| n == *b));
            if dir != root && n == ".git" {
                gits.push(e.path());
            }
            let Ok(meta) = e.metadata() else { continue };
            if meta.is_dir() {
                stack.push(e.path());
            } else if meta.nlink() > 1 {
                let n = links.entry((meta.dev(), meta.ino())).or_default();
                *n += 1;
                if *n < meta.nlink() {
                    continue;
                }
            }
            total += meta.blocks() * 512;
        }
        if bare == 3 && !in_git(&dir, root) {
            gits.push(dir);
        }
    }
    (total, gits)
}

#[cfg(not(unix))]
pub fn measure(root: &Path) -> (u64, Vec<PathBuf>) {
    (disk_usage(root), gits_in(root))
}

/// Every `.git` and bare repository under `root`, but its own. Links aren't followed, and nothing in a `.git` is read.
pub fn gits_in(root: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(rd) = fs::read_dir(&dir) else { continue };
        let mut bare = 0;
        for e in rd.flatten() {
            let n = e.file_name();
            bare += u8::from(BARE.iter().any(|b| n == *b));
            if n == ".git" {
                if dir != root {
                    found.push(e.path());
                }
            } else if e.file_type().is_ok_and(|t| t.is_dir()) {
                stack.push(e.path());
            }
        }
        if bare == 3 && dir != root {
            found.push(dir);
        }
    }
    found
}

/// What deleting one file gives back: nothing while another name still holds it.
#[cfg(unix)]
pub fn file(meta: &fs::Metadata) -> u64 {
    use std::os::unix::fs::MetadataExt;
    if meta.nlink() > 1 {
        0
    } else {
        meta.blocks() * 512
    }
}

#[cfg(not(unix))]
pub fn file(meta: &fs::Metadata) -> u64 {
    meta.len()
}

#[cfg(unix)]
fn allocated(meta: &fs::Metadata, seen: &mut HashSet<(u64, u64)>) -> u64 {
    use std::os::unix::fs::MetadataExt;
    if meta.nlink() > 1 && !meta.is_dir() && !seen.insert((meta.dev(), meta.ino())) {
        return 0;
    }
    meta.blocks() * 512
}

#[cfg(not(unix))]
fn allocated(meta: &fs::Metadata, _seen: &mut HashSet<(u64, u64)>) -> u64 {
    meta.len()
}

/// 1.2 GB / 340 MB / 12 KB, decimal units like Finder and most disk tools.
pub fn human(bytes: u64) -> String {
    const U: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    #[allow(
        clippy::cast_precision_loss,
        reason = "a display value with one decimal"
    )]
    let mut v = bytes as f64;
    let mut i = 0;
    while v >= 1000.0 && i < U.len() - 1 {
        v /= 1000.0;
        i += 1;
    }
    if i == 0 {
        format!("{bytes} B")
    } else if v < 10.0 {
        format!("{v:.1} {}", U[i])
    } else {
        format!("{v:.0} {}", U[i])
    }
}

#[cfg(test)]
mod tests {
    use super::human;

    #[test]
    fn human_sizes() {
        assert_eq!(human(0), "0 B");
        assert_eq!(human(999), "999 B");
        assert_eq!(human(1_500), "1.5 KB");
        assert_eq!(human(37_200_000_000), "37 GB");
        assert_eq!(human(2_340_000_000), "2.3 GB");
    }
}
