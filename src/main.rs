//! worktrash on the command line: search, then a picker (in a terminal), a list, or JSON.

mod args;
mod pick;
mod print;

use std::fmt::Write as _;
use std::io::{IsTerminal, Write as _};
use std::path::{Path, PathBuf};

use args::Args;
use worktrash::policy::{self, Standing};
use worktrash::rules::Kind;
use worktrash::sweep::{self, Event, How, Item, Options, Report, Source};
use worktrash::{git, now_ms, size, tilde};

fn main() {
    let args = match args::parse(std::env::args().skip(1)) {
        Ok(a) => a,
        Err(e) => fail(2, &e),
    };
    if args.app {
        open_app();
        return;
    }
    if std::process::Command::new("git")
        .arg("--version")
        .output()
        .is_err()
    {
        fail(2, "git isn't installed or isn't on PATH");
    }
    let home = worktrash::home()
        .map(|h| h.display().to_string().trim_end_matches('/').to_string())
        .unwrap_or_default();
    let tty = std::io::stdout().is_terminal();
    let talk = tty && !args.json;
    let options = Options {
        roots: args.roots.iter().map(|r| git::canon(r)).collect(),
        depth: args.depth,
        idle_ms: days_to_ms(args.idle_days),
        kinds: args.only.clone(),
    };
    let report = search(&options, talk);
    let now = now_ms();
    let old_ms = days_to_ms(args.old_days);

    if args.json {
        print::json(&report, now, old_ms);
    }
    let choose = tty && std::io::stdin().is_terminal() && !args.json && !args.list && !args.clean;
    if choose {
        if report.items.is_empty() {
            println!("nothing to clean up here.");
            return;
        }
        let picked = match pick::run(&report.items, &home, now, old_ms) {
            Ok(Some(p)) => p,
            Ok(None) => {
                println!("nothing removed.");
                return;
            }
            Err(e) => fail(
                1,
                &format!("the terminal didn't cooperate ({e}); try --list"),
            ),
        };
        remove_all(&picked, &report, &args, &home);
        return;
    }
    if !args.json {
        print::list(&report, args.all, &home, now, old_ms, tty);
    }
    if args.clean {
        clean(&report, &args, &home, now, old_ms);
    }
}

fn fail(code: i32, why: &str) -> ! {
    eprintln!("worktrash: {why}");
    std::process::exit(code)
}

#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    reason = "days typed on the command line, far inside i64"
)]
fn days_to_ms(days: f64) -> i64 {
    (days * policy::DAY_MS as f64) as i64
}

/// Runs the search, with one line that keeps count when someone is watching.
fn search(options: &Options, talk: bool) -> Report {
    let seen = std::sync::Mutex::new((0usize, 0u64));
    let report = sweep::sweep(options, &|e| {
        if !talk {
            return;
        }
        let Ok(mut n) = seen.lock() else { return };
        match e {
            Event::Walking(dirs) => eprint!("\r\x1b[2Klooking … {dirs} folders read"),
            Event::Measuring(_) => {}
            Event::Item(i) => {
                n.0 += 1;
                n.1 += i.bytes;
                eprint!("\r\x1b[2Kmeasuring … {} found, {}", n.0, size::human(n.1));
            }
        }
    });
    if talk {
        eprint!("\r\x1b[2K");
    }
    report
}

fn clean(report: &Report, args: &Args, home: &str, now: i64, old_ms: i64) {
    let going: Vec<Item> = report
        .items
        .iter()
        .filter(|i| i.suggested(now, old_ms))
        .cloned()
        .collect();
    let stale = report
        .worktrees
        .iter()
        .any(|r| r.standing == Standing::Gone);
    if going.is_empty() && !stale {
        return;
    }
    if !args.yes {
        if !std::io::stdin().is_terminal() {
            fail(1, "not a terminal; pass --yes to remove without asking");
        }
        let bytes = going.iter().map(|i| i.bytes).sum();
        print!(
            "{} {} ({})? [y/N] ",
            if args.delete {
                "delete for good"
            } else {
                "move to the Trash"
            },
            print::count(going.len(), "folder"),
            size::human(bytes)
        );
        let _ = std::io::stdout().flush();
        let mut answer = String::new();
        let _ = std::io::stdin().read_line(&mut answer);
        if !matches!(answer.trim(), "y" | "Y" | "yes") {
            println!("nothing removed.");
            return;
        }
    }
    remove_all(&going, report, args, home);
}

fn remove_all(items: &[Item], report: &Report, args: &Args, home: &str) {
    let how = if args.delete { How::Delete } else { How::Trash };
    let idle_ms = days_to_ms(args.idle_days);
    let say = |s: &str| {
        if args.json {
            eprintln!("{s}");
        } else {
            println!("{s}");
        }
    };
    let (mut removed, mut bytes, mut branches) = (0usize, 0u64, 0usize);
    for i in items {
        match sweep::remove(i, how, idle_ms) {
            Ok(_) => {
                removed += 1;
                bytes += i.bytes;
                sweep::forget(i);
                branches += usize::from(args.branches && branch_gone(i));
            }
            Err(e) => say(&format!("kept  {} ({e})", tilde(&i.path, home))),
        }
    }
    let gone = prune_stale(report);
    let mut line = format!(
        "{} {} · {} {}",
        if args.delete { "deleted" } else { "moved" },
        print::count(removed, "folder"),
        size::human(bytes),
        if args.delete {
            "freed"
        } else {
            "in the Trash (empty it to free the space)"
        }
    );
    if gone > 0 {
        let _ = write!(
            line,
            " · {gone} stale {} pruned",
            if gone == 1 { "entry" } else { "entries" }
        );
    }
    if branches > 0 {
        let _ = write!(
            line,
            " · {branches} merged {} deleted",
            if branches == 1 { "branch" } else { "branches" }
        );
    }
    say(&line);
}

/// Deletes a removed worktree's branch when the default branch already has all of it.
fn branch_gone(i: &Item) -> bool {
    let Source::Worktree(r, targets) = &i.source else {
        return false;
    };
    let Some(b) = &r.branch else { return false };
    let unique = targets
        .first()
        .and_then(|t| git::unique_commits(&r.common, b, t));
    policy::branch_goes(true, unique) && git::delete_branch(&r.common, b)
}

/// Worktrees whose folder was already gone: only git's record of them is left.
fn prune_stale(report: &Report) -> usize {
    let gone: Vec<_> = report
        .worktrees
        .iter()
        .filter(|r| r.standing == Standing::Gone)
        .collect();
    let repos: std::collections::BTreeSet<&Path> =
        gone.iter().map(|r| r.common.as_path()).collect();
    for c in repos {
        git::prune(c);
    }
    gone.len()
}

/// Opens the window, when the app is there: beside this binary, on PATH, or in Applications.
fn open_app() {
    let beside = std::env::current_exe()
        .ok()
        .and_then(|p| Some(p.parent()?.join("worktrash-app")));
    let tries = beside.into_iter().chain([PathBuf::from("worktrash-app")]);
    for t in tries {
        if std::process::Command::new(t).spawn().is_ok() {
            return;
        }
    }
    if cfg!(target_os = "macos")
        && std::process::Command::new("open")
            .args(["-a", "Worktrash"])
            .status()
            .is_ok_and(|s| s.success())
    {
        return;
    }
    fail(
        1,
        "the app isn't installed; build it from app/ (see the README)",
    );
}

/// The kinds a flag may name, for messages.
fn kind_ids() -> String {
    Kind::ALL.map(Kind::id).join(", ")
}
