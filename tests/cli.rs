//! End to end: real git repos in a temp folder, the real binary, every state the policy knows.

use std::path::{Path, PathBuf};
use std::process::Command;

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        // Its housekeeping goes on after a commit, and its lock file comes and goes under the tests.
        .args(["-c", "maintenance.auto=false", "-c", "gc.auto=0"])
        .args(args)
        .current_dir(dir)
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@t")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@t")
        .output()
        .expect("git runs");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("worktrash-test-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).expect("temp dir");
    let c = std::fs::canonicalize(&d).expect("canon");
    // git can't use Windows' verbatim `\\?\C:\…` form
    let s = c.to_string_lossy();
    s.strip_prefix(r"\\?\")
        .map_or_else(|| c.clone(), PathBuf::from)
}

fn commit(dir: &Path, file: &str, text: &str) {
    std::fs::write(dir.join(file), text).expect("write");
    git(dir, &["add", file]);
    git(dir, &["commit", "-qm", file]);
}

/// Makes a folder look untouched for `days`: the folder and its git dir files.
fn age(path: &Path, days: u64) {
    let t = std::time::SystemTime::now() - std::time::Duration::from_secs(days * 86_400);
    let mut files = vec![path.to_path_buf()];
    let dotgit = std::fs::read_to_string(path.join(".git")).expect(".git file");
    let gd = PathBuf::from(dotgit.trim().trim_start_matches("gitdir:").trim());
    for f in ["index", "HEAD", "logs/HEAD"] {
        files.push(gd.join(f));
    }
    for f in files {
        let file = open_for_times(&f).unwrap_or_else(|e| panic!("open {}: {e}", f.display()));
        file.set_modified(t)
            .unwrap_or_else(|e| panic!("set mtime {}: {e}", f.display()));
    }
}

/// A handle that may change a file's or a folder's times.
#[cfg(not(windows))]
fn open_for_times(p: &Path) -> std::io::Result<std::fs::File> {
    std::fs::File::options()
        .write(true)
        .open(p)
        .or_else(|_| std::fs::File::open(p))
}

/// Windows opens a folder only with `FILE_FLAG_BACKUP_SEMANTICS`, and needs write access to set times.
#[cfg(windows)]
fn open_for_times(p: &Path) -> std::io::Result<std::fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    const FILE_WRITE_ATTRIBUTES: u32 = 0x0100;
    std::fs::File::options()
        .access_mode(FILE_WRITE_ATTRIBUTES)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(p)
}

/// The Trash these tests use: never the real one.
fn bin_of(root: &Path) -> PathBuf {
    root.with_extension("trash")
}

fn worktrash(root: &Path, extra: &[&str]) -> (String, bool) {
    let out = Command::new(env!("CARGO_BIN_EXE_worktrash"))
        .arg(root)
        .args(extra)
        .env("WORKTRASH_TRASH_DIR", bin_of(root))
        .env("WORKTRASH_CONFIG_DIR", root.with_extension("config"))
        .output()
        .expect("runs");
    (
        String::from_utf8_lossy(&out.stdout).to_string(),
        out.status.success(),
    )
}

