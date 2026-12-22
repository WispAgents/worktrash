//! Everything slow, off the UI thread. Results come back over a channel and wake the window.

use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::time::Duration;

use rune::Waker;
use worktrash::policy::DAY_MS;
use worktrash::rules::Kind;
use worktrash::sweep::{self, Event, How, Item, Options};
use worktrash::trash::{self, Trashed};

pub enum News {
    Walking(usize),
    Measuring(usize),
    Found(Box<Item>),
    Scanned,
    Removed(PathBuf, Result<Option<Trashed>, String>),
    AllRemoved,
    Back(PathBuf, Result<(), String>),
    Deleted(PathBuf, Result<(), String>),
    AllDeleted,
    Disk(Option<(u64, u64)>),
}

#[derive(Clone)]
pub struct Line {
    pub tx: Sender<News>,
    pub wake: Waker,
}

impl Line {
    fn say(&self, n: News) {
        if self.tx.send(n).is_ok() {
            (self.wake)();
        }
    }
}

pub fn scan(line: Line, root: PathBuf) {
    std::thread::spawn(move || {
        line.say(News::Disk(worktrash::disk(&root)));
        let options = Options {
            roots: vec![worktrash::git::canon(&root)],
            depth: 8,
            idle_ms: DAY_MS,
            kinds: Kind::ALL.to_vec(),
        };
        sweep::sweep(&options, &|e| {
            line.say(match e {
                Event::Walking(n) => News::Walking(n),
                Event::Measuring(n) => News::Measuring(n),
                Event::Item(i) => News::Found(i),
            });
        });
        line.say(News::Scanned);
    });
}

/// Moves them to the Trash in order. A move takes no time, so they're spaced out just enough to be seen.
pub fn trash(line: Line, items: Vec<Item>, pretend: bool) {
    std::thread::spawn(move || {
        let gap = Duration::from_millis((1400 / items.len().max(1) as u64).clamp(4, 45));
        for i in items {
            let r = if pretend {
                Ok(Some(Trashed {
                    from: i.path.clone(),
                    at: Some(i.path.clone()),
                }))
            } else {
                sweep::remove(&i, How::Trash, DAY_MS)
            };
            line.say(News::Removed(i.path, r));
            std::thread::sleep(gap);
        }
        line.say(News::AllRemoved);
    });
}

pub fn put_back(line: Line, moved: Vec<Trashed>, pretend: bool) {
    std::thread::spawn(move || {
        for t in moved {
            let r = if pretend { Ok(()) } else { trash::put_back(&t) };
            line.say(News::Back(t.from, r));
        }
    });
}

/// Deletes what we put in the Trash, and only that.
pub fn delete(line: Line, moved: Vec<(Item, Trashed)>, root: PathBuf, pretend: bool) {
    std::thread::spawn(move || {
        for (i, t) in moved {
            let r = if pretend { Ok(()) } else { trash::delete(&t) };
            if r.is_ok() && !pretend {
                sweep::forget(&i);
            }
            line.say(News::Deleted(t.from, r));
        }
        if !pretend {
            line.say(News::Disk(worktrash::disk(&root)));
        }
        line.say(News::AllDeleted);
    });
}
