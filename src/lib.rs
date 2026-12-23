//! worktrash finds what your work left on disk and can be made again: git worktrees whose task is over,
//! `node_modules` and its like, old builds and caches. The command line and the app both sit on this.

#![allow(
    clippy::must_use_candidate,
    clippy::missing_errors_doc,
    clippy::missing_panics_doc,
    reason = "a library for our own two programs, not a published API"
)]

pub mod config;
pub mod folders;
pub mod git;
pub mod history;
pub mod policy;
pub mod rules;
pub mod scan;
pub mod schedule;
pub mod shared;
pub mod size;
pub mod sweep;
pub mod trash;
pub mod trim;
pub mod worktrees;

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

pub fn home() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

pub(crate) fn modified_ms(m: &std::fs::Metadata) -> Option<i64> {
    let t = m.modified().ok()?;
    Some(i64::try_from(t.duration_since(UNIX_EPOCH).ok()?.as_millis()).unwrap_or(i64::MAX))
}

pub(crate) fn mtime_ms(p: &Path) -> Option<i64> {
    modified_ms(&std::fs::metadata(p).ok()?)
}

/// Free and total bytes of the disk `p` is on.
#[cfg(unix)]
pub fn disk(p: &Path) -> Option<(u64, u64)> {
    let out = std::process::Command::new("df")
        .arg("-kP")
        .arg(p)
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let line = text.lines().nth(1)?;
    // The disk's name may hold spaces: count from the capacity column, the first ending in `%`.
    let cols: Vec<&str> = line.split_whitespace().collect();
    let cap = cols.iter().position(|c| c.ends_with('%'))?;
    let kb = |i: usize| cols.get(i)?.parse::<u64>().ok().map(|k| k * 1024);
    Some((kb(cap.checked_sub(1)?)?, kb(cap.checked_sub(3)?)?))
}

#[cfg(not(unix))]
pub fn disk(_: &Path) -> Option<(u64, u64)> {
    None
}

/// How long ago, short: `now`, `5h`, `12d`.
pub fn ago(ms: i64) -> String {
    let h = ms / policy::HOUR_MS;
    if h < 1 {
        "now".into()
    } else if h < 48 {
        format!("{h}h")
    } else {
        format!("{}d", h / 24)
    }
}

/// `~/code/app` for a path under `home`.
pub fn tilde(p: &Path, home: &str) -> String {
    let s = p.display().to_string();
    match s.strip_prefix(home) {
        Some(rest) if !home.is_empty() && (rest.is_empty() || rest.starts_with(['/', '\\'])) => {
            format!("~{rest}")
        }
        _ => s,
    }
}

/// Runs `f` over `items` on every core.
pub fn par_map<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let next = Mutex::new(0usize);
    let out: Mutex<Vec<(usize, R)>> = Mutex::new(Vec::with_capacity(items.len()));
    let threads = std::thread::available_parallelism()
        .map_or(4, std::num::NonZero::get)
        .min(12)
        .min(items.len().max(1));
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                loop {
                    let i = {
                        let Ok(mut n) = next.lock() else { break };
                        let i = *n;
                        *n += 1;
                        i
                    };
                    let Some(item) = items.get(i) else { break };
                    let r = f(item);
                    if let Ok(mut o) = out.lock() {
                        o.push((i, r));
                    }
                }
            });
        }
    });
    let mut v = out.into_inner().unwrap_or_default();
    v.sort_by_key(|(i, _)| *i);
    v.into_iter().map(|(_, r)| r).collect()
}