#[test]
#[allow(
    clippy::too_many_lines,
    reason = "one scenario with every state side by side"
)]
fn clean_removes_only_what_holds_nothing_and_keeps_every_branch() {
    let root = tmp("e2e");
    let repo = root.join("app");
    std::fs::create_dir_all(&repo).expect("repo dir");
    git(&repo, &["init", "-q", "-b", "main"]);
    commit(&repo, "a.txt", "a");
    let wts = root.join("wts");

    // merged: a fast-forwarded branch
    git(
        &repo,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "merged",
            wts.join("merged").to_str().expect("p"),
        ],
    );
    commit(&wts.join("merged"), "m.txt", "m");
    // ignored build output counts toward the size but isn't work
    commit(&wts.join("merged"), ".gitignore", "node_modules/\n");
    std::fs::create_dir_all(wts.join("merged").join("node_modules")).expect("nm");
    std::fs::write(
        wts.join("merged").join("node_modules").join("big.bin"),
        vec![7u8; 200_000],
    )
    .expect("big");
    git(&repo, &["merge", "-q", "--ff-only", "merged"]);
    // squashed: its diff landed on main as one new commit
    git(
        &repo,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "squashed",
            wts.join("squashed").to_str().expect("p"),
        ],
    );
    commit(&wts.join("squashed"), "s1.txt", "1");
    commit(&wts.join("squashed"), "s2.txt", "2");
    git(&repo, &["merge", "-q", "--squash", "squashed"]);
    git(&repo, &["commit", "-qm", "squash"]);
    // unmerged but clean: its commits are on its branch, so the folder may go
    git(
        &repo,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "unmerged",
            wts.join("unmerged").to_str().expect("p"),
        ],
    );
    commit(&wts.join("unmerged"), "u.txt", "u");
    // dirty: an untracked file only it holds
    git(
        &repo,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "dirty",
            wts.join("dirty").to_str().expect("p"),
        ],
    );
    std::fs::write(wts.join("dirty").join("notes.md"), "mine").expect("write");
    // detached with a commit no ref holds
    git(
        &repo,
        &[
            "worktree",
            "add",
            "-q",
            "--detach",
            wts.join("detached").to_str().expect("p"),
        ],
    );
    commit(&wts.join("detached"), "d.txt", "d");
    // in use: clean but touched just now
    git(
        &repo,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "busy",
            wts.join("busy").to_str().expect("p"),
        ],
    );
    // gone: the folder was deleted by hand
    git(
        &repo,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "gone",
            wts.join("gone").to_str().expect("p"),
        ],
    );
    std::fs::remove_dir_all(wts.join("gone")).expect("rm");
    for name in ["merged", "squashed", "unmerged", "dirty", "detached"] {
        age(&wts.join(name), 3);
    }

    let (list, ok) = worktrash(&root, &["--all"]);
    assert!(ok, "{list}");
    assert!(list.contains("1 uncommitted file"), "{list}");
    assert!(list.contains("commits off its branch"), "{list}");
    assert!(list.contains("in use"), "{list}");
    assert!(list.contains("1 worktree already gone"), "{list}");
    let line = |name: &str| {
        list.lines()
            .find(|l| l.ends_with(&format!("/{name}")) || l.ends_with(&format!("\\{name}")))
            .unwrap_or_default()
            .to_string()
    };
    assert!(
        line("merged").contains("will go") && line("merged").contains("merged"),
        "{list}"
    );
    assert!(
        line("squashed").contains("will go") && line("squashed").contains("merged"),
        "squash merge seen: {list}"
    );
    assert!(
        line("unmerged").contains("will go") && line("unmerged").contains("clean"),
        "{list}"
    );
    assert!(!line("dirty").contains("will go"), "{list}");
    assert!(!line("detached").contains("will go"), "{list}");
    assert!(!line("busy").contains("will go"), "{list}");
    assert!(list.contains("can go: 3 folders"), "{list}");

    let (json, ok) = worktrash(&root, &["--json"]);
    assert!(
        ok && json.starts_with("{\"worktrees\":[") && json.contains("\"can_go\":true"),
        "{json}"
    );

    let (out, ok) = worktrash(&root, &["--clean", "--yes", "--delete", "--branches"]);
    assert!(ok, "{out}");
    assert!(out.contains("deleted 3 folders"), "{out}");
    assert!(out.contains("1 stale entry pruned"), "{out}");
    assert!(
        !wts.join("merged").exists()
            && !wts.join("squashed").exists()
            && !wts.join("unmerged").exists()
    );
    for keep in ["dirty", "detached", "busy"] {
        assert!(wts.join(keep).exists(), "{keep} stays");
    }
    let branches = git(&repo, &["branch", "--format=%(refname:short)"]);
    assert!(
        !branches.lines().any(|b| b == "merged"),
        "a branch main fully has goes with --branches: {branches}"
    );
    assert!(
        branches.lines().any(|b| b == "squashed"),
        "a squashed branch stays (its commits aren't on main): {branches}"
    );
    assert!(
        branches.lines().any(|b| b == "unmerged"),
        "an unmerged branch always stays: {branches}"
    );
    let listed = git(&repo, &["worktree", "list", "--porcelain"]);
    assert!(!listed.contains("/gone"), "pruned: {listed}");

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn without_yes_and_no_terminal_it_refuses_to_remove() {
    let root = tmp("noyes");
    let repo = root.join("app");
    std::fs::create_dir_all(&repo).expect("repo dir");
    git(&repo, &["init", "-q", "-b", "main"]);
    commit(&repo, "a.txt", "a");
    let wt = root.join("w");
    git(
        &repo,
        &["worktree", "add", "-q", "-b", "x", wt.to_str().expect("p")],
    );
    age(&wt, 3);
    let out = Command::new(env!("CARGO_BIN_EXE_worktrash"))
        .arg(&root)
        .arg("--clean")
        .env("WORKTRASH_CONFIG_DIR", root.with_extension("config"))
        .stdin(std::process::Stdio::null())
        .output()
        .expect("runs");
    assert!(!out.status.success());
    assert!(wt.exists(), "nothing removed without --yes");
    let _ = std::fs::remove_dir_all(&root);
}

/// Writes a file of `kb` kilobytes, its folders too.
fn put(path: &Path, kb: usize) {
    std::fs::create_dir_all(path.parent().expect("parent")).expect("dirs");
    std::fs::write(path, vec![7u8; kb * 1024]).expect("write");
}

/// Backdates everything under `dir`.
fn age_all(dir: &Path, days: u64) {
    let t = std::time::SystemTime::now() - std::time::Duration::from_secs(days * 86_400);
    for e in std::fs::read_dir(dir).expect("dir").flatten() {
        if e.file_type().expect("type").is_dir() {
            age_all(&e.path(), days);
        } else {
            let f = open_for_times(&e.path())
                .unwrap_or_else(|err| panic!("open {}: {err}", e.path().display()));
            f.set_modified(t).expect("mtime");
        }
    }
    open_for_times(dir)
        .expect("open")
        .set_modified(t)
        .expect("mtime");
}

