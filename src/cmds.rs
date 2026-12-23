//! The commands beside looking and cleaning: `undo`, `history`, `keep`, `schedule`, `config`, `mcp`.

use std::path::{Path, PathBuf};

use worktrash::config::{self, Config, Every};
use worktrash::history::{self, Batch, Moved};
use worktrash::trash::{Shape, There};
use worktrash::{ago, git, now_ms, schedule, size, tilde};

use crate::print::count;
use crate::{args, home, mcp, need_git};

const SCHEDULE_HELP: &str = "worktrash schedule: clean up by itself

  worktrash schedule                     what is set
  worktrash schedule weekly              say on Mondays at 10 what could go
  worktrash schedule weekly --clean      move it to the Trash instead (`worktrash undo` puts it back)
  worktrash schedule off
  worktrash schedule run                 do now what the schedule does

  daily, weekly, monthly   how often
  --clean, --tell          move to the Trash, or only say so (default: --tell)
  --old <DAYS>             what nobody used for this long (default: 60)
  --below <PERCENT>        only when less than this much of the disk is free (default: 0, always)";

type Done = Result<i32, String>;

/// Runs the command in the arguments and gives its exit code. None: there is none.
pub fn run() -> Option<i32> {
    let mut it = std::env::args().skip(1);
    let cmd = it.next()?;
    let rest: Vec<String> = it.collect();
    let known = [
        "undo", "history", "keep", "unkeep", "schedule", "config", "mcp",
    ];
    if known.contains(&cmd.as_str()) && rest.iter().any(|a| a == "-h" || a == "--help") {
        say!(
            "{}",
            if cmd == "schedule" {
                SCHEDULE_HELP
            } else {
                args::HELP
            }
        );
        return Some(0);
    }
    let done = match cmd.as_str() {
        "undo" => match rest.as_slice() {
            [] => Ok(undo(None)),
            [n] => match n.parse() {
                Ok(n) => Ok(undo(Some(n))),
                Err(_) => Err(format!("undo takes a number from the history, not {n}")),
            },
            _ => Err("undo takes one number".into()),
        },
        "history" => match rest.iter().map(String::as_str).collect::<Vec<_>>()[..] {
            [] => list(false),
            ["--json"] => list(true),
            _ => Err("history takes only --json".into()),
        },
        "keep" if rest.is_empty() => kept(),
        "keep" => keep(&rest, true),
        "unkeep" if rest.is_empty() => Err("unkeep needs a path".into()),
        "unkeep" => keep(&rest, false),
        "schedule" => plan(&rest),
        "config" | "mcp" if !rest.is_empty() => {
            Err(format!("{cmd} takes nothing more, not {}", rest.join(" ")))
        }
        "config" => settings(),
        "mcp" => {
            need_git();
            mcp::serve();
            Ok(0)
        }
        _ => return None,
    };
    Some(done.unwrap_or_else(|e| {
        warn!("worktrash: {e}");
        2
    }))
}

/// Puts back a batch: the one asked for, or the last with something still in the Trash.
pub fn undo(n: Option<usize>) -> i32 {
    let batch = match (n, history::batches()) {
        (_, Err(e)) => {
            warn!("worktrash: {e}");
            return 1;
        }
        (None, Ok(_)) => history::last(),
        (Some(n), Ok(all)) => all.into_iter().find(|b| b.n == n),
    };
    let Some(batch) = batch else {
        warn!(
            "worktrash: {}",
            n.map_or("nothing to undo".into(), |n| format!(
                "no {n} in the history"
            ))
        );
        return 1;
    };
    let home = home();
    let (mut back, mut bytes, mut stuck) = (0, 0, 0);
    for m in &batch.moved {
        let at = m.place(&home);
        match history::put_back(m) {
            Ok(note) => {
                back += 1;
                bytes += m.bytes;
                let note = note.map(|n| format!(" ({n})")).unwrap_or_default();
                say!("back  {at}{note}");
            }
            Err(e) => {
                stuck += 1;
                say!("not   {at} ({e})");
            }
        }
    }
    say!(
        "put back {} of {} · {}",
        back,
        count(batch.moved.len(), "folder"),
        size::human(bytes)
    );
    // The same command again would try the same batch again.
    if n.is_none() && back == 0 {
        let all = history::batches().unwrap_or_default();
        let before = all
            .iter()
            .rev()
            .find(|b| b.n < batch.n && !b.left().is_empty());
        if let Some(b) = before {
            say!(
                "`worktrash undo {}` puts back what was moved before that",
                b.n
            );
        }
    }
    i32::from(stuck > 0)
}

fn state(b: &Batch) -> String {
    let left = b.left();
    let away = |m: &&Moved| {
        let at = m.trashed.at.as_ref().and_then(|p| p.parent());
        at.is_some_and(|p| !p.is_dir())
    };
    if left.iter().any(away) {
        return "in a Trash that isn't there now".into();
    }
    let unknown = left
        .iter()
        .any(|m| m.there() == There::Unknown && m.trashed.at.is_none());
    match left.len() {
        0 => "no longer in the Trash".into(),
        _ if unknown => "in the Recycle Bin, unless you emptied it".into(),
        n if n == b.moved.len() => "in the Trash".into(),
        n => format!("{n} still in the Trash"),
    }
}

