//! worktrash on the command line: search, then a picker (in a terminal), a list, or JSON.

/// `println!`, but a reader that left (`| head -1`) is no reason to stop halfway through a move.
macro_rules! say {
    ($($t:tt)*) => {{
        use std::io::Write as _;
        let _ = writeln!(std::io::stdout(), $($t)*);
    }};
}
macro_rules! warn {
    ($($t:tt)*) => {{
        use std::io::Write as _;
        let _ = writeln!(std::io::stderr(), $($t)*);
    }};
}

mod args;
mod cmds;
mod mcp;
mod pick;
mod print;

use std::fmt::Write as _;
use std::io::{IsTerminal, Write as _};
use std::path::{Path, PathBuf};

use args::Args;
use worktrash::policy::{self, Standing};
use worktrash::rules::Kind;
use worktrash::sweep::{self, Event, How, Item, Options, Report, Source, days_ms};
use worktrash::{config, git, history, now_ms, size, tilde};

fn main() {
    if let Some(code) = cmds::run() {
        std::process::exit(code);
    }
    // Before the settings: a mistake in them must not hide the help.
    if args::help() {
        return;
    }
    let set = config::load().unwrap_or_else(|e| fail(2, &e));
    let mut args = match args::parse(std::env::args().skip(1), &set) {
        Ok(a) => a,
        Err(e) => fail(2, &e),
    };
    if args.app {
        open_app();
        return;
    }
    need_git();
    history::tidy();
    cmds::warn_lost(&set);
    let home = home();
    let tty = std::io::stdout().is_terminal();
    let talk = tty && !args.json;
    let choose = tty && std::io::stdin().is_terminal() && !args.json && !args.list && !args.clean;
    let old_ms = days_ms(args.old_days);
    let mut carry = pick::Carry::default();
    let (report, now) = loop {
        let options = Options {
            roots: args.roots.iter().map(|r| git::canon(r)).collect(),
            depth: args.depth,
            idle_ms: days_ms(args.idle_days),
            old_ms,
            kinds: args.only.clone(),
            keep: set.keep.clone(),
        };
        let report = search(&options, talk);
        let now = now_ms();
        if !choose {
            break (report, now);
        }
        let shared = args.only.contains(&Kind::Shared);
        if report.items.is_empty() && shared {
            say!("nothing to clean up here.");
            return;
        }
        match pick::run(
            &report.items,
            &home,
            now,
            old_ms,
            shared,
            args.delete,
            &mut carry,
        ) {
            Ok(pick::End::Go(picked)) => {
                remove_all(&picked, &report, &args, &home);
                return;
            }
            Ok(pick::End::Shared) if shared => args.only.retain(|k| *k != Kind::Shared),
            Ok(pick::End::Shared) => args.only.push(Kind::Shared),
            Ok(pick::End::Undo) => std::process::exit(cmds::undo(None)),
            Ok(pick::End::Quit) => {
                say!("nothing removed.");
                return;
            }
            Err(e) => fail(
                1,
                &format!("the terminal didn't cooperate ({e}); try --list"),
            ),
        }
    };
    if args.json {
        print::json(&report, now, old_ms);
    } else {
        print::list(&report, args.all, &home, now, old_ms, tty);
    }
    if args.clean {
        clean(&report, &args, &home, now, old_ms);
    }
}

fn need_git() {
    if std::process::Command::new("git")
        .arg("--version")
        .output()
        .is_err()
    {
        fail(2, "git isn't installed or isn't on PATH");
    }
}

fn home() -> String {
    worktrash::home()
        .map(|h| h.display().to_string().trim_end_matches('/').to_string())
        .unwrap_or_default()
}