/// A home with one of each: things to find, and look-alikes that must never be listed.
fn projects(name: &str) -> PathBuf {
    let root = tmp(name);
    put(&root.join("shop/package.json"), 1);
    put(&root.join("shop/node_modules/react/index.js"), 3000);
    put(
        &root.join("shop/node_modules/react/node_modules/x/i.js"),
        10,
    );
    put(&root.join("engine/Cargo.toml"), 1);
    put(&root.join("engine/target/debug/engine"), 5000);
    put(&root.join("ml/env-3.12/pyvenv.cfg"), 1);
    put(&root.join("ml/env-3.12/lib/torch.so"), 2000);
    put(&root.join("shared-build/.rustc_info.json"), 1);
    put(&root.join("shared-build/release/app"), 2000);
    // look-alikes
    put(&root.join("photos/target/paris.jpg"), 4000);
    put(&root.join("notes/node_modules/readme.txt"), 4000);
    put(&root.join("venv-project/pyvenv.cfg"), 1);
    put(&root.join("venv-project/thesis.py"), 4000);
    put(&root.join("loose/package.json"), 1);
    put(&root.join("loose/dist/only-copy.zip"), 4000);
    put(&root.join("Tool.app/package.json"), 1);
    put(&root.join("Tool.app/node_modules/a.js"), 4000);
    // in git: one ignored `dist`, one checked-in `vendor` and `node_modules`
    let site = root.join("site");
    std::fs::create_dir_all(&site).expect("dir");
    git(&site, &["init", "-q", "-b", "main"]);
    put(&site.join("package.json"), 1);
    put(&site.join("tool/package.json"), 1);
    put(&site.join("tool/node_modules/kept.js"), 4000);
    put(&site.join(".gitignore"), 0);
    std::fs::write(site.join(".gitignore"), "dist\n").expect("write");
    git(&site, &["add", "-A"]);
    git(&site, &["commit", "-qm", "all"]);
    put(&site.join("dist/app.js"), 2000);
    age_all(&root, 60);
    root
}

fn listed(root: &Path, json: &str, rel: &str) -> bool {
    let path = rel.split('/').fold(root.to_path_buf(), |p, s| p.join(s));
    let path = path.display().to_string().replace('\\', "\\\\");
    json.contains(&format!("\"path\":\"{path}\""))
}

#[test]
fn it_finds_what_can_be_made_again_and_nothing_that_only_looks_like_it() {
    let root = projects("folders");
    let (json, ok) = worktrash(&root, &["--json"]);
    assert!(ok, "{json}");
    for yes in [
        "shop/node_modules",
        "engine/target",
        "ml/env-3.12",
        "shared-build",
        "site/dist",
    ] {
        assert!(listed(&root, &json, yes), "{yes} is missing: {json}");
    }
    for no in [
        "shop/node_modules/react/node_modules",
        "photos/target",
        "notes/node_modules",
        "venv-project",
        "loose/dist",
        "Tool.app/node_modules",
        "site/tool/node_modules",
    ] {
        assert!(!listed(&root, &json, no), "{no} must not be listed: {json}");
    }
    let (json, _) = worktrash(&root, &["--json", "--only", "deps"]);
    assert!(listed(&root, &json, "shop/node_modules") && !listed(&root, &json, "engine/target"));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn clean_moves_the_old_ones_to_the_trash_and_leaves_the_rest() {
    let root = projects("trash");
    // worked on today: its folders are recent, whatever their own dates
    put(&root.join("shop/package.json"), 1);
    let (list, _) = worktrash(&root, &["--list"]);
    assert!(
        list.contains("can go: 4 folders") && list.contains("1 more used in the last 30 days"),
        "{list}"
    );
    let (out, ok) = worktrash(&root, &["--clean", "--yes"]);
    assert!(ok && out.contains("moved 4 folders"), "{out}");
    assert!(root.join("shop/node_modules").exists(), "recent: stays");
    assert!(!root.join("engine/target").exists());
    assert!(root.join("engine/Cargo.toml").exists());
    let bin = bin_of(&root);
    assert!(
        bin.join("target/debug/engine").exists(),
        "whole, in the Trash"
    );
    assert!(root.join("photos/target/paris.jpg").exists());
    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&bin);
}

#[cfg(unix)]
#[test]
fn a_link_is_not_the_folder_it_points_to() {
    let root = tmp("links");
    put(&root.join("real/big.bin"), 4000);
    put(&root.join("app/package.json"), 1);
    std::os::unix::fs::symlink(root.join("real"), root.join("app/node_modules")).expect("link");
    age_all(&root.join("real"), 60);
    let (json, _) = worktrash(&root, &["--json"]);
    assert!(json.contains("\"folders\":[]"), "{json}");
    let _ = std::fs::remove_dir_all(&root);
}
