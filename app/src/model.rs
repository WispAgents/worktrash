//! What the window knows and what can be done with it. No drawing here, so tests can drive it.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};

use rune::{TextEdit, Waker};
use worktrash::config::{self, Config};
use worktrash::history::Batch;
use worktrash::now_ms;
use worktrash::policy::DAY_MS;
use worktrash::rules::Kind;
use worktrash::sweep::{Can, Item, Options, days_ms};
use worktrash::trash::Trashed;

use crate::treemap::{Rect, squarify};
use crate::work::{self, Line, News};

/// The ruler's stops, in days, and how they read.
pub const STOPS: [(i64, &str); 9] = [
    (1, "a day"),
    (3, "3 days"),
    (7, "a week"),
    (14, "2 weeks"),
    (30, "a month"),
    (60, "2 months"),
    (90, "3 months"),
    (180, "6 months"),
    (365, "a year"),
];
const MONTH: usize = 4;
/// A tile smaller than this (in square points) can't be hit: its folder joins the "smaller ones" tile.
const SMALLEST_TILE: f64 = 260.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum At {
    Disk,
    /// On its way out of the map: the turn it takes while it falls.
    Falling(f32),
    Trash,
}

pub struct Entry {
    pub item: Item,
    pub key: String,
    pub picked: bool,
    pub at: At,
    pub moved: Option<Trashed>,
    /// Why it wouldn't go.
    pub refused: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Phase {
    Scanning,
    Ready,
    Trashing,
    /// Something is in the Trash and can still come back.
    Done,
    Returning,
    /// Asked whether to delete for good.
    Sure,
    Deleting,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum RowRef {
    Head(Kind),
    Item(usize),
    StayHead,
    Stay(usize),
}

pub struct Tile {
    pub rect: Rect,
    pub kind: Kind,
    /// One folder, or every small one of its kind.
    pub of: Vec<usize>,
}

pub struct Ui {
    pub root: PathBuf,
    /// The root was given on the command line, so the settings' folders don't count.
    pub given: bool,
    pub cfg: Config,
    /// The settings are open, and what they were then.
    pub settings: Option<Config>,
    /// What was moved before the window opened, and can still come back.
    pub last: Option<Batch>,
    /// Something to know: what went wrong, or what's different now.
    pub notice: Option<String>,
    pub home: String,
    pub all: Vec<Entry>,
    /// Found, but not on the map yet: they join a few times a second, not one by one.
    waiting: Vec<Item>,
    merge_at: f64,
    pub rows: Vec<RowRef>,
    pub find: TextEdit,
    pub stop: usize,
    pub phase: Phase,
    pub read: usize,
    pub measuring: usize,
    pub disk: Option<(u64, u64)>,
    /// When the fallen tiles are out of sight.
    pub settle_at: Option<f64>,
    pub hover: Option<usize>,
    pub show_stay: bool,
    /// Freed for good since the window opened.
    pub freed: u64,
    pub now: i64,
    pub pretend: bool,
    pub wake: Option<Waker>,
    pub tx: Sender<News>,
    rx: Receiver<News>,
}

impl Ui {
    pub fn new(root: PathBuf) -> Ui {
        let (tx, rx) = channel();
        Ui {
            root,
            given: true,
            cfg: Config::default(),
            settings: None,
            last: None,
            notice: None,
            home: worktrash::home()
                .map(|h| h.display().to_string())
                .unwrap_or_default(),
            all: Vec::new(),
            waiting: Vec::new(),
            merge_at: 0.0,
            rows: Vec::new(),
            find: TextEdit::default(),
            stop: MONTH,
            phase: Phase::Scanning,
            read: 0,
            measuring: 0,
            disk: None,
            settle_at: None,
            hover: None,
            show_stay: false,
            freed: 0,
            now: now_ms(),
            pretend: false,
            wake: None,
            tx,
            rx,
        }
    }

    fn line(&self) -> Option<Line> {
        Some(Line {
            tx: self.tx.clone(),
            wake: self.wake.clone()?,
        })
    }

    pub fn rescan(&mut self) {
        if !matches!(self.phase, Phase::Ready | Phase::Done) || self.pretend {
            return;
        }
        self.forget();
        self.all.clear();
        self.arrange();
        self.now = now_ms();
        self.read = 0;
        self.phase = Phase::Scanning;
        if let Some(l) = self.line() {
            work::scan(l, self.options());
        }
    }

    // The settings ----------------------------------------------------------------------------

    /// Takes the settings read from the disk, before the first scan.
    pub fn configure(&mut self, c: Result<Config, String>, given: bool) {
        self.given = given;
        match c {
            Ok(c) => {
                let at = STOPS.iter().rposition(|(d, _)| *d as f64 <= c.old_days);
                self.stop = at.unwrap_or(0);
                self.cfg = c;
            }
            Err(e) => self.notice = Some(format!("Nothing can go until this is fixed. {e}")),
        }
        self.settle_root();
    }

    /// Where the settings say to look, unless the command line said.
    fn settle_root(&mut self) {
        if self.given || self.pretend {
            return;
        }
        match self.cfg.roots() {
            Ok(r) => self.root.clone_from(&r[0]),
            Err(e) => self.notice = Some(format!("Can't look: {e}.")),
        }
    }

    pub fn options(&self) -> Options {
        let roots = if self.given || self.cfg.folders.is_empty() {
            vec![worktrash::git::canon(&self.root)]
        } else {
            // With none of them there, there is nothing to find; never look somewhere else instead.
            self.cfg.roots().unwrap_or_default()
        };
        let mut o = Options::new(&self.cfg, roots);
        o.old_ms = self.old_ms();
        o
    }

    pub fn open_settings(&mut self) {
        if self.settings.is_some() {
            return self.close_settings();
        }
        // The file may have been edited since.
        if !self.pretend {
            match config::load() {
                Ok(c) => self.cfg = c,
                Err(e) => {
                    self.notice = Some(e);
                    return;
                }
            }
        }
        self.settings = Some(self.cfg.clone());
    }

    /// Closes them, and looks again when they change what's found.
    pub fn close_settings(&mut self) {
        let Some(was) = self.settings.take() else {
            return;
        };
        self.notice = None;
        let c = &self.cfg;
        let same = was.folders == c.folders
            && was.keep == c.keep
            && was.depth == c.depth
            && days_ms(was.idle_days) == days_ms(c.idle_days)
            && was.shared == c.shared;
        if !same {
            if was.folders != c.folders {
                self.given = false;
                self.settle_root();
            }
            self.rescan();
        }
    }

    /// Changes a setting, for the command line too, on top of what the file says now. What can't be saved
    /// isn't changed.
    pub fn change(&mut self, f: impl FnOnce(&mut Config)) {
        if self.pretend {
            return f(&mut self.cfg);
        }
        let saved = config::update(|c| {
            let every = c.schedule.every;
            f(c);
            // The job first: settings must never say it runs when it doesn't.
            if c.schedule.every != every {
                worktrash::schedule::apply(c)?;
            }
            Ok(())
        });
        match saved {
            Ok(c) => {
                self.cfg = c;
                self.notice = None;
            }
            Err(e) => self.notice = Some(e),
        }
    }

    /// Always keeps a folder from now on, or no longer.
    pub fn keep(&mut self, n: usize, on: bool) {
        if !self.choosing() {
            return;
        }
        let path = self.all[n].item.path.clone();
        self.change(|c| {
            c.keep.retain(|k| *k != path);
            if on {
                c.keep.push(path.clone());
            }
        });
        let keep = &self.cfg.keep;
        let (now, old) = (self.now, self.old_ms());
        for e in &mut self.all {
            let kept = config::keeps(keep, &e.item.path);
            if kept != e.item.kept {
                e.item.kept = kept;
                e.picked = e.item.can() == Can::Go && e.item.unused_for(now, old);
            }
        }
        self.hover = None;
        self.arrange();
    }

    /// The hours that count as in use, in words.
    pub fn idle_words(&self) -> String {
        match self.cfg.idle_days {
            d if d <= 1.0 => format!("{:.0} hours", d * 24.0),
            d => format!("{d} days"),
        }
    }

    // What there is ---------------------------------------------------------------------------

    pub fn add(&mut self, items: impl IntoIterator<Item = Item>) {
        let old = self.old_ms();
        for mut item in items {
            item.set_old(self.now - old);
            self.all.push(Entry {
                key: item.key(),
                picked: item.can() == Can::Go && item.unused_for(self.now, old),
                item,
                at: At::Disk,
                moved: None,
                refused: None,
            });
        }
        self.sort();
    }

    fn sort(&mut self) {
        self.all
            .sort_by(|a, b| b.item.bytes.cmp(&a.item.bytes).then(a.key.cmp(&b.key)));
        self.hover = None;
        self.arrange();
    }

    /// Whether it's the old parts of something that is picked whole: they go with it, and count once.
    fn covered(&self, e: &Entry) -> bool {
        e.item.kind == Kind::Trim
            && self.all.iter().any(|o| {
                o.picked
                    && o.at == At::Disk
                    && o.item.kind != Kind::Trim
                    && e.item.path.starts_with(&o.item.path)
            })
    }

    pub fn old_ms(&self) -> i64 {
        STOPS[self.stop].0 * DAY_MS
    }

    /// Whether it's on the map: unused for as long as the ruler says, or picked by hand. One that was
    /// clicked off stays, so it can be clicked on again. What's more recent is only in the list.
    fn on_map(&self, e: &Entry) -> bool {
        let old = e.item.can() == Can::Go && e.item.unused_for(self.now, self.old_ms());
        match e.at {
            At::Trash => false,
            At::Falling(_) => true,
            At::Disk => Self::here(e) && (e.picked || old) && !self.covered(e),
        }
    }

    fn here(e: &Entry) -> bool {
        e.at == At::Disk && e.item.can() != Can::Stay && e.item.bytes > 0
    }

    /// The list's lines, for what's in the find field.
    pub fn arrange(&mut self) {
        let f = self.find.text.trim().to_lowercase();
        let fits = |e: &Entry| {
            f.is_empty()
                || e.key.to_lowercase().contains(&f)
                || e.item.tech.to_lowercase().contains(&f)
                || e.item.name.to_lowercase().contains(&f)
        };
        self.rows.clear();
        for kind in Kind::ALL {
            let of: Vec<usize> = (0..self.all.len())
                .filter(|&n| {
                    let e = &self.all[n];
                    Self::here(e) && e.item.kind == kind && fits(e)
                })
                .collect();
            if !of.is_empty() {
                self.rows.push(RowRef::Head(kind));
                self.rows.extend(of.into_iter().map(RowRef::Item));
            }
        }
        let stay: Vec<usize> = (0..self.all.len())
            .filter(|&n| self.all[n].item.can() == Can::Stay && fits(&self.all[n]))
            .collect();
        if !stay.is_empty() {
            self.rows.push(RowRef::StayHead);
            if self.show_stay {
                self.rows.extend(stay.into_iter().map(RowRef::Stay));
            }
        }
    }

    /// The folders in the list, of one kind or of all.
    pub fn listed(&self, kind: Option<Kind>) -> Vec<usize> {
        self.rows
            .iter()
            .filter_map(|r| match r {
                RowRef::Item(n) if kind.is_none_or(|k| self.all[*n].item.kind == k) => Some(*n),
                _ => None,
            })
            .collect()
    }

    /// How many of `of` are picked, and their bytes.
    pub fn picked_in(&self, of: &[usize]) -> (usize, u64) {
        of.iter()
            .map(|&n| &self.all[n])
            .filter(|e| e.picked)
            .fold((0, 0), |(c, b), e| {
                (c + 1, b + if self.covered(e) { 0 } else { e.item.bytes })
            })
    }

    /// Why a click on a kind, or on all, would pick nothing. `None` when there is something to pick or drop.
    pub fn nothing(&self, kind: Option<Kind>) -> Option<String> {
        let of = self.listed(kind);
        if of
            .iter()
            .any(|&n| self.all[n].picked || self.all[n].item.can() == Can::Go)
        {
            return None;
        }
        let what = kind.map_or("folders".into(), |k| k.title().to_lowercase());
        let find = self.find.text.trim();
        Some(match of.len() {
            0 if !find.is_empty() => {
                format!("Nothing to delete: no {what} match \u{201c}{find}\u{201d}")
            }
            0 => "Nothing to delete".into(),
            _ if of.iter().any(|&n| self.all[n].item.can() == Can::Ask) => {
                format!("These {what} hold something of their own: pick them one by one")
            }
            1 => format!(
                "Nothing to delete: the only one was used in the last {}",
                self.idle_words()
            ),
            n => format!(
                "Nothing to delete: all {n} {what} were used in the last {}",
                self.idle_words()
            ),
        })
    }

    pub fn picked(&self) -> (usize, u64) {
        self.all
            .iter()
            .filter(|e| e.picked && Self::here(e) && !self.covered(e))
            .fold((0, 0), |(c, b), e| (c + 1, b + e.item.bytes))
    }

    /// What the map shows of a kind.
    pub fn shown(&self, k: Kind) -> (usize, u64) {
        self.all
            .iter()
            .filter(|e| Self::here(e) && self.on_map(e) && e.item.kind == k)
            .fold((0, 0), |(c, b), e| (c + 1, b + e.item.bytes))
    }

    /// What could go but is more recent than the ruler, so it's in the list and not on the map.
    pub fn recent(&self) -> (usize, u64) {
        self.all
            .iter()
            .filter(|e| Self::here(e) && !self.on_map(e) && !self.covered(e))
            .fold((0, 0), |(c, b), e| (c + 1, b + e.item.bytes))
    }

    pub fn stay(&self) -> (usize, u64) {
        self.all
            .iter()
            .filter(|e| e.item.can() == Can::Stay)
            .fold((0, 0), |(c, b), e| (c + 1, b + e.item.bytes))
    }

    pub fn in_trash(&self) -> (usize, u64) {
        self.all
            .iter()
            .filter(|e| e.moved.is_some())
            .fold((0, 0), |(c, b), e| (c + 1, b + e.item.bytes))
    }

    /// Bytes per ruler stop: all that picking the stop would pick. It only grows toward the recent end.
    pub fn reach(&self) -> [u64; STOPS.len()] {
        let mut out = [0; STOPS.len()];
        let goes = |e: &&Entry| e.at == At::Disk && e.item.can() == Can::Go;
        for e in self.all.iter().filter(goes) {
            let trim = e.item.kind == Kind::Trim;
            // Old parts go with a build that is picked whole, and count once.
            let whole: Vec<&Entry> = self
                .all
                .iter()
                .filter(|o| trim && goes(o) && o.item.kind != Kind::Trim)
                .filter(|o| e.item.path.starts_with(&o.item.path))
                .collect();
            let ages = e.item.ages();
            for (sum, (days, _)) in out.iter_mut().zip(STOPS) {
                let old = days * DAY_MS;
                if whole.iter().any(|o| o.item.unused_for(self.now, old)) {
                    continue;
                }
                *sum += ages
                    .iter()
                    // A piece goes when it's older than the stop, the rest from the stop on.
                    .filter(|(used, _)| self.now - used >= old + i64::from(trim))
                    .map(|(_, bytes)| bytes)
                    .sum::<u64>();
            }
        }
        out
    }

    /// The map for a `w` by `h` box: kinds as regions, folders as tiles in them.
    pub fn tiles(&self, w: f32, h: f32) -> Vec<Tile> {
        let mut kinds: Vec<(Kind, Vec<usize>, f64)> = Kind::ALL
            .into_iter()
            .map(|k| {
                let of: Vec<usize> = (0..self.all.len())
                    .filter(|&n| self.on_map(&self.all[n]) && self.all[n].item.kind == k)
                    .collect();
                let sum = of.iter().map(|&n| self.all[n].item.bytes as f64).sum();
                (k, of, sum)
            })
            .filter(|(_, _, sum)| *sum > 0.0)
            .collect();
        kinds.sort_by(|a, b| b.2.total_cmp(&a.2));
        let total: f64 = kinds.iter().map(|k| k.2).sum();
        let least = SMALLEST_TILE * total / f64::from(w * h).max(1.0);
        let weights: Vec<f64> = kinds.iter().map(|k| k.2).collect();
        let regions = squarify(
            &weights,
            Rect {
                x: 0.0,
                y: 0.0,
                w,
                h,
            },
        );
        let mut out = Vec::new();
        for ((kind, of, _), region) in kinds.into_iter().zip(regions) {
            let bytes = |n: &usize| self.all[*n].item.bytes as f64;
            // `all` is sorted by size, so the small ones are at the end.
            let big = of.iter().take_while(|n| bytes(n) >= least).count();
            let small = &of[big..];
            let mut groups: Vec<Vec<usize>> = of[..big].iter().map(|&n| vec![n]).collect();
            if !small.is_empty() {
                groups.push(small.to_vec());
            }
            groups.sort_by_key(|g| {
                std::cmp::Reverse(g.iter().map(|&n| self.all[n].item.bytes).sum::<u64>())
            });
            let weights: Vec<f64> = groups.iter().map(|g| g.iter().map(bytes).sum()).collect();
            for (of, rect) in groups
                .into_iter()
                .zip(squarify(&weights, region.inset(1.5)))
            {
                out.push(Tile {
                    rect: rect.inset(1.5),
                    kind,
                    of,
                });
            }
        }
        out
    }

    // What can be done ------------------------------------------------------------------------

    pub fn choosing(&self) -> bool {
        matches!(self.phase, Phase::Scanning | Phase::Ready | Phase::Done)
    }

    pub fn toggle(&mut self, n: usize) {
        if self.choosing()
            && let Some(e) = self.all.get_mut(n).filter(|e| Self::here(e))
        {
            e.picked = !e.picked;
        }
    }

    /// Picks them all, or drops them all when they already are. What's in use is only picked by hand.
    pub fn flip(&mut self, of: &[usize]) {
        if !self.choosing() {
            return;
        }
        if let [one] = of {
            return self.toggle(*one);
        }
        let free: Vec<usize> = of
            .iter()
            .copied()
            .filter(|&n| self.all[n].item.can() == Can::Go)
            .collect();
        let on = !free.iter().all(|&n| self.all[n].picked);
        for &n in if on { &free } else { of } {
            self.all[n].picked = on;
        }
    }

    pub fn drop_all(&mut self) {
        if self.choosing() {
            self.all.iter_mut().for_each(|e| e.picked = false);
        }
    }

    pub fn set_stop(&mut self, stop: usize) {
        if !self.choosing() {
            return;
        }
        self.stop = stop.min(STOPS.len() - 1);
        let (now, old) = (self.now, self.old_ms());
        for e in &mut self.all {
            if e.at == At::Disk {
                e.item.set_old(now - old);
            }
            e.picked = e.item.can() == Can::Go && e.item.unused_for(now, old);
        }
        // What's old inside a build depends on the ruler, so sizes moved.
        self.sort();
    }

    pub fn trash(&mut self) {
        if !matches!(self.phase, Phase::Ready | Phase::Done) || self.picked().0 == 0 {
            return;
        }
        let Some(line) = self.line() else { return };
        // The lowest tiles go first, like anything with the floor taken away.
        let mut order: Vec<(f32, usize)> = self
            .tiles(1000.0, 1000.0)
            .iter()
            .flat_map(|t| t.of.iter().map(|&n| (t.rect.y + t.rect.h, n)))
            .filter(|(_, n)| self.all[*n].picked)
            .collect();
        order.sort_by(|a, b| b.0.total_cmp(&a.0));
        let items = order
            .iter()
            .map(|(_, n)| self.all[*n].item.clone())
            .collect();
        self.phase = Phase::Trashing;
        self.hover = None;
        self.notice = None;
        work::trash(line, items, self.options().idle_ms, self.pretend);
    }

    /// Puts back what was moved in this window, or else what was moved last before it.
    pub fn put_back(&mut self) {
        let before = self.phase == Phase::Ready && self.last.is_some();
        if !before && !matches!(self.phase, Phase::Done | Phase::Sure) {
            return;
        }
        let Some(line) = self.line() else { return };
        self.notice = None;
        let moved: Vec<(String, Trashed)> = if before {
            let last = self.last.iter().flat_map(|b| &b.moved);
            last.map(|m| (m.trashed.from.display().to_string(), m.trashed.clone()))
                .collect()
        } else {
            self.all
                .iter()
                .filter_map(|e| Some((e.key.clone(), e.moved.clone()?)))
                .collect()
        };
        self.phase = Phase::Returning;
        work::put_back(line, moved, self.pretend);
    }

    pub fn delete(&mut self) {
        if self.phase != Phase::Sure {
            return;
        }
        let Some(line) = self.line() else { return };
        let moved = self
            .all
            .iter()
            .filter_map(|e| Some((e.item.clone(), e.moved.clone()?)))
            .collect();
        self.phase = Phase::Deleting;
        work::delete(line, moved, self.root.clone(), self.pretend);
    }

    /// Undo is over: trashed worktrees leave their repository's records, which frees their branches.
    pub fn forget(&mut self) {
        if !self.pretend {
            for e in self.all.iter().filter(|e| e.moved.is_some()) {
                worktrash::sweep::forget(&e.item);
            }
        }
    }

    // What happens ----------------------------------------------------------------------------

    fn entry(&mut self, key: &str) -> Option<&mut Entry> {
        self.all.iter_mut().find(|e| e.key == key)
    }

    /// A build and its old parts are listed apart: when one goes or comes back, the other changes.
    fn settle_twin(&mut self, key: &str, gone: bool) {
        let Some(e) = self.all.iter().find(|e| e.key == key) else {
            return;
        };
        let (path, kind, bytes) = (e.item.path.clone(), e.item.kind, e.item.bytes);
        for o in &mut self.all {
            if kind == Kind::Trim && o.item.path == path && o.item.kind != Kind::Trim {
                o.item.bytes = if gone {
                    o.item.bytes.saturating_sub(bytes)
                } else {
                    o.item.bytes + bytes
                };
            } else if kind != Kind::Trim
                && o.item.kind == Kind::Trim
                && o.item.path.starts_with(&path)
                && o.moved.is_none()
            {
                o.at = if gone { At::Trash } else { At::Disk };
                o.picked = false;
            }
        }
    }

    /// Takes the news. Returns whether anything changed, and in how many seconds to ask again.
    pub fn listen(&mut self, t: f64) -> (bool, Option<f64>) {
        let mut changed = false;
        while let Ok(n) = self.rx.try_recv() {
            changed |= self.hear(n);
        }
        if self.waiting.is_empty() {
            return (changed, None);
        }
        if t < self.merge_at && self.phase == Phase::Scanning {
            return (changed, Some(self.merge_at - t));
        }
        let items = std::mem::take(&mut self.waiting);
        self.add(items);
        self.merge_at = t + 0.22;
        (true, None)
    }

    pub fn hear(&mut self, n: News) -> bool {
        match n {
            News::Walking(n) => self.read = self.read.max(n),
            News::Measuring(n) => self.measuring = n,
            News::Found(i) => {
                self.waiting.push(*i);
                return false;
            }
            News::Scanned => {
                let items = std::mem::take(&mut self.waiting);
                self.add(items);
                self.phase = Phase::Ready;
            }
            News::Last(b) => self.last = b.map(|b| *b),
            News::Removed(path, r) => {
                let turn = ((path.len() % 7) as f32 - 3.0) * 0.05;
                let gone = r.is_ok();
                let mut freed = 0;
                if let Some(e) = self.entry(&path) {
                    e.picked = false;
                    match r {
                        Ok(moved) => {
                            e.at = At::Falling(turn);
                            if moved.is_none() && e.item.is_final() {
                                freed = e.item.bytes;
                            }
                            e.moved = moved;
                        }
                        Err(why) => e.refused = Some(why),
                    }
                }
                self.freed += freed;
                if gone {
                    self.settle_twin(&path, true);
                }
                self.arrange();
            }
            News::AllRemoved => {
                self.phase = if self.in_trash().0 > 0 {
                    self.last = None;
                    Phase::Done
                } else {
                    Phase::Ready
                };
            }
            News::Back(path, r) => {
                let at = worktrash::tilde(std::path::Path::new(&path), &self.home);
                match &r {
                    Ok(None) => {}
                    Ok(Some(note)) => self.notice = Some(format!("{at} is back, {note}.")),
                    Err(why) => self.notice = Some(format!("{at} didn't come back: {why}.")),
                }
                let back = r.is_ok();
                if let Some(e) = self.entry(&path) {
                    match r {
                        Ok(_) => {
                            e.at = At::Disk;
                            e.picked = true;
                        }
                        Err(why) => e.refused = Some(why),
                    }
                    e.moved = None;
                }
                if back {
                    self.settle_twin(&path, false);
                }
                self.arrange();
            }
            News::AllBack => {
                self.phase = Phase::Ready;
                // Moved before this window: the scan never saw them.
                if self.last.take().is_some() {
                    self.rescan();
                }
            }
            News::Deleted(path, r) => {
                let mut freed = 0;
                if let Some(e) = self.entry(&path) {
                    match r {
                        Ok(()) => freed = e.item.bytes,
                        Err(why) => e.refused = Some(why),
                    }
                    e.moved = None;
                }
                self.freed += freed;
            }
            News::AllDeleted => self.phase = Phase::Ready,
            News::Disk(d) => self.disk = d,
        }
        true
    }

    /// The fallen tiles have left the map: close the gaps. Returns whether there were any.
    pub fn settle(&mut self) -> bool {
        let mut any = false;
        for e in &mut self.all {
            if matches!(e.at, At::Falling(_)) {
                e.at = At::Trash;
                any = true;
            }
        }
        any
    }
}
