//! worktrash for coding agents, over the Model Context Protocol: JSON-RPC, one message per line. An agent
//! can look, move what may go to the Trash, and put it back. It can't delete for good, reach what's in use
//! or holds work, or move anything it didn't get from `find`.

use std::collections::HashMap;
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use worktrash::config;
use worktrash::history::{self, Batch};
use worktrash::policy::DAY_MS;
use worktrash::rules::Kind;
use worktrash::sweep::{self, Can, How, Item, Options, days_ms};
use worktrash::trash::There;
use worktrash::{git, now_ms, size};

const VERSIONS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

/// What the last `find`s gave out, and how long unused counted as idle then.
type Known = HashMap<String, (Item, i64)>;

pub fn serve() {
    let mut known = Known::new();
    let mut out = std::io::stdout();
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { return };
        if line.trim().is_empty() {
            continue;
        }
        let Some(answer) = answer(&line, &mut known) else {
            continue;
        };
        if writeln!(out, "{answer}")
            .and_then(|()| out.flush())
            .is_err()
        {
            return;
        }
    }
}

fn answer(line: &str, known: &mut Known) -> Option<Value> {
    let error = |id: &Value, code: i32, message: &str| {
        Some(json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}}))
    };
    let Ok(msg) = serde_json::from_str::<Value>(line) else {
        return error(&Value::Null, -32700, "not JSON");
    };
    let id = msg.get("id")?; // a notification wants no answer
    let params = &msg["params"];
    let result = match msg["method"].as_str() {
        Some("initialize") => {
            let asked = params["protocolVersion"].as_str().unwrap_or_default();
            let version = VERSIONS
                .iter()
                .find(|v| **v == asked)
                .unwrap_or(&VERSIONS[0]);
            json!({
                "protocolVersion": version,
                "capabilities": {"tools": {}},
                "serverInfo": {"name": "worktrash", "version": env!("CARGO_PKG_VERSION")},
                "instructions": "Finds what work left on disk and can be made again: finished git worktrees, dependencies, builds, caches. Call `find`, then `trash` with ids from it. Everything goes to the Trash and `undo` puts it back. To clean up after yourself, `find` with `paths` set to your own worktree and idle_days 0.",
            })
        }
        Some("ping") => json!({}),
        Some("tools/list") => json!({"tools": tools()}),
        Some("tools/call") => {
            let args = &params["arguments"];
            let done = match params["name"].as_str() {
                Some(name) if unknown(name, args).is_some() => Err(format!(
                    "{name} has no argument {}",
                    unknown(name, args).unwrap_or_default()
                )),
                Some("find") => find(args, known),
                Some("trash") => trash(args, known),
                Some("undo") => undo(args),
                Some("history") => {
                    history::batches().map(|b| json!(b.iter().rev().map(batch).collect::<Vec<_>>()))
                }
                _ => return error(id, -32602, "no such tool"),
            };
            let (failed, text) = match done {
                Ok(v) => (false, v.to_string()),
                Err(e) => (true, e),
            };
            json!({"content": [{"type": "text", "text": text}], "isError": failed})
        }
        _ => return error(id, -32601, "no such method"),
    };
    Some(json!({"jsonrpc": "2.0", "id": id, "result": result}))
}

fn tools() -> Value {
    let kinds: Vec<&str> = Kind::ALL.iter().map(|k| k.id()).collect();
    json!([
        {
            "name": "find",
            "description": "List what can be made again: finished git worktrees, node_modules and the like, builds, old parts of Cargo builds still in use (trims), caches. Biggest first. Changes nothing.",
            "inputSchema": {"type": "object", "properties": {
                "paths": {"type": "array", "items": {"type": "string"}, "description": "Folders to look in. Default: the user's own settings, or the home folder (slower)."},
                "kinds": {"type": "array", "items": {"type": "string", "enum": kinds}, "description": "Default: all but shared. shared (package caches, simulators, emulators) only works when the user turned it on in the settings."},
                "old_days": {"type": "number", "description": "`suggested` marks what nobody used for this long. Default: the user's setting (30 unless changed)."},
                "idle_days": {"type": "number", "description": "Anything touched more recently is in use and can't go. Default: the user's setting (1 unless changed). Less than that needs `paths`, and counts only for the worktrees you name there and what's built in them: for what you made yourself and are done with."},
                "limit": {"type": "integer", "minimum": 1, "description": "How many to list. Default 50."}
            }},
            "annotations": {"readOnlyHint": true}
        },
        {
            "name": "trash",
            "description": "Move things to the Trash, by the ids `find` gave. Only what can_go. Each is checked again first. `undo` puts them back.",
            "inputSchema": {"type": "object", "properties": {
                "ids": {"type": "array", "items": {"type": "string"}}
            }, "required": ["ids"]},
            "annotations": {"readOnlyHint": false, "destructiveHint": true}
        },
        {
            "name": "undo",
            "description": "Put back what was moved to the Trash: the last batch, or one from `history`.",
            "inputSchema": {"type": "object", "properties": {
                "batch": {"type": "integer", "description": "Its number in the history. Default: the last one still in the Trash."}
            }},
            "annotations": {"readOnlyHint": false, "destructiveHint": false}
        },
        {
            "name": "history",
            "description": "What was moved to the Trash, the latest first, and whether it's still there.",
            "inputSchema": {"type": "object", "properties": {}},
            "annotations": {"readOnlyHint": true}
        }
    ])
}

