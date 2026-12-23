//! Folders a tool can make again: which of the scan's candidates are real, how big, how long unused.

use std::path::{Path, PathBuf};

use crate::git;
use crate::rules::Rule;
use crate::scan::Candidate;
use crate::{mtime_ms, size, trim};

/// Smaller than this isn't worth a line.
pub const SMALLEST: u64 = 1_000_000;

#[derive(Debug, Clone)]
pub struct Folder {
    pub path: PathBuf,
    pub rule: &'static Rule,
    /// The folder it belongs to: the one its project file is in.
    pub project: PathBuf,
    pub repo: Option<PathBuf>,
    pub bytes: u64,
    /// The last time anyone built, installed or worked there.
    pub used_ms: i64,
    /// The last change in the folder itself, to notice a build that started after the scan.
    pub touched_ms: i64,
    /// Someone's work that would go along.
    pub holds: Option<&'static str>,
}

/// Asks git and the disk about a candidate. None: it holds tracked files, or it's too small to matter.
pub fn look(c: &Candidate) -> Option<Folder> {
    let rule = confirmed(c)?;
    let (bytes, gits) = size::measure(&c.path);
    if bytes < SMALLEST {
        return None;
    }
    let holds = git::nested(&gits);
    let project = if rule.dirs.is_empty() && c.repo.is_none() {
        c.path.clone() // a shared build folder, away from any project
    } else {
        c.path.parent().unwrap_or(&c.path).to_path_buf()
    };
    let touched = touched(rule, &c.path);
    Some(Folder {
        used_ms: used_ms(&c.path, &project, c.repo.as_deref()).max(touched),
        touched_ms: touched,
        path: c.path.clone(),
        rule,
        project,
        repo: c.repo.clone(),
        bytes,
        holds,
    })
}

/// The last change in a folder. Cargo's say little at the top: it may build for a week deep inside.
pub fn touched(rule: &Rule, path: &Path) -> i64 {
    let t = touched_ms(path);
    if rule.tech == "Rust" {
        t.max(trim::newest(path))
    } else {
        t
    }
}

/// The rule that holds once we look inside and ask git.
fn confirmed(c: &Candidate) -> Option<&'static Rule> {
    if c.path.join(".git").exists() {
        return None; // a checkout of its own, whatever it's called
    }
    if let Some(root) = &c.repo
        && git::tracks(root, &c.path) != Some(false)
    {
        return None; // checked in, or git can't tell: it's source
    }
    c.rules.iter().copied().find(|r| {
        let inside = r.inside.is_empty() || r.inside.iter().any(|f| c.path.join(f).exists());
        let word = !r.common_word
            || c.repo
                .as_deref()
                .is_some_and(|root| git::ignores(root, &c.path));
        inside && word
    })
}

/// The newest sign of use: the folder and what's right inside it (a build or an install touches those),
/// the files beside it (manifests, lockfiles, sources), and the checkout's last commit, switch or pull.
pub fn used_ms(path: &Path, project: &Path, repo: Option<&Path>) -> i64 {
    let mut t = touched_ms(path);
    if project != path {
        t = t.max(beside_ms(project));
    }
    if let Some(root) = repo {
        let gitdir = git::worktree_gitdir(root).unwrap_or_else(|| root.join(".git"));
        for f in ["HEAD", "logs/HEAD"] {
            t = t.max(mtime_ms(&gitdir.join(f)).unwrap_or(0));
        }
    }
    t
}

pub fn touched_ms(path: &Path) -> i64 {
    newest(path, 2)
}

/// The newest file right in the project folder, and its source folders. The project folder's own date
/// says nothing: it moves when a folder in it is trashed.
fn beside_ms(project: &Path) -> i64 {
    let Ok(rd) = std::fs::read_dir(project) else {
        return 0;
    };
    rd.flatten()
        .filter(|e| {
            let n = e.file_name();
            let source = ["src", "app", "lib"].iter().any(|s| n == *s);
            n != ".DS_Store" && (source || e.file_type().is_ok_and(|t| t.is_file()))
        })
        .filter_map(|e| crate::modified_ms(&e.metadata().ok()?))
        .max()
        .unwrap_or(0)
}

fn newest(dir: &Path, levels: u8) -> i64 {
    let mut t = mtime_ms(dir).unwrap_or(0);
    if levels == 0 {
        return t;
    }
    let Ok(rd) = std::fs::read_dir(dir) else {
        return t;
    };
    let entries: Vec<_> = rd.flatten().collect();
    // Hundreds of packages say nothing the folder's own date doesn't: only small levels go deeper.
    let deeper = if entries.len() <= 64 { levels - 1 } else { 0 };
    for e in entries {
        if e.file_type().is_ok_and(|f| f.is_dir()) {
            t = t.max(newest(&e.path(), deeper));
        } else if let Ok(m) = e.metadata() {
            t = t.max(crate::modified_ms(&m).unwrap_or(0));
        }
    }
    t
}

/// Xcode keeps every project's build in one place in `~/Library`, one folder per project.
pub fn xcode(home: &Path) -> Vec<Candidate> {
    use crate::rules::Kind;
    static XCODE: Rule = Rule {
        dirs: &[],
        beside: &[],
        inside: &[],
        kind: Kind::Build,
        tech: "Xcode",
        back: "build in Xcode",
        common_word: false,
    };
    let Ok(rd) = std::fs::read_dir(home.join("Library/Developer/Xcode/DerivedData")) else {
        return Vec::new();
    };
    rd.flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| Candidate {
            path: e.path(),
            rules: vec![&XCODE],
            repo: None,
            linked: false,
        })
        .collect()
}
