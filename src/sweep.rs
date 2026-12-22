//! The whole search: walk, judge, measure. Results are told one by one as they come, so a screen can
//! show them while the rest is still being read.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::folders::{self, Folder};
use crate::policy::{self, Standing};
use crate::rules::Kind;
use crate::trash::{self, Trashed};
use crate::worktrees::{self, RepoInfo, Row};
use crate::{git, now_ms, par_map, scan};

#[derive(Debug, Clone)]
pub struct Options {
    pub roots: Vec<PathBuf>,
    pub depth: usize,
    /// Anything touched more recently is in use.
    pub idle_ms: i64,
    pub kinds: Vec<Kind>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Can {
    /// Nothing is lost when it goes.
    Go,
    /// It could be made again, but someone used it just now. Goes only when picked by hand.
    InUse,
    /// It holds work, or belongs to another tool. Never goes.
    Stay,
}

#[derive(Debug, Clone)]
pub enum Source {
    Worktree(Box<Row>, Vec<String>),
    Folder(Folder),
}

/// One line of the list.
#[derive(Debug, Clone)]
pub struct Item {
    pub kind: Kind,
    pub path: PathBuf,
    /// The project, as people call it: `shop`, `shop/web`.
    pub name: String,
    pub tech: &'static str,
    pub bytes: u64,
    pub used_ms: i64,
    pub can: Can,
    /// Why it can go, or why it stays.
    pub why: String,
    /// How to have it again.
    pub back: String,
    pub source: Source,
}

#[derive(Debug)]
pub enum Event {
    /// Folders read so far.
    Walking(usize),
    /// The walk is over: this many things are being measured.
    Measuring(usize),
    Item(Box<Item>),
}

/// Everything the search found.
#[derive(Debug, Default)]
pub struct Report {
    pub items: Vec<Item>,
    /// Every linked worktree, also those whose folder is already gone.
    pub worktrees: Vec<Row>,
}

pub fn sweep(o: &Options, tell: &(dyn Fn(Event) + Sync)) -> Report {
    let home = crate::home();
    let home_s = home
        .as_ref()
        .map(|h| h.display().to_string().trim_end_matches('/').to_string())
        .unwrap_or_default();
    let mut found = scan::find(&o.roots, o.depth, home.as_deref(), &|n| {
        tell(Event::Walking(n));
    });
    if let Some(h) = home.as_ref().filter(|h| o.roots.contains(h)) {
        found.candidates.extend(folders::xcode(h));
    }
    found
        .candidates
        .retain(|c| c.rules.iter().any(|r| o.kinds.contains(&r.kind)));
    let now = now_ms();
    let items = Mutex::new(Vec::new());
    let add = |i: Item| {
        tell(Event::Item(Box::new(i.clone())));
        if let Ok(mut v) = items.lock() {
            v.push(i);
        }
    };
    let measure = |c: &scan::Candidate| {
        if let Some(f) = folders::look(c).filter(|f| o.kinds.contains(&f.rule.kind)) {
            add(from_folder(f, now, o.idle_ms));
        }
    };
    // What sits in a linked worktree waits: when the worktree itself can go, it goes with it.
    let (inside, outside): (Vec<_>, Vec<_>) = found.candidates.into_iter().partition(|c| c.linked);
    tell(Event::Measuring(outside.len() + inside.len()));
    let repos: Vec<PathBuf> = found.repos.into_iter().collect();
    let worktrees = std::thread::scope(|s| {
        let trees = s.spawn(|| {
            let rows = if o.kinds.contains(&Kind::Worktree) {
                read_worktrees(&repos, &home_s, o.idle_ms, now, &add)
            } else {
                Vec::new()
            };
            let going: Vec<&Path> = rows
                .iter()
                .filter(|r| policy::removable(&r.standing))
                .map(|r| r.path.as_path())
                .collect();
            let left: Vec<_> = inside
                .iter()
                .filter(|c| !going.iter().any(|g| c.path.starts_with(g)))
                .collect();
            par_map(&left, |c| measure(c));
            rows
        });
        par_map(&outside, measure);
        trees.join().unwrap_or_default()
    });
    let mut items = items.into_inner().unwrap_or_default();
    items.sort_by(|a, b| b.bytes.cmp(&a.bytes).then(a.path.cmp(&b.path)));
    Report { items, worktrees }
}

fn read_worktrees(
    repos: &[PathBuf],
    home: &str,
    idle_ms: i64,
    now: i64,
    add: &(dyn Fn(Item) + Sync),
) -> Vec<Row> {
    let infos = par_map(repos, |c| RepoInfo::read(c));
    let jobs: Vec<(&RepoInfo, git::Listed)> = infos
        .iter()
        .flat_map(|i| {
            git::list_worktrees(&i.common)
                .into_iter()
                .map(move |w| (i, w))
        })
        .collect();
    let mut rows = par_map(&jobs, |(info, w)| {
        let row = worktrees::look(info, w, home, idle_ms, now);
        if row.standing != Standing::Gone {
            add(from_worktree(&row, &info.targets, now));
        }
        row
    });
    rows.sort_by(|a, b| b.size.cmp(&a.size).then(a.path.cmp(&b.path)));
    rows
}

fn from_worktree(r: &Row, targets: &[String], now: i64) -> Item {
    let can = if policy::removable(&r.standing) {
        Can::Go
    } else {
        Can::Stay
    };
    Item {
        kind: Kind::Worktree,
        path: r.path.clone(),
        name: file_name(&r.path),
        tech: "Git",
        bytes: r.size,
        used_ms: now - r.snap.idle_ms,
        can,
        why: r.label.clone(),
        back: r.branch.as_ref().map_or_else(
            || "its commits stay in the repository".into(),
            |b| format!("git worktree add <path> {b}"),
        ),
        source: Source::Worktree(Box::new(r.clone()), targets.to_vec()),
    }
}

fn from_folder(f: Folder, now: i64, idle_ms: i64) -> Item {
    let used = now - f.used_ms < idle_ms;
    Item {
        kind: f.rule.kind,
        path: f.path.clone(),
        name: project_name(&f),
        tech: f.rule.tech,
        bytes: f.bytes,
        used_ms: f.used_ms,
        can: if used { Can::InUse } else { Can::Go },
        why: if used { "in use".into() } else { String::new() },
        back: f.rule.back.into(),
        source: Source::Folder(f),
    }
}

fn file_name(p: &Path) -> String {
    p.file_name().map_or_else(
        || p.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    )
}

/// The checkout's name, and the way down to the project when it's deeper.
fn project_name(f: &Folder) -> String {
    let own = file_name(&f.project);
    if f.rule.tech == "Xcode" && f.repo.is_none() {
        // `Shop-bdkrqwpsnvzfgh`: Xcode adds a hash to the project's name
        return own
            .rsplit_once('-')
            .map_or(own.clone(), |(n, _)| n.to_string());
    }
    match &f.repo {
        Some(root) => match f.project.strip_prefix(root) {
            Ok(rest) if !rest.as_os_str().is_empty() => {
                format!("{}/{}", file_name(root), rest.display())
            }
            _ => own,
        },
        None => own,
    }
}

impl Item {
    /// Whether nobody used it for `old_ms`.
    pub fn unused_for(&self, now: i64, old_ms: i64) -> bool {
        now - self.used_ms >= old_ms
    }

