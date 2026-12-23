//! Everything slow, off the UI thread. Results come back over a channel and wake the window.

use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::time::Duration;

use rune::Waker;
use worktrash::history::{self, Batch};
use worktrash::sweep::{self, Event, How, Item, Options};
use worktrash::trash::{self, Trashed};

/// Things are told apart by their `Item::key()`.
pub enum News {
    Walking(usize),
    Measuring(usize),
    Found(Box<Item>),
    Scanned,
    /// The last batch that can still come back.
    Last(Option<Box<Batch>>),
    Removed(String, Result<Option<Trashed>, String>),
    AllRemoved,
    /// Back, with what to know about it.
    Back(String, Result<Option<String>, String>),
    AllBack,
    Deleted(String, Result<(), String>),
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

pub fn scan(line: Line, options: Options) {
    std::thread::spawn(move || {
        history::tidy();
        line.say(News::Last(history::last().map(Box::new)));
        let root = options.roots.first().cloned().unwrap_or_default();
        line.say(News::Disk(worktrash::disk(&root)));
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
pub fn trash(line: Line, items: Vec<Item>, idle_ms: i64, pretend: bool) {
    std::thread::spawn(move || {
        let gap = Duration::from_millis((1400 / items.len().max(1) as u64).clamp(4, 45));
        let batch = history::new_batch();
        for i in items {
            let r = if pretend {
                Ok(Some(Trashed {
                    from: i.path.clone(),
                    at: Some(i.path.clone()),
                    ..Trashed::default()
                }))
            } else {
                sweep::remove(&i, How::Trash, idle_ms, batch)
            };
            line.say(News::Removed(i.key(), r));
            std::thread::sleep(gap);
        }
        line.say(News::AllRemoved);
    });
}

pub fn put_back(line: Line, moved: Vec<(String, Trashed)>, pretend: bool) {
    std::thread::spawn(move || {
        for (key, t) in moved {
            let r = if pretend {
                Ok(None)
            } else {
                history::put_back_one(&t)
            };
            line.say(News::Back(key, r));
        }
        line.say(News::AllBack);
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
            line.say(News::Deleted(i.key(), r));
        }
        if !pretend {
            history::tidy();
            line.say(News::Disk(worktrash::disk(&root)));
        }
        line.say(News::AllDeleted);
    });
}
