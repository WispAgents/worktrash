//! What was moved to the Trash, written down as it happens, so it can come back after the window or the
//! terminal is long closed.

use std::io::{Read as _, Seek as _, SeekFrom, Write as _};
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::trash::{self, Shape, There, Trashed, Tree};
use crate::{config, git, now_ms};

/// One thing that was moved.
#[derive(Debug, Clone)]
pub struct Moved {
    pub name: String,
    pub kind: String,
    pub bytes: u64,
    pub trashed: Trashed,
    /// It went back and was moved again: the later batch has it now.
    pub later: bool,
}

impl Moved {
    pub fn there(&self) -> There {
        if self.later {
            There::No
        } else {
            self.trashed.there()
        }
    }

    /// `~/code/app/target (old parts)`, given the home folder.
    pub fn place(&self, home: &str) -> String {
        let p = crate::tilde(&self.trashed.from, home);
        if self.trashed.shape == Shape::Build {
            format!("{p} (old parts)")
        } else {
            p
        }
    }
}

/// What one `enter`, click or run moved.
#[derive(Debug, Clone)]
pub struct Batch {
    /// Its number, the same for ever: 1 is the first.
    pub n: usize,
    /// When, which also tells batches apart.
    pub id: i64,
    pub moved: Vec<Moved>,
}

impl Batch {
    /// What of it is still in the Trash, or may be.
    pub fn left(&self) -> Vec<&Moved> {
        self.moved
            .iter()
            .filter(|m| m.there() != There::No)
            .collect()
    }

    /// Whether we can put something of it back ourselves.
    pub fn returns(&self) -> bool {
        self.moved
            .iter()
            .any(|m| m.trashed.at.is_some() && m.there() != There::No)
    }
}

fn file() -> Result<PathBuf, String> {
    Ok(config::dir()?.join("history.jsonl"))
}

fn records() -> Result<PathBuf, String> {
    Ok(config::dir()?.join("worktrees"))
}

pub fn new_batch() -> i64 {
    now_ms()
}

pub fn write(batch: i64, m: &Moved) -> Result<(), String> {
    let t = &m.trashed;
    let mut line = json!({
        "batch": batch,
        "name": m.name,
        "kind": m.kind,
        "bytes": m.bytes,
        "from": path(&t.from)?,
        "at": t.at.as_deref().map(path).transpose()?,
        "shape": match t.shape { Shape::Whole => "whole", Shape::Build => "build", Shape::Set => "set" },
        "mark": t.mark.map(|(a, b)| [a, b]),
        "tree": t.tree.as_ref().map(|r| Ok::<_, String>(json!({
            "common": path(&r.common)?,
            "head": r.head,
            "branch": r.branch,
            "record": path(&r.record)?,
        }))).transpose()?,
    })
    .to_string();
    line.push('\n');
    let f = file()?;
    let say = |e: std::io::Error| format!("can't write {}: {e}", f.display());
    std::fs::create_dir_all(config::dir()?).map_err(say)?;
    let mut o = std::fs::File::options()
        .create(true)
        .read(true)
        .append(true)
        .open(&f)
        .map_err(say)?;
    // A line cut short by a full disk must not swallow this one.
    let mut end = *b"\n";
    if o.metadata().map_err(say)?.len() > 0 {
        o.seek(SeekFrom::End(-1)).map_err(say)?;
        o.read_exact(&mut end).map_err(say)?;
    }
    if end != *b"\n" {
        line.insert(0, '\n');
    }
    // One write per line, so two worktrashes at once don't mix theirs.
    o.write_all(line.as_bytes()).map_err(say)
}

fn path(p: &Path) -> Result<&str, String> {
    p.to_str()
        .ok_or_else(|| "its name can't be written down".into())
}

fn read_line(l: &str) -> Option<(i64, Moved)> {
    let v: Value = serde_json::from_str(l).ok()?;
    let s = |v: &Value, k: &str| v.get(k)?.as_str().map(String::from);
    let tree = v.get("tree").filter(|t| !t.is_null()).and_then(|t| {
        Some(Tree {
            common: s(t, "common")?.into(),
            head: s(t, "head")?,
            branch: s(t, "branch"),
            record: s(t, "record")?.into(),
        })
    });
    let mark = v.get("mark").and_then(|m| {
        let n = |i: usize| m.get(i)?.as_u64();
        Some((n(0)?, n(1)?))
    });
    Some((
        v.get("batch")?.as_i64()?,
        Moved {
            name: s(&v, "name")?,
            kind: s(&v, "kind")?,
            bytes: v.get("bytes")?.as_u64()?,
            trashed: Trashed {
                from: s(&v, "from")?.into(),
                at: s(&v, "at").map(PathBuf::from),
                shape: match s(&v, "shape")?.as_str() {
                    "whole" => Shape::Whole,
                    "build" => Shape::Build,
                    "set" => Shape::Set,
                    _ => return None,
                },
                mark,
                tree,
            },
            later: false,
        },
    ))
}

/// Everything ever moved, the first batch first.
pub fn batches() -> Result<Vec<Batch>, String> {
    let f = file()?;
    let text = match std::fs::read_to_string(&f) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(format!("can't read {}: {e}", f.display())),
    };
    let mut out: Vec<Batch> = Vec::new();
    let mut lines: Vec<(i64, Moved)> = text.lines().filter_map(read_line).collect();
    // The same folder in the same place, moved twice: only the last move says where it is.
    let mut seen = std::collections::HashSet::new();
    for (_, m) in lines.iter_mut().rev() {
        let t = &m.trashed;
        m.later = t.at.is_some() && t.mark.is_some() && !seen.insert((t.at.clone(), t.mark));
    }
    for (id, m) in lines {
        if let Some(b) = out.iter_mut().find(|b| b.id == id) {
            b.moved.push(m);
        } else {
            out.push(Batch {
                n: out.len() + 1,
                id,
                moved: vec![m],
            });
        }
    }
    Ok(out)
}

