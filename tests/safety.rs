//! What must never be lost, each found by a review that tried to lose it.
#![cfg(unix)]

mod common;

use std::path::Path;

use common::{Agent, Place, age, fill, git, worktree};
use serde_json::json;

fn add_worktree(repo: &Path, at: &Path, branch: &str) {
    let at = at.to_str().expect("path");
    git(repo, &["worktree", "add", "-q", "-b", branch, at]);
}

fn write(p: &Path, text: &str) {
    std::fs::create_dir_all(p.parent().expect("parent")).expect("dirs");
    std::fs::write(p, text).expect("write");
}

/// Commits what's there.
fn commit(dir: &Path) {
    git(dir, &["add", "."]);
    git(dir, &["commit", "-qm", "more"]);
}

#[test]
fn a_worktree_with_another_worktree_in_an_ignored_folder_stays() {
    let p = Place::new("nested");
    let (repo, wt) = worktree(&p);
    write(&repo.join(".git/info/exclude"), ".claude/\n");
    let inner = wt.join(".claude/worktrees/b");
    add_worktree(&repo, &inner, "b");
    write(&inner.join("work.txt"), "hours of work");
    age(&p.code(), 3);
    assert!(
        p.ok(&["--list", "--all"])
            .contains("another worktree is in it")
    );
    for how in [&["--clean", "--yes"][..], &["--clean", "--yes", "--delete"]] {
        p.ok(how);
        assert!(inner.join("work.txt").exists());
    }
}

#[test]
fn a_build_folder_that_is_or_holds_a_checkout_stays() {
    let p = Place::new("checkouts");
    let site = p.code().join("site");
    std::fs::create_dir_all(&site).expect("dirs");
    git(&site, &["init", "-q", "-b", "main"]);
    write(&site.join("package.json"), "{}");
    write(&site.join(".gitignore"), "dist/\nnode_modules/\n");
    commit(&site);
    // `dist` is where the pages branch is checked out; a clone with a commit nobody has is in
    // `node_modules`.
    add_worktree(&site, &site.join("dist"), "pages");
    fill(&site.join("dist"));
    let linked = site.join("node_modules/linked");
    fill(&linked);
    git(&linked, &["init", "-q", "-b", "main"]);
    commit(&linked);
    age(&p.code(), 40);
    p.ok(&["--clean", "--yes"]);
    assert!(site.join("dist/a.js").exists() && linked.join("a.js").exists());
    assert!(
        p.ok(&["--list", "--all"])
            .contains("a repository with work is in it")
    );
}

#[test]
fn a_clone_a_tool_made_goes_with_its_folder() {
    let p = Place::new("tool-clone");
    let from = p.root.join("from");
    std::fs::create_dir_all(&from).expect("dirs");
    git(&from, &["init", "-q", "-b", "main"]);
    write(&from.join("a.txt"), "a");
    commit(&from);
    let m = p.project("shop");
    let to = m.join("dep");
    let (from, to) = (from.to_str().expect("path"), to.to_str().expect("path"));
    git(&p.root, &["clone", "-q", from, to]);
    age(&p.code(), 40);
    p.ok(&["--clean", "--yes"]);
    assert!(!m.exists(), "all of the clone is where it came from");
}

#[test]
fn a_worktree_with_submodules_stays() {
    let p = Place::new("submodules");
    let (repo, wt) = worktree(&p);
    let lib = p.root.join("lib");
    std::fs::create_dir_all(&lib).expect("dirs");
    git(&lib, &["init", "-q", "-b", "main"]);
    write(&lib.join("a.txt"), "a");
    commit(&lib);
    let allow = ["-c", "protocol.file.allow=always", "submodule"];
    let lib = lib.to_str().expect("path");
    git(&repo, &[&allow[..], &["add", "-q", lib, "lib"]].concat());
    commit(&repo);
    git(&wt, &["merge", "-q", "main"]);
    git(&wt, &[&allow[..], &["update", "--init", "-q"]].concat());
    // A commit on a branch in there: `git status` outside says nothing of it.
    let sub = wt.join("lib");
    git(&sub, &["checkout", "-q", "-b", "mine"]);
    write(&sub.join("mine.txt"), "mine");
    commit(&sub);
    git(&sub, &["checkout", "-q", "--detach", "HEAD~1"]);
    age(&p.code(), 3);
    p.ok(&["--clean", "--yes"]);
    assert!(sub.join("a.txt").exists());
}

