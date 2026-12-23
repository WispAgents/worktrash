//! Linked git worktrees: each one read, judged by `policy.rs` and measured.

use std::path::{Path, PathBuf};

use crate::policy::{self, Snap, Standing};
use crate::{git, mtime_ms, size};

/// The last time anyone worked in the folder: its own mtime, or its index, HEAD or reflog moving.
pub fn touched_ms(path: &Path) -> i64 {
    let mut t = mtime_ms(path).unwrap_or(0);
    if let Some(gd) = git::worktree_gitdir(path) {
        for f in ["index", "HEAD", "logs/HEAD"] {
            t = t.max(mtime_ms(&gd.join(f)).unwrap_or(0));
        }
    }
    t
}

/// A linked worktree and what the policy says about it.
#[derive(Debug, Clone)]
pub struct Row {
    pub repo: PathBuf,
    pub common: PathBuf,
    pub path: PathBuf,
    pub branch: Option<String>,
    pub snap: Snap,
    pub standing: Standing,
    pub label: String,
    pub size: u64,
    /// You said to always keep it.
    pub kept: bool,
    pub read_ms: i64,
}

/// What a repository's worktrees are judged against.
#[derive(Debug)]
pub struct RepoInfo {
    pub common: PathBuf,
    pub root: PathBuf,
    pub targets: Vec<String>,
    pub prs: Vec<(String, u32, String)>,
}

fn repo_root(common: &Path) -> PathBuf {
    if common.file_name().is_some_and(|n| n == ".git") {
        common
            .parent()
            .map_or_else(|| common.to_path_buf(), Path::to_path_buf)
    } else {
        common.to_path_buf() // bare repo
    }
}

pub fn look(info: &RepoInfo, wt: &git::Listed, home: &str, min_idle_ms: i64, now: i64) -> Row {
    let exists = wt.path.is_dir() && !wt.prunable;
    let path_s = wt.path.display().to_string();
    let mut snap = Snap {
        exists,
        locked: wt.locked,
        owner: policy::owner_of(&path_s, home),
        ..Snap::default()
    };
    if exists {
        snap.idle_ms = now - touched_ms(&wt.path);
        snap.only = git::folder_only(&info.common, &wt.path, wt.branch.as_deref());
        snap.changed = count_changed(&wt.path);
        if let Some(b) = &wt.branch {
            let mine: Vec<_> = info.prs.iter().filter(|(h, _, _)| h == b).collect();
            snap.pr_open = mine
                .iter()
                .find(|(_, _, s)| s == "OPEN")
                .map(|(_, n, _)| *n);
            snap.pr_ended = mine
                .iter()
                .find(|(_, _, s)| s == "MERGED" || s == "CLOSED")
                .map(|(_, n, s)| (*n, s == "MERGED"));
            snap.unpushed = git::unpushed(&info.common, b);
        }
        if let Some(h) = &wt.head {
            snap.merged = git::merged(&info.common, h, &info.targets) != git::Merged::No;
        }
    }
    let mut standing = policy::standing(&snap, min_idle_ms);
    if standing == Standing::Idle
        && let Some(what) = takes_along(&wt.path)
    {
        standing = Standing::Nested(what);
    }
    let label = policy::label(&snap, &standing);
    // Every folder counts toward the total, even another tool's we'll never remove.
    let size = if exists {
        size::disk_usage(&wt.path)
    } else {
        0
    };
    Row {
        repo: info.root.clone(),
        common: info.common.clone(),
        path: wt.path.clone(),
        branch: wt.branch.clone(),
        snap,
        standing,
        label,
        size,
        kept: false,
        read_ms: now,
    }
}

/// What would go with a worktree though git calls it clean: git ignores what's in an ignored folder, and
/// says nothing of a submodule's own branches.
pub fn takes_along(path: &Path) -> Option<&'static str> {
    if git::has_submodules(path) {
        return Some("it has submodules");
    }
    git::nested(&size::gits_in(path))
}

fn count_changed(path: &Path) -> Option<u32> {
    let out = git::command()
        .args([
            "-C",
            &path.display().to_string(),
            "status",
            "--porcelain",
            "--untracked-files=normal",
            "--ignore-submodules=none",
        ])
        .env("GIT_OPTIONAL_LOCKS", "0")
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    out.status.success().then(|| {
        u32::try_from(String::from_utf8_lossy(&out.stdout).lines().count()).unwrap_or(u32::MAX)
    })
}

impl RepoInfo {
    pub fn read(common: &Path) -> RepoInfo {
        let root = repo_root(common);
        RepoInfo {
            common: common.to_path_buf(),
            targets: git::targets(common),
            prs: git::pull_requests(&root),
            root,
        }
    }
}