/// An argument the tool doesn't have: a misspelt `idle_day` must not go by unseen.
fn unknown(tool: &str, args: &Value) -> Option<String> {
    let tools = tools();
    let tool = tools.as_array()?.iter().find(|t| t["name"] == tool)?;
    let has = &tool["inputSchema"]["properties"];
    args.as_object()?
        .keys()
        .find(|k| has.get(k.as_str()).is_none())
        .cloned()
}

/// The checkout a path is in.
fn checkout(p: &Path) -> Option<&Path> {
    p.ancestors().find(|a| a.join(".git").exists())
}

/// Whether it's in a repository, and not one the whole home folder is.
fn in_a_repo(p: &Path) -> bool {
    let p = git::canon(p);
    let home = worktrash::home().map(|h| git::canon(&h));
    !home.is_some_and(|h| h.starts_with(&p))
        && p.ancestors()
            .take_while(|a| !worktrash::home().is_some_and(|h| git::canon(&h).starts_with(a)))
            .any(|a| a.join(".git").exists())
}

/// A list of strings among the arguments. None: it isn't there.
fn strings(a: &Value, key: &str) -> Result<Option<Vec<String>>, String> {
    if a[key].is_null() {
        return Ok(None);
    }
    a[key]
        .as_array()
        .and_then(|v| v.iter().map(|s| s.as_str().map(String::from)).collect())
        .map(Some)
        .ok_or_else(|| format!("{key} must be a list of strings"))
}

fn days(a: &Value, key: &str) -> Result<Option<i64>, String> {
    if a[key].is_null() {
        return Ok(None);
    }
    a[key]
        .as_f64()
        .filter(|d| *d >= 0.0)
        .map(|d| Some(days_ms(d)))
        .ok_or_else(|| format!("{key} must be a number of days"))
}

fn find(a: &Value, known: &mut Known) -> Result<Value, String> {
    let c = config::load()?;
    let paths = strings(a, "paths")?;
    let roots = if paths.is_some() {
        Vec::new()
    } else {
        c.roots()?
    };
    let mut o = Options::new(&c, roots);
    if let Some(paths) = paths {
        o.roots = paths.iter().map(|p| git::canon(&config::full(p))).collect();
        if let Some(p) = o.roots.iter().find(|p| !p.is_absolute() || !p.is_dir()) {
            return Err(format!("not a whole path to a folder: {}", p.display()));
        }
    }
    if let Some(kinds) = strings(a, "kinds")? {
        o.kinds = kinds
            .iter()
            .map(|k| Kind::from_id(k).ok_or_else(|| format!("no such kind: {k}")))
            .collect::<Result<_, _>>()?;
        if o.kinds.contains(&Kind::Shared) && !c.shared {
            return Err("shared is off in the user's settings: `shared = yes` turns it on".into());
        }
    }
    o.old_ms = days(a, "old_days")?.unwrap_or(o.old_ms);
    if let Some(idle) = days(a, "idle_days")? {
        if idle < o.idle_ms && (a["paths"].is_null() || !o.roots.iter().all(|p| in_a_repo(p))) {
            return Err(format!(
                "idle_days under the user's own ({}) needs `paths` in the repository you work in",
                c.idle_days
            ));
        }
        o.idle_ms = idle;
    }
    let theirs = days_ms(c.idle_days);
    let limit = match a["limit"].as_u64() {
        None if a["limit"].is_null() => 50,
        Some(n) if n > 0 => usize::try_from(n).unwrap_or(usize::MAX),
        _ => return Err("limit must be a whole number from 1".into()),
    };
    let mut r = sweep::sweep(&o, &|_| {});
    let now = now_ms();
    // Git lists every worktree of a repository, and another agent may just have made one.
    let named: Vec<(&PathBuf, Option<&Path>)> = o.roots.iter().map(|p| (p, checkout(p))).collect();
    for i in &mut r.items {
        let own = named.iter().any(|(root, tree)| {
            checkout(&i.path) == *tree && (i.kind == Kind::Worktree || i.path.starts_with(root))
        });
        if !own && i.can == Can::Go && !i.unused_for(now, theirs) {
            i.can = Can::InUse;
            i.why = "in use".into();
        }
    }
    let items: Vec<&Item> = r.items.iter().filter(|i| i.bytes > 0).collect();
    let free = sweep::without_covered(
        items
            .iter()
            .filter(|i| may(i).is_ok())
            .map(|i| (*i).clone())
            .collect(),
    );
    let rows: Vec<Value> = items
        .iter()
        .take(limit)
        .map(|i| {
            json!({
                "id": i.key(),
                "path": i.path.display().to_string(),
                "kind": i.kind.id(),
                "project": i.name,
                "tech": i.tech,
                "bytes": i.bytes,
                "size": size::human(i.bytes),
                "unused_days": (now - i.used_ms) / DAY_MS,
                "can_go": may(i).is_ok(),
                "why_not": may(i).err(),
                "suggested": may(i).is_ok() && i.suggested(now, o.old_ms),
                "comes_back": i.returns(),
            })
        })
        .collect();
    let bytes: u64 = free.iter().map(|i| i.bytes).sum();
    let answer = json!({
        "found": items.len(),
        "listed": rows.len(),
        "can_go": free.len(),
        "can_go_size": size::human(bytes),
        "items": rows,
    });
    for i in items {
        let idle = if i.unused_for(now, theirs) {
            o.idle_ms.max(theirs)
        } else {
            o.idle_ms
        };
        known.insert(i.key(), (i.clone(), idle));
    }
    Ok(answer)
}

