//! The list and the JSON.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use worktrash::policy::{self, Standing};
use worktrash::rules::Kind;
use worktrash::sweep::{self, Can, Item, Report};
use worktrash::{ago, config, size, tilde};

/// Lines shown per kind before the rest is summed up.
const TOP: usize = 12;

pub fn count(n: usize, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

pub struct Ink {
    pub bold: &'static str,
    pub dim: &'static str,
    pub green: &'static str,
    pub off: &'static str,
}

const PLAIN: Ink = Ink {
    bold: "",
    dim: "",
    green: "",
    off: "",
};
const COLOR: Ink = Ink {
    bold: "\x1b[1m",
    dim: "\x1b[2m",
    green: "\x1b[32m",
    off: "\x1b[0m",
};

pub fn list(report: &Report, all: bool, home: &str, now: i64, old_ms: i64, tty: bool) {
    let c = if tty { COLOR } else { PLAIN };
    // A build with no parts old enough has nothing to say.
    let items: Vec<&Item> = report.items.iter().filter(|i| i.bytes > 0).collect();
    let stale = report
        .worktrees
        .iter()
        .filter(|r| r.standing == Standing::Gone)
        .count();
    if items.is_empty() && stale == 0 {
        say!("nothing to clean up here.");
        return;
    }
    let going = sweep::without_covered(
        items
            .iter()
            .filter(|i| i.suggested(now, old_ms))
            .map(|i| (*i).clone())
            .collect(),
    );
    let going_bytes: u64 = going.iter().map(|i| i.bytes).sum();
    say!(
        "{}{} can go{}: {}, all of it can be made again.\n",
        c.bold,
        size::human(going_bytes),
        c.off,
        count(going.len(), "folder"),
    );
    for kind in Kind::ALL {
        let shown: Vec<&Item> = items
            .iter()
            .copied()
            .filter(|i| i.kind == kind && (all || i.suggested(now, old_ms)))
            .collect();
        if shown.is_empty() {
            continue;
        }
        let bytes = shown.iter().map(|i| i.bytes).sum();
        say!(
            "{}{}{}  {}{}, {}{}",
            c.bold,
            kind.title(),
            c.off,
            c.dim,
            size::human(bytes),
            count(shown.len(), "folder"),
            c.off
        );
        let top = if all { shown.len() } else { TOP };
        for i in shown.iter().take(top) {
            line(i, home, now, old_ms, &c);
        }
        let rest = &shown[top.min(shown.len())..];
        if !rest.is_empty() {
            let bytes = rest.iter().map(|i| i.bytes).sum();
            say!(
                "  {}{:>7}  in {} smaller ones{}",
                c.dim,
                size::human(bytes),
                rest.len(),
                c.off
            );
        }
        say!();
    }
    footer(report, all, now, old_ms, stale, &c);
}

fn line(i: &Item, home: &str, now: i64, old_ms: i64, c: &Ink) {
    let mark = if i.suggested(now, old_ms) {
        format!("{}will go{}", c.green, c.off)
    } else {
        "       ".into()
    };
    let note = match (i.why(), i.kind) {
        ("", _) => i.back.clone(),
        (why, _) => why.to_string(),
    };
    say!(
        "  {:>7}  {:>5}  {mark}  {:<30}  {}",
        size::human(i.bytes),
        ago(now - i.used_ms),
        note,
        tilde(&i.path, home)
    );
}

fn footer(report: &Report, all: bool, now: i64, old_ms: i64, stale: usize, c: &Ink) {
    let sum = |f: &dyn Fn(&Item) -> bool| {
        // What's in a kept folder, or the old parts of a build in use, is counted with it.
        let of = report.items.iter().filter(|i| f(i)).cloned().collect();
        sweep::without_covered(of)
            .iter()
            .fold((0usize, 0u64), |(n, b), i| (n + 1, b + i.bytes))
    };
    let recent = sum(&|i| i.can() != Can::Stay && i.bytes > 0 && !i.suggested(now, old_ms));
    let kept = sum(&|i| i.can() == Can::Stay);
    if recent.0 > 0 {
        say!(
            "{} more used in the last {} ({}).",
            recent.0,
            config::days(config::in_days(old_ms)),
            size::human(recent.1)
        );
    }
    if kept.0 > 0 {
        say!(
            "{} kept: they hold work, are in use, belong to another tool, or you keep them ({}).",
            count(kept.0, "folder"),
            size::human(kept.1)
        );
    }
    if stale > 0 {
        say!(
            "{} already gone from disk, still on record in git.",
            count(stale, "worktree")
        );
    }
    let all_hint = if !all && recent.0 + kept.0 > 0 {
        "   --all lists those too"
    } else {
        ""
    };
    say!(
        "{}`worktrash` picks one by one   `worktrash --clean` moves them to the Trash{all_hint}{}",
        c.dim,
        c.off
    );
}

fn string(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            c if (c as u32) < 0x20 => {
                let _ = write!(o, "\\u{:04x}", c as u32);
            }
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

/// `worktrees`, `total_bytes` and `can_go_bytes` are what 0.1 printed; `folders` came with 0.2, `trims` with
/// 0.3. Trims are apart from `folders`: someone who deletes every folder that can go must not delete a whole
/// build for its old parts.
pub fn json(report: &Report, now: i64, old_ms: i64) {
    let mut o = String::from("{\"worktrees\":[");
    for (n, r) in report.worktrees.iter().enumerate() {
        if n > 0 {
            o.push(',');
        }
        let _ = write!(
            o,
            "{{\"path\":{},\"repo\":{},\"branch\":{},\"bytes\":{},\"idle_hours\":{},\"state\":{},\"can_go\":{}}}",
            string(&r.path.display().to_string()),
            string(&r.repo.display().to_string()),
            r.branch.as_deref().map_or("null".into(), string),
            r.size,
            if r.snap.exists {
                (r.snap.idle_ms / policy::HOUR_MS).to_string()
            } else {
                "null".into()
            },
            string(if r.kept {
                "you always keep it"
            } else {
                &r.label
            }),
            policy::removable(&r.standing) && !r.kept,
        );
    }
    let trees = &report.worktrees;
    let total: u64 = trees.iter().map(|r| r.size).sum();
    let going: u64 = trees
        .iter()
        .filter(|r| policy::removable(&r.standing) && !r.kept)
        .map(|r| r.size)
        .sum();
    let _ = write!(
        o,
        "],\"total_bytes\":{total},\"can_go_bytes\":{going},\"folders\":["
    );
    let folders: Vec<&Item> = report
        .items
        .iter()
        .filter(|i| i.kind != Kind::Worktree && i.kind != Kind::Trim)
        .collect();
    for (n, i) in folders.iter().enumerate() {
        if n > 0 {
            o.push(',');
        }
        let _ = write!(
            o,
            "{{\"path\":{},\"project\":{},\"kind\":{},\"tech\":{},\"bytes\":{},\"idle_hours\":{},\"comes_back_with\":{},\"in_use\":{},\"can_go\":{}}}",
            string(&i.path.display().to_string()),
            string(&i.name),
            string(i.kind.id()),
            string(i.tech),
            i.bytes,
            (now - i.used_ms) / policy::HOUR_MS,
            string(&i.back),
            i.can() == Can::InUse,
            i.suggested(now, old_ms),
        );
    }
    let sum = |f: &dyn Fn(&&&Item) -> bool| -> u64 {
        folders.iter().filter(|i| f(i)).map(|i| i.bytes).sum()
    };
    let techs: BTreeSet<&str> = folders.iter().map(|i| i.tech).collect();
    let trims: Vec<String> = report
        .items
        .iter()
        .filter(|i| i.kind == Kind::Trim)
        .map(|i| {
            format!(
                "{{\"build\":{},\"project\":{},\"tech\":{},\"old_bytes\":{},\"idle_hours\":{},\"can_go\":{}}}",
                string(&i.path.display().to_string()),
                string(&i.name),
                string(i.tech),
                i.bytes,
                if i.bytes > 0 {
                    ((now - i.used_ms) / policy::HOUR_MS).to_string()
                } else {
                    "null".into()
                },
                i.suggested(now, old_ms),
            )
        })
        .collect();
    let techs: Vec<String> = techs.into_iter().map(string).collect();
    let _ = write!(
        o,
        "],\"folders_bytes\":{},\"folders_can_go_bytes\":{},\"techs\":[{}],\"trims\":[{}]}}",
        sum(&|_| true),
        sum(&|i| i.suggested(now, old_ms)),
        techs.join(","),
        trims.join(",")
    );
    say!("{o}");
}
