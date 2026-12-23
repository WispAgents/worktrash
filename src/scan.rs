//! One walk over the roots that finds both things worktrash lists: git repositories with linked
//! worktrees, and folders a tool can make again (`rules.rs`). Runs on every core, never follows
//! symlinks, and stops at each folder it finds: nothing inside is walked twice.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::git;
use crate::rules::{self, Rule};

/// Directory names we never descend into: package stores, the system's and other apps' folders.
const SKIP: &[&str] = &[
    "node_modules",
    "target",
    ".git",
    ".hg",
    ".svn",
    "Library",
    ".Trash",
    ".npm",
    ".pnpm-store",
    ".yarn",
    ".cargo",
    ".rustup",
    ".gradle",
    ".m2",
    ".nuget",
    "Pods",
    "__pycache__",
    "DerivedData",
    "Applications",
    "Movies",
    "Music",
    "Pictures",
];

/// Bundles are one thing to their owner, even though they are folders on disk.
const BUNDLES: &[&str] = &[
    ".app",
    ".framework",
    ".photoslibrary",
    ".bundle",
    ".xcarchive",
];

/// Go unpacks modules here, read-only: one project's `build` folder in there is another's source.
const MODULES: &str = "go/pkg";

/// Where coding agents keep checkouts inside hidden home folders. Everything else in a hidden home
/// folder belongs to an installed tool (editor extensions, global packages), so only linked worktrees
/// are looked at there.
const AGENT_HOMES: &[&str] = &[
    ".wisp/worktrees",
    ".wisp/scratch",
    ".cursor/worktrees",
    ".codex/worktrees",
    ".claude/worktrees",
];

/// A folder that matched a rule, before git and the disk are asked about it.
#[derive(Debug, Clone)]
pub struct Candidate {
    pub path: PathBuf,
    pub rules: Vec<&'static Rule>,
    /// The checkout it sits in, if any.
    pub repo: Option<PathBuf>,
    /// That checkout is a linked worktree.
    pub linked: bool,
}

#[derive(Debug, Default)]
pub struct Found {
    /// The common git dirs (`<repo>/.git`, or a bare repo) that own linked worktrees.
    pub repos: BTreeSet<PathBuf>,
    pub candidates: Vec<Candidate>,
}

#[derive(Clone)]
struct Job {
    dir: PathBuf,
    depth: usize,
    repo: Option<PathBuf>,
    linked: bool,
    /// Inside a tool's hidden home folder: only linked worktrees count.
    tools: bool,
}

struct Walk<'a> {
    max_depth: usize,
    home: Option<&'a Path>,
    found: Mutex<Found>,
    dirs: AtomicUsize,
    progress: &'a (dyn Fn(usize) + Sync),
}

/// Walks `roots`. `progress` hears how many folders were read, now and then.
pub fn find(
    roots: &[PathBuf],
    max_depth: usize,
    home: Option<&Path>,
    progress: &(dyn Fn(usize) + Sync),
) -> Found {
    let w = Walk {
        max_depth,
        home,
        found: Mutex::new(Found::default()),
        dirs: AtomicUsize::new(0),
        progress,
    };
    // A shared queue: whoever is free takes the next folder, so one deep tree keeps every core busy.
    let queue: Mutex<Vec<Job>> = Mutex::new(
        roots
            .iter()
            .map(|r| {
                // The checkout around a root counts: git still has its say about what's in there.
                let around = r
                    .ancestors()
                    .skip(1)
                    .find_map(|a| checkout(a).map(|(_, linked)| (a.to_path_buf(), linked)));
                Job {
                    dir: r.clone(),
                    depth: 0,
                    linked: around.as_ref().is_some_and(|a| a.1),
                    repo: around.map(|a| a.0),
                    tools: false,
                }
            })
            .collect(),
    );
    let busy = AtomicUsize::new(0);
    let threads = std::thread::available_parallelism()
        .map_or(4, std::num::NonZero::get)
        .min(16);
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                loop {
                    let job = {
                        let Ok(mut q) = queue.lock() else { break };
                        let j = q.pop();
                        if j.is_some() {
                            busy.fetch_add(1, Ordering::SeqCst);
                        }
                        j
                    };
                    if let Some(job) = job {
                        let next = w.read(&job);
                        if let Ok(mut q) = queue.lock() {
                            q.extend(next);
                        }
                        busy.fetch_sub(1, Ordering::SeqCst);
                    } else if busy.load(Ordering::SeqCst) == 0 {
                        break;
                    } else {
                        std::thread::sleep(std::time::Duration::from_micros(200));
                    }
                }
            });
        }
    });
    let mut found = w.found.into_inner().unwrap_or_default();
    found.candidates.sort_by(|a, b| a.path.cmp(&b.path));
    found.candidates.dedup_by(|a, b| a.path == b.path);
    found
}