#[test]
fn git_forgets_only_the_worktree_that_went() {
    let p = Place::new("away");
    let (repo, wt) = worktree(&p);
    let (disk, away) = (p.root.join("disk"), p.root.join("away"));
    std::fs::create_dir_all(&disk).expect("dirs");
    add_worktree(&repo, &disk.join("b"), "b");
    age(&p.code(), 3);
    std::fs::rename(&disk, &away).expect("disconnected");
    p.ok(&["--clean", "--yes"]);
    assert!(!wt.exists());
    std::fs::rename(&away, &disk).expect("connected");
    git(&disk.join("b"), &["status"]);
    // One whose folder was deleted by hand, beside others that are there, is only a leftover.
    std::fs::remove_dir_all(disk.join("b")).expect("deleted");
    assert!(p.ok(&["--clean", "--yes"]).contains("1 record dropped"));
}

#[test]
fn the_callers_repository_is_not_ours() {
    let p = Place::new("hook");
    let (repo, _) = worktree(&p);
    let shop = p.code().join("shop");
    fill(&shop.join("node_modules"));
    write(&shop.join("package.json"), "{}");
    git(&shop, &["init", "-q", "-b", "main"]);
    git(&shop, &["add", "-f", "."]);
    git(&shop, &["commit", "-qm", "checked in"]);
    age(&p.code(), 40);
    let out = p
        .cmd(&["--clean", "--yes"])
        .env("GIT_DIR", repo.join(".git"))
        .env("GIT_WORK_TREE", &repo)
        .output();
    assert!(out.expect("runs").status.success());
    assert!(shop.join("node_modules/a.js").exists(), "git has it");
}

#[test]
fn keeping_goes_by_the_real_folder() {
    let p = Place::new("links");
    let (_, wt) = worktree(&p);
    std::fs::rename(p.code(), p.root.join("disk")).expect("moved");
    std::os::unix::fs::symlink(p.root.join("disk"), p.code()).expect("link");
    p.ok(&["keep", wt.to_str().expect("path")]);
    age(&wt, 3);
    p.ok(&["--clean", "--yes", p.code().to_str().expect("path")]);
    assert!(wt.join("a.txt").exists());
}

#[test]
fn keeps_at_the_same_time_are_all_kept() {
    let p = Place::new("at-once");
    let all: Vec<_> = (0..8).map(|n| p.code().join(format!("k{n}"))).collect();
    let mut runs = Vec::new();
    for d in &all {
        std::fs::create_dir_all(d).expect("dirs");
        let mut c = p.cmd(&["keep", d.to_str().expect("path")]);
        runs.push(c.stdout(std::process::Stdio::null()).spawn().expect("runs"));
    }
    for mut r in runs {
        assert!(r.wait().expect("ends").success());
    }
    assert_eq!(p.ok(&["keep"]).lines().count(), 8);
}

#[test]
fn a_path_the_settings_cannot_hold_is_refused() {
    let p = Place::new("spelling");
    for name in ["a #1", "shop "] {
        let d = p.code().join(name);
        std::fs::create_dir_all(&d).expect("dirs");
        assert!(!p.run(&["keep", d.to_str().expect("path")]).1, "{name}");
    }
    let m = p.project("shop");
    let shop = p.code().join("shop");
    let conf = p.root.join("config/config");
    write(&conf, &format!("keep = {} # mine\n", shop.display()));
    let (said, ok) = p.run(&["--clean", "--yes"]);
    assert!(
        !ok && said.contains("line of its own") && m.exists(),
        "{said}"
    );
    let (said, _) = p.run(&["config"]);
    assert!(said.contains("config/config"), "it says where: {said}");
    assert!(p.ok(&["--help"]).contains("USAGE"));
    write(&conf, &format!("keep = {}/shpo\n", p.code().display()));
    assert!(p.ok(&["--list"]).contains("nothing is there"));
}

#[test]
fn what_undo_needs_outlives_a_disk_that_is_away() {
    let p = Place::new("trash-away");
    let (_, wt) = worktree(&p);
    p.ok(&["--clean", "--yes"]);
    let (trash, away) = (p.root.join("trash"), p.root.join("away"));
    std::fs::rename(&trash, &away).expect("disconnected");
    p.ok(&["--list"]);
    assert!(p.run(&["undo"]).0.contains("isn't connected"));
    std::fs::rename(&away, &trash).expect("connected");
    p.ok(&["undo"]);
    git(&wt, &["status"]);
}