fn list(json: bool) -> Done {
    let all = history::batches()?;
    if json {
        let rows: Vec<_> = all.iter().map(mcp::batch).collect();
        say!("{}", serde_json::Value::from(rows));
        return Ok(0);
    }
    if all.is_empty() {
        say!("nothing was moved yet.");
    }
    let now = now_ms();
    for b in all.iter().rev() {
        let bytes = b.moved.iter().map(|m| m.bytes).sum();
        let name = |m: &Moved| {
            if m.trashed.shape == Shape::Build {
                format!("{} (old parts)", m.name)
            } else {
                m.name.clone()
            }
        };
        let mut names: Vec<String> = b.moved.iter().map(name).collect();
        names.dedup();
        let more = names.len().saturating_sub(4);
        names.truncate(4);
        say!(
            "{:>4}  {:>5}  {:>7}  {:<11}  {}: {}{}",
            b.n,
            ago(now - b.id),
            size::human(bytes),
            count(b.moved.len(), "folder"),
            state(b),
            names.join(", "),
            if more > 0 {
                format!(" and {more} more")
            } else {
                String::new()
            }
        );
    }
    Ok(0)
}

fn kept() -> Done {
    let c = config::load()?;
    if c.keep.is_empty() {
        say!("nothing is kept yet: `worktrash keep PATH`");
    }
    for p in &c.keep {
        let lost = if p.exists() {
            ""
        } else {
            "  (nothing is there)"
        };
        say!("{}{lost}", tilde(p, &home()));
    }
    Ok(0)
}

fn keep(paths: &[String], on: bool) -> Done {
    let mut full = Vec::new();
    for p in paths {
        if p.starts_with('-') {
            return Err(format!("not a path: {p}"));
        }
        let p = std::path::absolute(config::full(p)).map_err(|e| e.to_string())?;
        // One that's gone can still be taken off the list.
        if on && !p.exists() {
            return Err(format!("not there: {}", p.display()));
        }
        full.push(git::canon(&p));
    }
    for p in &full {
        let at = tilde(p, &home());
        let changed = config::set_kept(p, on)?;
        if !on {
            let keep = config::load()?.keep;
            if let Some(k) = keep.iter().find(|k| p.starts_with(k)) {
                say!("still kept: {at}, because you keep {}", tilde(k, &home()));
                continue;
            }
        }
        say!(
            "{}",
            match (changed, on) {
                (true, true) => format!("always kept: {at}"),
                (false, true) => format!("already kept: {at}"),
                (true, false) => format!("no longer kept: {at}"),
                (false, false) => format!("wasn't kept: {at}"),
            }
        );
    }
    Ok(0)
}

fn plan(rest: &[String]) -> Done {
    let mut c = config::load()?;
    let was = c.clone();
    let mut it = rest.iter().cloned();
    let mut every = None;
    while let Some(a) = it.next() {
        match a.as_str() {
            "run" if rest.len() == 1 => {
                need_git();
                schedule::run_and_tell()?;
                return Ok(0);
            }
            "off" => every = Some(None),
            "--clean" => c.schedule.clean = true,
            "--tell" => c.schedule.clean = false,
            "--old" => {
                c.schedule.old_days =
                    args::days(&args::value(&mut it, "--old", "a number of days")?)?;
            }
            "--below" => {
                c.schedule.below = args::value(&mut it, "--below", "a percentage")?
                    .trim_end_matches('%')
                    .parse()
                    .ok()
                    .filter(|p| *p <= 100)
                    .ok_or("--below takes 0 to 100")?;
            }
            s => match Every::from_id(s) {
                Some(e) => every = Some(Some(e)),
                None => return Err(format!("schedule: no such option {s} (see --help)")),
            },
        }
    }
    if let Some(e) = every {
        c.schedule.every = e;
    } else if c != was && c.schedule.every.is_none() {
        return Err("say how often too: daily, weekly or monthly".into());
    }
    if c != was || every.is_some() {
        let new = c.schedule.clone();
        c = config::update(|c| {
            c.schedule = new;
            // The job first: settings must never say it runs when it doesn't.
            if every.is_some() {
                schedule::apply(c)?;
            }
            Ok(())
        })?;
    }
    say!("{}", say_plan(&c));
    Ok(0)
}

/// A kept path that isn't there keeps nothing: a typo, or a disk that isn't connected.
pub fn warn_lost(c: &Config) {
    for p in c.lost() {
        warn!(
            "worktrash: you keep {}, but nothing is there",
            tilde(p, &home())
        );
    }
}

fn say_plan(c: &Config) -> String {
    let s = &c.schedule;
    let Some(e) = s.every else {
        return "nothing runs by itself: `worktrash schedule weekly`".into();
    };
    format!(
        "{} at 10:00, {} what nobody used for {}{}.",
        match e {
            Every::Day => "every day",
            Every::Week => "every Monday",
            Every::Month => "on the 1st of the month",
        },
        if s.clean {
            "move to the Trash"
        } else {
            "say how much could go of"
        },
        config::days(s.old_days),
        if s.below > 0 {
            format!(", when less than {}% of the disk is free", s.below)
        } else {
            String::new()
        }
    )
}

fn settings() -> Done {
    let f = config::file()?;
    let home = home();
    say!("{}\n", tilde(&f, &home));
    let c = config::load()?;
    let paths = |v: &[PathBuf], none: &str| {
        if v.is_empty() {
            return none.to_string();
        }
        let of = |p: &PathBuf| tilde(Path::new(p), &home);
        v.iter().map(of).collect::<Vec<_>>().join(", ")
    };
    say!("folder    {}", paths(&c.folders, "~"));
    say!("keep      {}", paths(&c.keep, "nothing"));
    say!("depth     {}", c.depth);
    say!("idle      {}", config::days(c.idle_days));
    say!("old       {}", config::days(c.old_days));
    say!("shared    {}", if c.shared { "yes" } else { "no" });
    say!("schedule  {}", say_plan(&c));
    warn_lost(&c);
    Ok(0)
}