impl Walk<'_> {
    /// Reads one folder: records what it is or holds, and returns the folders to read next.
    fn read(&self, job: &Job) -> Vec<Job> {
        let n = self.dirs.fetch_add(1, Ordering::Relaxed) + 1;
        if n.is_multiple_of(256) {
            (self.progress)(n);
        }
        let mut job = job.clone();
        if let Some((common, linked)) = checkout(&job.dir) {
            job.repo = Some(job.dir.clone());
            job.linked = linked;
            if let (Some(c), Ok(mut f)) = (common, self.found.lock()) {
                f.repos.insert(c);
            }
        }
        let Ok(rd) = fs::read_dir(&job.dir) else {
            return Vec::new();
        };
        let mut names = Vec::new();
        let mut dirs = Vec::new();
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if e.file_type().is_ok_and(|t| t.is_dir()) {
                dirs.push((name.clone(), e.path()));
            }
            names.push(name);
        }
        let in_cache = self
            .home
            .is_some_and(|h| job.dir.starts_with(h.join(".cache")));
        let ours = !job.tools || job.linked;
        if job.depth > 0
            && let Some(rule) = rules::signature(&names)
            // Cargo target dirs shared through ~/.cache are builds; anything else there is a tool's.
            && (ours || (in_cache && rule.tech == "Rust"))
        {
            self.add(&job, job.dir.clone(), vec![rule]);
            return Vec::new();
        }
        let mut next = Vec::new();
        for (name, path) in dirs {
            if ours {
                let rules: Vec<_> = rules::by_name(&name, &names).collect();
                if !rules.is_empty() {
                    self.add(&job, path, rules);
                    continue;
                }
            }
            if job.depth < self.max_depth && walkable(&name) && !path.ends_with(MODULES) {
                let tools = self.is_tools(&path, &name, job.tools);
                next.push(Job {
                    dir: path,
                    depth: job.depth + 1,
                    repo: job.repo.clone(),
                    linked: job.linked,
                    tools,
                });
            }
        }
        next
    }

    fn add(&self, job: &Job, path: PathBuf, rules: Vec<&'static Rule>) {
        if let Ok(mut f) = self.found.lock() {
            f.candidates.push(Candidate {
                path,
                rules,
                repo: job.repo.clone(),
                linked: job.linked,
            });
        }
    }

    fn is_tools(&self, path: &Path, name: &str, inherited: bool) -> bool {
        let Some(home) = self.home else {
            return inherited;
        };
        if AGENT_HOMES.iter().any(|a| path == home.join(a)) {
            return false;
        }
        inherited || (name.starts_with('.') && path.parent() == Some(home))
    }
}

/// Whether `dir` is a checkout: the common git dir to list (when it has linked worktrees), and whether
/// `dir` itself is a linked one.
fn checkout(dir: &Path) -> Option<(Option<PathBuf>, bool)> {
    let dotgit = dir.join(".git");
    let meta = fs::symlink_metadata(&dotgit).ok()?;
    if meta.is_dir() {
        // Only repos that have ever had a linked worktree have any to list.
        let has = dotgit.join("worktrees").is_dir();
        Some((has.then(|| git::canon(&dotgit)), false))
    } else if meta.is_file() {
        // None: a submodule, a checkout of its own that isn't a worktree.
        let common = git::dirs_from_dotgit_file(&dotgit).map(|(_, common)| common);
        let linked = common.is_some();
        Some((common, linked))
    } else {
        None
    }
}

fn walkable(name: &str) -> bool {
    !SKIP.contains(&name) && !BUNDLES.iter().any(|b| name.ends_with(b))
}