#[test]
fn an_agent_cannot_reach_past_the_settings() {
    let p = Place::new("agent-limits");
    let (repo, wt) = worktree(&p);
    let m = p.project("shop");
    age(&wt, 0);
    fill(&p.home().join(".npm/_cacache"));
    let mut a = Agent::new(&p);
    for args in [
        json!({"idle_days": 0}),
        json!({"idle_days": 0, "paths": [p.home()]}),
        json!({"idle_days": 0, "paths": [p.code()]}),
        json!({"kinds": ["shared"]}),
        json!({"limit": 0}),
        json!({"idle_day": 3}),
    ] {
        assert!(a.call("find", &args).is_err(), "{args}");
    }
    // Named, its own worktree goes; one somebody else just made doesn't.
    let other = p.code().join("other");
    add_worktree(&repo, &other, "other");
    let can = |v: serde_json::Value, p: &Path| {
        let items = v["items"].as_array().expect("items").clone();
        let of = items.iter().find(|i| i["path"] == json!(p));
        of.expect("listed")["can_go"] == true
    };
    let named = |a: &mut Agent, p: &Path| {
        a.call("find", &json!({"idle_days": 0, "paths": [p]}))
            .expect("found")
    };
    assert!(can(named(&mut a, &wt), &wt) && !can(named(&mut a, &wt), &other));
    assert!(!can(named(&mut a, &repo), &wt));
    let no = a.call("trash", &json!({"ids": [other]}));
    assert!(no.expect_err("stays").contains("in use"));

    // Kept, locked or used since it looked: it stays, and that's an error, not a success.
    let found = a.call("find", &json!({"idle_days": 0, "paths": [wt]}));
    assert!(can(found.expect("found"), &wt));
    let id = json!(wt);
    git(&repo, &["worktree", "lock", wt.to_str().expect("path")]);
    let no = a.call("trash", &json!({"ids": [id]})).expect_err("stays");
    assert!(no.contains("\"moved\":[]") && !no.contains("undo"), "{no}");
    a.call("find", &json!({})).expect("found");
    p.ok(&["keep", p.code().join("shop").to_str().expect("path")]);
    let no = a.call("trash", &json!({"ids": [m]})).expect_err("stays");
    assert!(no.contains("always keep") && m.exists() && wt.exists());
}

#[test]
fn what_was_used_or_locked_since_the_look_stays() {
    let p = Place::new("since");
    let (repo, wt) = worktree(&p);
    let m = p.project("shop");
    let mut a = Agent::new(&p);
    a.call("find", &json!({})).expect("found");
    git(&repo, &["worktree", "lock", wt.to_str().expect("path")]);
    write(&p.code().join("shop/package.json"), "{\"now\": 1}");
    let no = a
        .call("trash", &json!({"ids": [wt, m]}))
        .expect_err("both stay");
    assert!(no.contains("locked") && no.contains("used since the scan"));
}

#[test]
fn a_worktree_comes_back_under_its_own_name() {
    let p = Place::new("same-name");
    let (repo, wt) = worktree(&p);
    // The folder was moved, so git's name for it isn't the folder's.
    let to = p.code().join("elsewhere");
    let paths = [&wt, &to].map(|p| p.to_str().expect("path"));
    git(&repo, &["worktree", "move", paths[0], paths[1]]);
    age(&p.code(), 3);
    p.ok(&["--clean", "--yes"]);
    assert!(!to.exists());
    p.ok(&["undo"]);
    assert!(repo.join(".git/worktrees/app-topic").exists());
    git(&to, &["status"]);
}

#[test]
fn undo_does_not_make_a_renamed_project_again() {
    let p = Place::new("renamed");
    let (first, second) = (p.project("a"), p.project("b"));
    p.ok(&[
        "--clean",
        "--yes",
        p.code().join("a").to_str().expect("path"),
    ]);
    p.ok(&[
        "--clean",
        "--yes",
        p.code().join("b").to_str().expect("path"),
    ]);
    std::fs::rename(p.code().join("b"), p.code().join("c")).expect("renamed");
    let (said, ok) = p.run(&["undo"]);
    assert!(!ok && !second.parent().expect("b").exists());
    assert!(said.contains("`worktrash undo 1`"), "the way on: {said}");
    p.ok(&["undo", "1"]);
    assert!(first.exists());
}