/// Whether an agent may move it.
fn may(i: &Item) -> Result<(), String> {
    match i.can() {
        _ if i.is_final() => Err("it can't be put back: a person has to delete it".into()),
        Can::Go => Ok(()),
        Can::InUse => Err("in use".into()),
        Can::Ask => Err(format!("a person has to pick it: {}", i.why())),
        Can::Stay => Err(i.why().into()),
    }
}

fn trash(a: &Value, known: &mut Known) -> Result<Value, String> {
    let ids = strings(a, "ids")?.ok_or("ids is missing")?;
    if let Some(id) = ids.iter().find(|id| !known.contains_key(*id)) {
        return Err(format!("not from `find`, so nothing was moved: {id}"));
    }
    let picked = ids.iter().filter_map(|id| known.get(id).cloned());
    let (picked, idle): (Vec<Item>, Vec<i64>) = picked.unzip();
    let idle: HashMap<String, i64> = picked.iter().map(Item::key).zip(idle).collect();
    let batch = history::new_batch();
    let (mut moved, mut kept, mut bytes) = (Vec::new(), Vec::new(), 0);
    for i in sweep::without_covered(picked) {
        let id = i.key();
        match may(&i).and_then(|()| sweep::remove(&i, How::Trash, idle[&id], batch)) {
            Ok(_) => {
                sweep::forget(&i);
                bytes += i.bytes;
                known.remove(&id);
                moved.push(id);
            }
            Err(why) => kept.push(json!({"id": id, "why": why})),
        }
    }
    if moved.is_empty() {
        return Err(json!({"moved": moved, "not_moved": kept}).to_string());
    }
    Ok(json!({
        "moved": moved,
        "size": size::human(bytes),
        "not_moved": kept,
        "note": "In the Trash: the space is free once it's emptied. `undo` puts it back.",
    }))
}

fn undo(a: &Value) -> Result<Value, String> {
    let b = match a["batch"].as_u64() {
        None if a["batch"].is_null() => history::last().ok_or("nothing to undo")?,
        n => history::batches()?
            .into_iter()
            .find(|b| n.is_some_and(|n| n == b.n as u64))
            .ok_or("no such batch in the history")?,
    };
    let rows: Vec<Value> = b
        .moved
        .iter()
        .map(|m| {
            let r = history::put_back(m);
            json!({
                "path": m.trashed.from.display().to_string(),
                "kind": m.kind,
                "back": r.is_ok(),
                "note": r.unwrap_or_else(Some),
            })
        })
        .collect();
    let none = rows.iter().all(|r| r["back"] == false);
    let answer = json!({"batch": b.n, "items": rows});
    if none {
        return Err(answer.to_string());
    }
    Ok(answer)
}

/// A batch of the history, as JSON.
pub fn batch(b: &Batch) -> Value {
    let items: Vec<Value> = b
        .moved
        .iter()
        .map(|m| {
            json!({
                "path": m.trashed.from.display().to_string(),
                "project": m.name,
                "kind": m.kind,
                "bytes": m.bytes,
                "in_trash": match m.there() {
                    There::Yes => json!(true),
                    There::No => json!(false),
                    There::Unknown => Value::Null,
                },
            })
        })
        .collect();
    json!({"batch": b.n, "at_ms": b.id, "items": items})
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(line: &Value) -> Option<Value> {
        answer(&line.to_string(), &mut Known::new())
    }

    #[test]
    fn it_speaks_the_protocol() {
        let hi = ask(
            &json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}),
        );
        let hi = hi.expect("answers");
        assert_eq!(hi["result"]["protocolVersion"], "2025-06-18");
        assert_eq!(
            ask(&json!({"jsonrpc":"2.0","method":"notifications/initialized"})),
            None
        );
        let no = ask(&json!({"jsonrpc":"2.0","id":2,"method":"resources/list"})).expect("answers");
        assert_eq!(no["error"]["code"], -32601);
        let bad = answer("{", &mut Known::new()).expect("answers");
        assert_eq!(bad["error"]["code"], -32700);
    }

    #[test]
    fn it_moves_nothing_it_did_not_find() {
        let r = ask(
            &json!({"id":1,"method":"tools/call","params":{"name":"trash","arguments":{"ids":["/etc"]}}}),
        );
        let r = r.expect("answers");
        assert_eq!(r["result"]["isError"], true);
    }
}