/// The last batch we can still put something of back.
pub fn last() -> Option<Batch> {
    batches().ok()?.into_iter().rev().find(Batch::returns)
}

/// Copies git's record of a worktree before it goes: `git worktree prune` throws it away, and without it
/// the folder is no checkout.
pub fn remember(path: &Path, common: &Path, branch: Option<&str>) -> Result<Tree, String> {
    let gitdir = git::worktree_gitdir(path).ok_or("git's record of it can't be found")?;
    let head = git::head(path).ok_or("git can't read it")?;
    let all = records()?;
    std::fs::create_dir_all(&all).map_err(|e| e.to_string())?;
    let name = gitdir
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let record = free(&all, &name)?;
    copy(&gitdir, &record).map_err(|e| {
        let _ = std::fs::remove_dir_all(&record);
        format!("can't save what undo needs: {e}")
    })?;
    Ok(Tree {
        common: common.to_path_buf(),
        head,
        branch: branch.map(String::from),
        record,
    })
}

/// Makes and returns the first free `name`, `name-2`, … in `dir`.
fn free(dir: &Path, name: &str) -> Result<PathBuf, String> {
    for n in 1..10_000 {
        let p = match n {
            1 => dir.join(name),
            n => dir.join(format!("{name}-{n}")),
        };
        match std::fs::create_dir(&p) {
            Ok(()) => return Ok(p),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.to_string()),
        }
    }
    Err("no free name".into())
}

/// Copies what's in `from` into the folder `to`.
fn copy(from: &Path, to: &Path) -> std::io::Result<()> {
    for e in std::fs::read_dir(from)? {
        let e = e?;
        let dest = to.join(e.file_name());
        let kind = e.file_type()?;
        if kind.is_dir() {
            std::fs::create_dir_all(&dest)?;
            copy(&e.path(), &dest)?;
        } else if kind.is_file() || kind.is_symlink() {
            std::fs::copy(e.path(), &dest)?;
        } // else a socket a running git left there
    }
    Ok(())
}

/// Puts one thing back. A worktree is a checkout again; Some says when it isn't on its branch.
pub fn put_back(m: &Moved) -> Result<Option<String>, String> {
    if m.later {
        return Err("it came back, and was moved again later".into());
    }
    put_back_one(&m.trashed)
}

/// Puts back what this program moved itself just now.
pub fn put_back_one(t: &Trashed) -> Result<Option<String>, String> {
    let Some(tree) = &t.tree else {
        return trash::put_back(t).map(|()| None);
    };
    if !git::has_commit(&tree.common, &tree.head) {
        return Err("its repository, or the commit it was on, is gone".into());
    }
    trash::put_back(t)?;
    let r = attach(&t.from, tree);
    if r.is_ok() {
        forget_record(tree);
    }
    r.map_err(|e| format!("the folder is back, but not as a git worktree: {e}"))
}

/// Gives a folder that's back its record in the repository, unless that was never pruned.
fn attach(path: &Path, tree: &Tree) -> Result<Option<String>, String> {
    let dotgit = path.join(".git");
    let known = git::worktree_gitdir(path).is_some_and(|g| {
        // Either way round may be relative (`worktree.useRelativePaths`).
        std::fs::read_to_string(g.join("gitdir"))
            .is_ok_and(|to| git::canon(&g.join(to.trim())) == git::canon(&dotgit))
    });
    if known {
        return Ok(None);
    }
    let say = |e: std::io::Error| e.to_string();
    // Asked before our record is in: it says it's on the branch itself.
    let on_branch = match &tree.branch {
        Some(b) => git::free_at(&tree.common, b, &tree.head),
        None => true,
    };
    let all = tree.common.join("worktrees");
    std::fs::create_dir_all(&all).map_err(say)?;
    // Under its old name, which its `.git` still says: scripts and `git worktree` use it.
    let was = git::dirs_from_dotgit_file(&dotgit).map(|(d, _)| d);
    let name = was
        .as_deref()
        .unwrap_or(path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let gitdir = free(&all, &name)?;
    copy(&tree.record, &gitdir)
        .and_then(|()| std::fs::write(gitdir.join("gitdir"), format!("{}\n", dotgit.display())))
        .and_then(|()| std::fs::write(gitdir.join("commondir"), "../..\n"))
        .and_then(|()| {
            if on_branch {
                return Ok(());
            }
            std::fs::write(gitdir.join("HEAD"), format!("{}\n", tree.head))
        })
        .and_then(|()| std::fs::write(&dotgit, format!("gitdir: {}\n", gitdir.display())))
        .map_err(say)?;
    let branch = tree.branch.as_deref().filter(|_| !on_branch);
    Ok(branch.map(|b| {
        let short = &tree.head[..tree.head.len().min(9)];
        format!("on commit {short}, not on {b}: that branch moved on, is gone, or is checked out elsewhere")
    }))
}

fn forget_record(tree: &Tree) {
    // Only ever inside our own folder, whatever the history says.
    if tree.record.file_name().is_some()
        && records().is_ok_and(|r| tree.record.parent() == Some(r.as_path()))
    {
        let _ = std::fs::remove_dir_all(&tree.record);
    }
}

/// Drops the copies kept for worktrees that have left the Trash.
pub fn tidy() {
    for m in batches().unwrap_or_default().iter().flat_map(|b| &b.moved) {
        if let Some(tree) = &m.trashed.tree
            && tree.record.exists()
            && m.there() == There::No
        {
            forget_record(tree);
        }
    }
}