    /// What `--clean` takes and the picker starts with: a finished worktree, or a folder unused for
    /// `old_ms`.
    pub fn suggested(&self, now: i64, old_ms: i64) -> bool {
        self.can == Can::Go && (self.kind == Kind::Worktree || self.unused_for(now, old_ms))
    }

    /// How it comes back, as the end of a sentence: `back with npm install`, `fills up again by itself`.
    pub fn returns(&self) -> String {
        let told = ["fills up", "open it", "build in", "its commits"];
        if told.iter().any(|t| self.back.starts_with(t)) {
            self.back.clone()
        } else {
            format!("back with {}", self.back)
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum How {
    /// To the system's Trash.
    Trash,
    /// Off the disk at once.
    Delete,
}

/// Removes one item, after asking again whether it still may go: someone may have started working in it
/// since the scan. Gives back where it is in the Trash.
pub fn remove(item: &Item, how: How, idle_ms: i64) -> Result<Option<Trashed>, String> {
    if item.can == Can::Stay {
        return Err(item.why.clone());
    }
    match &item.source {
        Source::Worktree(r, _) => {
            let still = git::folder_only(&r.common, &r.path, r.branch.as_deref()) == Some(0)
                && now_ms() - worktrees::touched_ms(&r.path) >= idle_ms;
            if !still {
                return Err("changed since the scan".into());
            }
            if how == How::Delete {
                return git::remove(&r.common, &r.path).map(|()| None);
            }
        }
        Source::Folder(f) => {
            let real = std::fs::symlink_metadata(&f.path).is_ok_and(|m| m.is_dir());
            if !real {
                return Err("it's gone already".into());
            }
            if folders::touched_ms(&f.path) > f.touched_ms {
                return Err("used since the scan".into());
            }
            if let Some(root) = &f.repo
                && git::tracks(root, &f.path) != Some(false)
            {
                return Err("git tracks files in it now".into());
            }
            if how == How::Delete {
                return std::fs::remove_dir_all(&f.path)
                    .map(|()| None)
                    .map_err(|e| e.to_string());
            }
        }
    }
    trash::put(&item.path).map(Some)
}

/// Forgets a trashed worktree in its repository, so its branch is free again. Only once it won't be put
/// back: the record is what makes it a checkout.
pub fn forget(item: &Item) {
    if let Source::Worktree(r, _) = &item.source
        && !r.path.exists()
    {
        git::prune(&r.common);
    }
}