#[test]
fn history_survives_a_cut_line_and_counts_a_folder_once() {
    let p = Place::new("cut");
    let m = p.project("a");
    p.ok(&["--clean", "--yes"]);
    p.ok(&["undo"]);
    p.ok(&["--clean", "--yes"]);
    let h = p.json(&["history", "--json"]);
    let there = |h: &serde_json::Value, n: usize| h[n]["items"][0]["in_trash"].clone();
    assert_eq!((there(&h, 0), there(&h, 1)), (json!(false), json!(true)));

    let f = p.root.join("config/history.jsonl");
    let text = std::fs::read_to_string(&f).expect("history");
    write(&f, &format!("{text}{}", &text[..40]));
    p.project("b");
    p.ok(&["--clean", "--yes"]);
    assert!(p.ok(&["undo"]).contains("b/node_modules"));
    p.ok(&["undo"]);
    assert!(m.exists());
}

#[test]
fn a_reader_that_leaves_does_not_stop_an_undo() {
    let p = Place::new("pipe");
    let all: Vec<_> = (0..5).map(|n| p.project(&format!("p{n}"))).collect();
    p.ok(&["--clean", "--yes"]);
    let mut c = p.cmd(&["undo"]);
    let mut c = c
        .stdout(std::process::Stdio::piped())
        .spawn()
        .expect("runs");
    drop(c.stdout.take());
    assert!(c.wait().expect("ends").success());
    assert!(all.iter().all(|m| m.exists()));
}

#[test]
fn a_build_folder_apart_from_its_output_is_in_use_while_cargo_uses_it() {
    let p = Place::new("build-dir");
    let dir = p.code().join("shared");
    let unit = dir.join("debug/build/one/0123456789abcdef");
    fill(&unit.join("out"));
    write(&unit.join("fingerprint/bin-one"), "00");
    write(&dir.join("debug/.cargo-build-lock"), "");
    write(&dir.join(".rustc_info.json"), "{}");
    let tag = "Signature: 8a477f597d28d172789f06886806bc55\n# This file is a cache directory tag created by cargo.\n";
    write(&dir.join("CACHEDIR.TAG"), tag);
    age(&p.code(), 40);
    let f = dir.join("debug/.cargo-build-lock");
    std::fs::set_permissions(&f, std::os::unix::fs::PermissionsExt::from_mode(0o444))
        .expect("root's build");
    let lock = std::fs::File::open(dir.join("debug/.cargo-build-lock")).expect("lock");
    lock.lock().expect("locked");
    assert!(p.ok(&["--clean", "--yes"]).contains("a build is running"));
    assert!(dir.exists());
    drop(lock);
    // A build only changes what's deep inside.
    write(&unit.join("fingerprint/bin-one"), "11");
    let all = p.json(&["--json", "--only", "builds"]);
    assert_eq!(all["folders"][0]["in_use"], true, "{all}");
    age(&p.code(), 40);
    p.ok(&["--clean", "--yes"]);
    assert!(!dir.exists());
}

#[test]
fn unkeep_says_when_a_folder_above_still_keeps_it() {
    let p = Place::new("above");
    let m = p.project("shop");
    let (shop, m) = (p.code().join("shop"), m.to_str().expect("path"));
    p.ok(&["keep", shop.to_str().expect("path")]);
    assert!(p.ok(&["unkeep", m]).contains("still kept"));
}

#[test]
fn a_schedule_with_none_of_its_folders_there_says_so() {
    let p = Place::new("gone");
    write(&p.root.join("config/config"), "folder = /nowhere/at/all\n");
    let (said, ok) = p.run(&["schedule", "run"]);
    assert!(!ok && said.contains("none of the folders"), "{said}");
    assert!(Agent::new(&p).call("find", &json!({})).is_err());
}

