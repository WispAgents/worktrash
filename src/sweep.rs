//! The whole search: walk, judge, measure. Results are told one by one as they come, so a screen can
//! show them while the rest is still being read.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::config::{self, Config};
use crate::folders::{self, Folder};
use crate::history::{self, Moved};
use crate::policy::{self, DAY_MS, Standing};
use crate::rules::{Kind, Rule};
use crate::trash::{self, Shape, Trashed};
use crate::trim::{self, Trim};
use crate::worktrees::{self, RepoInfo, Row};
use crate::{git, now_ms, par_map, scan, shared, size};

#[derive(Debug, Clone)]
pub struct Options {
    pub roots: Vec<PathBuf>,
    pub depth: usize,
    /// Anything touched more recently is in use.
    pub idle_ms: i64,
    /// Pieces of a build unused for this long are its old ones.
    pub old_ms: i64,
    pub kinds: Vec<Kind>,
    /// Never touched.
    pub keep: Vec<PathBuf>,
}

#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    reason = "days someone typed, far inside i64"
)]
pub fn days_ms(days: f64) -> i64 {
    (days * DAY_MS as f64) as i64
}

impl Options {
    /// What the settings say, looking in `roots`.
    pub fn new(c: &Config, roots: Vec<PathBuf>) -> Options {
        let mut kinds = Kind::USUAL.to_vec();
        if c.shared {
            kinds.push(Kind::Shared);
        }
        Options {
            roots,
            depth: c.depth,
            idle_ms: days_ms(c.idle_days),
            old_ms: days_ms(c.old_days),
            kinds,
            keep: c.keep.clone(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Can {
    /// Nothing is lost when it goes.
    Go,
    /// It could be made again, but someone used it just now. Goes only when picked by hand.
    InUse,
    /// It holds something of its own, such as a simulator's apps. Goes only when picked by hand.
    Ask,
    /// It holds work, or belongs to another tool. Never goes.
    Stay,
}

#[derive(Debug, Clone)]
pub enum Source {
    Worktree(Box<Row>, Vec<String>),
    Folder(Folder),
    /// Old pieces of a build, and the build.
    Trim(Trim, Folder),
    Set(shared::Set),
    /// Its number, for `simctl`.
    Simulator(String),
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
    /// What it is by itself; `can()` also knows what you keep.
    pub can: Can,
    /// Why it can go, or why it stays.
    pub why: String,
    /// How to have it again.
    pub back: String,
    /// You said to always keep it. Shows in `can()` and `why()`.
    pub kept: bool,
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
    let trims = |r: &Rule| r.tech == "Rust" && o.kinds.contains(&Kind::Trim);
    found.candidates.retain(|c| {
        c.rules
            .iter()
            .any(|r| o.kinds.contains(&r.kind) || trims(r))
    });
    let now = now_ms();
    let items = Mutex::new(Vec::new());
    let add = |mut i: Item| {
        i.kept = config::keeps(&o.keep, &i.path);
        tell(Event::Item(Box::new(i.clone())));
        if let Ok(mut v) = items.lock() {
            v.push(i);
        }
    };
    let measure = |c: &scan::Candidate| {
        let Some(f) = folders::look(c) else { return };
        if trims(f.rule) && f.holds.is_none() {
            let mut t = trim::read(&f.path, now - o.idle_ms);
            t.before = now - o.old_ms.max(o.idle_ms);
            if t.parts.iter().map(|p| p.bytes).sum::<u64>() >= folders::SMALLEST {
                add(from_trim(t, f.clone()));
            }
        }
        if o.kinds.contains(&f.rule.kind) {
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
                read_worktrees(&repos, &home_s, o, now, &add)
            } else {
                Vec::new()
            };
            let going: Vec<&Path> = rows
                .iter()
                .filter(|r| policy::removable(&r.standing) && !r.kept)
                .map(|r| r.path.as_path())
                .collect();
            let left: Vec<_> = inside
                .iter()
                .filter(|c| !going.iter().any(|g| c.path.starts_with(g)))
                .collect();
            par_map(&left, |c| measure(c));
            rows
        });
        let shared = s.spawn(|| {
            if let Some(h) = home.as_ref().filter(|_| o.kinds.contains(&Kind::Shared)) {
                shared::look(&git::canon(h), o.idle_ms, now, &add);
            }
        });
        par_map(&outside, measure);
        let _ = shared.join();
        trees.join().unwrap_or_default()
    });
    let mut items = items.into_inner().unwrap_or_default();
    items.sort_by(|a, b| b.bytes.cmp(&a.bytes).then(a.path.cmp(&b.path)));
    Report { items, worktrees }
}

fn read_worktrees(
    repos: &[PathBuf],
    home: &str,
    o: &Options,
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
        let mut row = worktrees::look(info, w, home, o.idle_ms, now);
        row.kept = config::keeps(&o.keep, &row.path);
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
        kept: false,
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
        can: match f.holds {
            Some(_) => Can::Stay,
            None if used => Can::InUse,
            None => Can::Go,
        },
        why: match f.holds {
            Some(what) => what.into(),
            None if used => "in use".into(),
            None => String::new(),
        },
        back: f.rule.back.into(),
        kept: false,
        source: Source::Folder(f),
    }
}