fn fail(code: i32, why: &str) -> ! {
    warn!("worktrash: {why}");
    std::process::exit(code)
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
    let going = sweep::without_covered(going);
    let gone = report
        .worktrees
        .iter()
        .any(|r| r.standing == Standing::Gone);
    if going.is_empty() && !gone {
        return;
    }
    let nothing = going.is_empty() && stale(report).next().is_none();
    if !nothing && !args.yes && !std::io::stdin().is_terminal() {
        fail(1, "not a terminal; pass --yes to remove without asking");
    }
    if going.is_empty() {
        // Nothing but git's records of folders that are gone.
        if nothing || args.yes || ask("drop those records from git") {
            let n = prune_stale(report);
            if n > 0 {
                tell(
                    args,
                    &format!("{} dropped from git", print::count(n, "record")),
                );
            }
            leftover(report, args);
        }
        return;
    }
    if !args.yes {
        let bytes = going.iter().map(|i| i.bytes).sum();
        let finals = going.iter().filter(|i| i.is_final()).count();
        if finals > 0 && !args.delete {
            say!(
                "{} of them can't go to the Trash: deleted for good.",
                print::count(finals, "simulator")
            );
        }
        let what = format!(
            "{} {} ({})",
            if args.delete {
                "delete for good"
            } else {
                "move to the Trash"
            },
            print::count(going.len(), "folder"),
            size::human(bytes)
        );
        if !ask(&what) {
            say!("nothing removed.");
            return;
        }
    }
    remove_all(&going, report, args, home);
}

fn ask(what: &str) -> bool {
    let _ = write!(std::io::stdout(), "{what}? [y/N] ");
    let _ = std::io::stdout().flush();
    let mut answer = String::new();
    let _ = std::io::stdin().read_line(&mut answer);
    matches!(answer.trim(), "y" | "Y" | "yes")
}

/// Beside JSON, words go to the other output.
fn tell(args: &Args, s: &str) {
    if args.json {
        warn!("{s}");
    } else {
        say!("{s}");
    }
}

fn remove_all(items: &[Item], report: &Report, args: &Args, home: &str) {
    let how = if args.delete { How::Delete } else { How::Trash };
    let idle_ms = days_ms(args.idle_days);
    let batch = history::new_batch();
    let say = |s: &str| tell(args, s);
    let (mut removed, mut bytes, mut branches) = (0usize, 0u64, 0usize);
    let mut trashed = 0;
    for i in &sweep::without_covered(items.to_vec()) {
        match sweep::remove(i, how, idle_ms, batch) {
            Ok(t) => {
                removed += 1;
                trashed += usize::from(t.is_some());
                bytes += i.bytes;
                sweep::forget(i);
                // A worktree that can be put back needs no branch: its commit is on the default one.
                branches += usize::from(args.branches && branch_gone(i));
            }
            Err(e) => say(&format!("kept  {} ({e})", tilde(&i.path, home))),
        }
    }
    let gone = prune_stale(report);
    let mut line = if removed == 0 {
        "nothing removed".to_string()
    } else {
        format!(
            "{} {} · {} {}",
            if args.delete { "deleted" } else { "moved" },
            print::count(removed, "folder"),
            size::human(bytes),
            if args.delete {
                "freed"
            } else {
                "in the Trash (empty it to free the space; `worktrash undo` puts it back)"
            }
        )
    };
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
    if !args.delete && removed > trashed {
        let _ = write!(
            line,
            " · {} deleted for good",
            print::count(removed - trashed, "simulator")
        );
    }
    say(&line);
    leftover(report, args);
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

/// Worktrees whose folder is gone, so only git's record of them is left. With the folder around it gone
/// too, it may be on a disk that isn't connected; and one you keep is kept, wherever it is.
fn stale(report: &Report) -> impl Iterator<Item = &worktrash::worktrees::Row> {
    report.worktrees.iter().filter(|r| {
        r.standing == Standing::Gone && !r.kept && r.path.parent().is_some_and(Path::is_dir)
    })
}

fn prune_stale(report: &Report) -> usize {
    stale(report)
        .filter(|r| git::drop_record(&r.common, &r.path))
        .count()
}

/// Says why git still has a record of a worktree that isn't there.
fn leftover(report: &Report, args: &Args) {
    let n = report.worktrees.iter().filter(|r| {
        r.standing == Standing::Gone && !r.kept && !r.path.parent().is_some_and(Path::is_dir)
    });
    let n = n.count();
    if n > 0 {
        tell(
            args,
            &format!(
                "{} left on record: the folder around it is gone too, maybe with a disk that isn't connected. If not, `git worktree remove PATH` in its repository drops it",
                print::count(n, "worktree")
            ),
        );
    }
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
