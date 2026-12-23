//! The worktrash window: a map of everything on your disk that can be made again. Tiles are folders,
//! as big as the space they take. Pick them, and they drop into the Trash.

mod demo;
mod model;
#[cfg(test)]
mod tests;
mod theme;
mod treemap;
mod views;
mod work;

use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use model::{Phase, Ui};
use rune::{App, AppSpec, Chrome, Key, KeyEvent, Titlebar, Tx, Waker};
use work::Line;

/// Handed over by `setup`, for the scan that starts once the window is up.
static WAKE: OnceLock<Waker> = OnceLock::new();
/// How long the last tile takes to fall out of the map.
const FALL: Duration = Duration::from_millis(720);

fn setup(s: &mut Ui, wake: Waker) {
    s.wake = Some(wake.clone());
    let _ = WAKE.set(wake);
}

fn poll(s: &mut Ui, t: f64, tx: &mut Tx) -> bool {
    let before = s.phase;
    let (mut changed, again) = s.listen(t);
    if let Some(secs) = again {
        tx.wake_after(Duration::from_secs_f64(secs.max(0.01)));
    }
    if before == Phase::Trashing && s.phase != Phase::Trashing {
        s.settle_at = Some(t + FALL.as_secs_f64());
        tx.wake_after(FALL);
    }
    if s.settle_at.is_some_and(|at| t >= at) {
        s.settle_at = None;
        changed |= s.settle();
    }
    changed
}

fn on_key(s: &mut Ui, ev: &KeyEvent, _: &mut Tx) -> bool {
    match &ev.key {
        _ if ev.is_command(',') => s.open_settings(),
        Key::Escape if s.settings.is_some() => s.close_settings(),
        // Behind the settings nothing may move.
        _ if s.settings.is_some() => return false,
        _ if ev.is_command('a') => {
            let all = s.listed(None);
            s.flip(&all);
        }
        _ if ev.is_command('z') => s.put_back(),
        _ if ev.is_command('r') => s.rescan(),
        Key::Backspace | Key::Delete if ev.mods.cmd => s.trash(),
        Key::Escape if s.phase == Phase::Sure => s.phase = Phase::Done,
        Key::Escape => s.drop_all(),
        Key::Left => s.set_stop(s.stop.saturating_sub(1)),
        Key::Right => s.set_stop(s.stop + 1),
        _ => return false,
    }
    true
}

fn main() {
    // What the schedule set in this window starts: no window, only the work.
    if std::env::args().skip(1).eq(["schedule", "run"]) {
        std::process::exit(i32::from(worktrash::schedule::run_and_tell().is_err()));
    }
    let given = std::env::args()
        .skip(1)
        .map(PathBuf::from)
        .find(|p| p.is_dir());
    let root = given
        .clone()
        .or_else(worktrash::home)
        .unwrap_or_else(|| PathBuf::from("/"));
    let mut state = Ui::new(root);
    state.configure(worktrash::config::load(), given.is_some());
    let options = state.options();
    let news = state.tx.clone();
    let spec = AppSpec::<Ui> {
        min_size: Some((940.0, 620.0)),
        setup: Some(setup),
        poll: Some(poll),
        on_key: Some(on_key),
        scenes: &[
            ("demo", demo::fill),
            ("scanning", demo::scanning),
            ("done", demo::done),
            ("busy", demo::busy),
            ("settings", demo::settings),
            ("shared", demo::shared),
            ("last", demo::last),
        ],
        ..AppSpec::new(
            "Worktrash",
            (1240.0, 800.0),
            || Ui::new(PathBuf::from("/")),
            views::view,
        )
    };
    App::new_with(spec, move || state)
        .titlebar(Titlebar::new(52.0))
        .chrome(Chrome {
            full_size_content: true,
            traffic_lights: Some((20.0, 20.0)),
            drag_regions: true,
        })
        .centered()
        // No undo without the window: trashed worktrees free their branches.
        .on_quit(|s, _| s.forget())
        // Headless runs skip this, so a picture never scans the disk.
        .on_ready(move |_| {
            if let Some(wake) = WAKE.get().filter(|_| !demo::ON.load(Ordering::Relaxed)) {
                work::scan(
                    Line {
                        tx: news.clone(),
                        wake: Arc::clone(wake),
                    },
                    options.clone(),
                );
            }
        })
        .run();
}