fn from_trim(t: Trim, f: Folder) -> Item {
    Item {
        kind: Kind::Trim,
        path: f.path.clone(),
        name: project_name(&f),
        tech: f.rule.tech,
        bytes: t.bytes(),
        used_ms: t.used_ms(),
        can: Can::Go,
        why: "nothing built lately uses them".into(),
        back: f.rule.back.into(),
        kept: false,
        source: Source::Trim(t, f),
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
    pub fn can(&self) -> Can {
        if self.kept { Can::Stay } else { self.can }
    }

    pub fn why(&self) -> &str {
        if self.kept {
            "you always keep it"
        } else {
            &self.why
        }
    }

    /// Tells items apart: a build and its old pieces are at the same path.
    pub fn key(&self) -> String {
        let p = self.path.display();
        if self.kind == Kind::Trim {
            format!("{p} (old parts)")
        } else {
            p.to_string()
        }
    }

    /// Whether it's deleted at once, with no Trash to put it back from.
    pub fn is_final(&self) -> bool {
        matches!(self.source, Source::Simulator(_))
    }

    /// Changes what counts as an old piece of a build. The others don't depend on it.
    pub fn set_old(&mut self, before: i64) {
        if let Source::Trim(t, _) = &mut self.source {
            t.before = before;
            self.bytes = t.bytes();
            self.used_ms = t.used_ms();
        }
    }

    /// When its bytes were last used: all at once, but for a build's pieces.
    pub fn ages(&self) -> Vec<(i64, u64)> {
        match &self.source {
            Source::Trim(t, _) => t.parts.iter().map(|p| (p.used_ms, p.bytes)).collect(),
            _ => vec![(self.used_ms, self.bytes)],
        }
    }

    /// Whether nobody used it for `old_ms`.
    pub fn unused_for(&self, now: i64, old_ms: i64) -> bool {
        now - self.used_ms >= old_ms
    }

    /// What `--clean` takes and the picker starts with: a finished worktree, or a folder unused for
    /// `old_ms`.
    pub fn suggested(&self, now: i64, old_ms: i64) -> bool {
        self.bytes > 0
            && self.can() == Can::Go
            && (self.kind == Kind::Worktree || self.unused_for(now, old_ms))
    }

    /// How it comes back, as the end of a sentence: `back with npm install`, `fills up again by itself`.
    pub fn returns(&self) -> String {
        let told = [
            "fills up",
            "open it",
            "build in",
            "its commits",
            "plug",
            "make a new",
            "add a new",
        ];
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

/// Leaves out the old pieces of builds that go whole anyway, so nothing counts twice.
pub fn without_covered(mut items: Vec<Item>) -> Vec<Item> {
    let whole: Vec<PathBuf> = items
        .iter()
        .filter(|i| i.kind != Kind::Trim)
        .map(|i| i.path.clone())
        .collect();
    items.retain(|i| i.kind != Kind::Trim || !whole.iter().any(|w| i.path.starts_with(w)));
    items
}

/// Removes one item, after asking again whether it still may go: someone may have started working in it
/// since the scan, or said to keep it. What's trashed is written in the history as part of `batch`.
pub fn remove(item: &Item, how: How, idle_ms: i64, batch: i64) -> Result<Option<Trashed>, String> {
    if item.can() == Can::Stay {
        return Err(item.why().into());
    }
    // Settings we can't read may hold a folder to keep: then nothing goes.
    if config::keeps(&config::load()?.keep, &item.path) {
        return Err("you always keep it".into());
    }
    let trashed = match &item.source {
        Source::Worktree(r, _) if how == How::Delete => {
            still(r, idle_ms)?;
            return git::remove(&r.common, &r.path).map(|()| None);
        }
        Source::Worktree(r, _) => {
            still(r, idle_ms)?;
            trash_worktree(r)?
        }
        Source::Folder(f) => {
            check(f, item.kind == Kind::Shared)?;
            let held = if f.rule.tech == "Rust" {
                trim::lock(&f.path)?
            } else {
                Vec::new()
            };
            let used = folders::used_ms(&f.path, &f.project, f.repo.as_deref());
            if folders::touched(f.rule, &f.path) > f.touched_ms || used > f.used_ms {
                return Err("used since the scan".into());
            }
            if cfg!(windows) {
                drop(held); // an open file would hold its folder
            }
            if how == How::Delete {
                return std::fs::remove_dir_all(&f.path)
                    .map(|()| None)
                    .map_err(|e| e.to_string());
            }
            // The folder it was in looks no more used than before: what's beside it may be next.
            let up = f.path.parent().unwrap_or(&f.path);
            let dates = trim::Dates::of(up, std::iter::once(&f.path));
            let t = trash::put(&f.path);
            dates.restore();
            t?
        }
        Source::Trim(t, f) => {
            check(f, false)?;
            let _held = trim::lock(&t.target)?;
            // Asked again with every build held off: what was used since the scan isn't old any more.
            let now = trim::read(&t.target, t.before.min(now_ms() - idle_ms));
            let paths: Vec<PathBuf> = now.parts.iter().flat_map(|p| p.paths.clone()).collect();
            if paths.is_empty() {
                return Err("nothing old is left in it".into());
            }
            if how == How::Delete {
                return delete_parts(&t.target, &paths).map(|()| None);
            }
            let name = format!("{} old build parts", file_name(&f.project));
            trash::put_parts(&t.target, &paths, &name, Shape::Build)?
        }
        Source::Set(s) => {
            if let Some(why) = shared::set_busy(s) {
                return Err(why.into());
            }
            if how == How::Delete {
                return delete_parts(&s.base, &s.paths).map(|()| None);
            }
            trash::put_parts(&s.base, &s.paths, &item.name, Shape::Set)?
        }
        Source::Simulator(id) => return shared::delete_simulator(id).map(|()| None),
    };
    let moved = Moved {
        name: item.name.clone(),
        kind: item.kind.id().into(),
        bytes: item.bytes,
        trashed,
        later: false,
    };
    if let Err(e) = history::write(batch, &moved) {
        // Most likely the disk is full, which is why someone is here. It did move, and can be undone from
        // the Trash by hand, so this is no reason to stop.
        eprintln!("worktrash: `undo` won't know about {}: {e}", item.key());
    }
    Ok(Some(moved.trashed))
}

/// It's still a folder of its own, and still nobody's source.
fn check(f: &Folder, shared: bool) -> Result<(), String> {
    if !std::fs::symlink_metadata(&f.path).is_ok_and(|m| m.is_dir()) {
        return Err("it's gone already".into());
    }
    if let Some(root) = &f.repo
        && git::tracks(root, &f.path) != Some(false)
    {
        return Err("git tracks files in it now".into());
    }
    if f.path.join(".git").exists() {
        return Err("it's a checkout of its own now".into());
    }
    // Package managers keep clones and worktrees of what they downloaded in their own caches.
    if shared {
        return Ok(());
    }
    git::nested(&size::gits_in(&f.path)).map_or(Ok(()), |what| Err(what.into()))
}

fn still(r: &Row, idle_ms: i64) -> Result<(), String> {
    let same = git::folder_only(&r.common, &r.path, r.branch.as_deref()) == Some(0)
        && now_ms() - worktrees::touched_ms(&r.path) >= idle_ms;
    if !same {
        return Err("changed since the scan".into());
    }
    if git::locked(&r.path) {
        return Err("locked".into());
    }
    if let Some(what) = worktrees::takes_along(&r.path) {
        return Err(what.into());
    }
    // A window can stay open for days; someone may have opened a pull request since.
    if let Some(b) = r.branch.as_ref().filter(|_| now_ms() - r.read_ms > 600_000)
        && let Some((_, n, _)) = git::pull_requests(&r.repo)
            .iter()
            .find(|(h, _, state)| h == b && state == "OPEN")
    {
        return Err(format!("PR #{n} open"));
    }
    Ok(())
}

fn trash_worktree(r: &Row) -> Result<Trashed, String> {
    let tree = history::remember(&r.path, &r.common, r.branch.as_deref())?;
    match trash::put(&r.path) {
        Ok(t) => Ok(Trashed {
            tree: Some(tree),
            ..t
        }),
        Err(e) => {
            let _ = std::fs::remove_dir_all(&tree.record);
            Err(e)
        }
    }
}

fn delete_parts(base: &Path, paths: &[PathBuf]) -> Result<(), String> {
    let dates = trim::Dates::of(base, paths.iter());
    let r = paths.iter().try_for_each(|p| {
        if p.is_dir() {
            std::fs::remove_dir_all(p)
        } else {
            std::fs::remove_file(p)
        }
    });
    dates.restore();
    r.map_err(|e| e.to_string())
}

/// Forgets a trashed worktree in its repository, so its branch is free again. Only once it won't be put
/// back: the record is what makes it a checkout.
pub fn forget(item: &Item) {
    if let Source::Worktree(r, _) = &item.source {
        git::drop_record(&r.common, &r.path);
    }
}