#[test]
fn a_clone_in_a_worktree_goes_only_when_its_remote_has_it_all() {
    let p = Place::new("clones");
    let (repo, wt) = worktree(&p);
    write(&repo.join(".git/info/exclude"), "ext/\n");
    // Git may be told to hide new files; that's no reason to lose one.
    write(
        &p.home().join(".gitconfig"),
        "[status]\n\tshowUntrackedFiles = no\n",
    );
    let from = p.root.join("from");
    std::fs::create_dir_all(&from).expect("dirs");
    git(&from, &["init", "-q", "-b", "main"]);
    write(&from.join("a.txt"), "a");
    commit(&from);
    let from = from.to_str().expect("path");
    let lib = wt.join("ext/lib");
    let lib_s = lib.to_str().expect("path");
    let clean = |why: &str| {
        age(&p.code(), 3);
        p.ok(&["--clean", "--yes"]);
        assert!(lib.exists(), "{why}");
        std::fs::remove_dir_all(&lib).expect("next");
    };

    git(&wt, &["clone", "-q", from, lib_s]);
    write(&lib.join("new.txt"), "new");
    clean("a new file");

    std::fs::create_dir_all(&lib).expect("dirs");
    git(&lib, &["init", "-q", "-b", "main"]);
    write(&lib.join("a.txt"), "only here");
    commit(&lib);
    git(&lib, &["tag", "v1"]);
    clean("a tag nobody has");

    git(&wt, &["clone", "-q", from, lib_s]);
    git(&lib, &["checkout", "-q", "-b", "dev"]);
    write(&lib.join("dev.txt"), "dev");
    commit(&lib);
    git(&lib, &["fetch", "-q", ".", "dev:main"]);
    clean("its own commit, fetched from itself");

    // Damaged, git would speak for the worktree around it.
    git(&wt, &["clone", "-q", from, lib_s]);
    write(&lib.join(".git/HEAD"), "");
    clean("a damaged one");

    git(&wt, &["init", "-q", "--bare", lib_s]);
    git(&lib, &["remote", "add", "--mirror=push", "backup", from]);
    clean("a repository that is pushed somewhere, some day");

    git(&wt, &["clone", "-q", "--bare", from, lib_s]);
    clean("a bare repository someone may have pushed to");

    git(&wt, &["clone", "-q", from, lib_s]);
    let side = p.code().join("side");
    git(
        &lib,
        &[
            "worktree",
            "add",
            "-q",
            "--detach",
            side.to_str().expect("path"),
        ],
    );
    clean("it has a worktree elsewhere");

    // What a tool leaves: a mirror, and a commit fetched by its hash.
    git(&wt, &["clone", "-q", "--mirror", from, lib_s]);
    let dep = wt.join("ext/dep");
    std::fs::create_dir_all(&dep).expect("dirs");
    git(&dep, &["init", "-q", "-b", "main"]);
    git(&dep, &["remote", "add", "origin", from]);
    git(&dep, &["fetch", "-q", "--depth", "1", "origin", "HEAD"]);
    git(&dep, &["checkout", "-q", "--detach", "FETCH_HEAD"]);
    age(&p.code(), 3);
    p.ok(&["--clean", "--yes"]);
    assert!(!wt.exists(), "{}", p.ok(&["--list", "--all"]));
}

#[test]
fn a_kept_worktree_that_is_away_stays_on_record() {
    let p = Place::new("kept-away");
    let (_, wt) = worktree(&p);
    git(&wt, &["checkout", "-q", "--detach"]);
    write(&wt.join("only.txt"), "only");
    commit(&wt);
    p.ok(&["keep", wt.to_str().expect("path")]);
    let aside = p.root.join("aside");
    std::fs::rename(&wt, &aside).expect("aside");
    p.ok(&["--clean", "--yes"]);
    assert!(p.ok(&["keep"]).contains("nothing is there"));
    std::fs::rename(&aside, &wt).expect("back");
    git(&wt, &["status"]);
}

#[test]
fn a_shared_cache_may_hold_clones_of_what_it_downloaded() {
    let p = Place::new("uv");
    let cache = p.home().join(".cache/uv");
    let dep = cache.join("git-v0/checkouts/dep");
    fill(&dep);
    git(&dep, &["init", "-q", "-b", "main"]);
    commit(&dep);
    age(&p.home(), 40);
    p.ok(&["--clean", "--yes", "--only", "shared"]);
    assert!(!cache.exists());
}

#[test]
fn nothing_to_remove_is_no_question() {
    let p = Place::new("no-question");
    let (_, wt) = worktree(&p);
    p.ok(&["keep", wt.to_str().expect("path")]);
    std::fs::rename(&wt, p.root.join("aside")).expect("aside");
    let mut c = p.cmd(&["--clean"]);
    let out = c.stdin(std::process::Stdio::null()).output();
    assert!(out.expect("runs").status.success());
}
