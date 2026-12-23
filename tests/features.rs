//! What came with 0.3, with the real program on folders of our own: a home, settings and a Trash that
//! are nobody's.
#![cfg(unix)]

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime};

struct Place {
    root: PathBuf,
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

impl Place {
    fn new(name: &str) -> Place {
        let root =
            std::env::temp_dir().join(format!("worktrash-new-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("home/code")).expect("dirs");
        Place {
            root: std::fs::canonicalize(root).expect("root"),
        }
    }
    fn home(&self) -> PathBuf {
        self.root.join("home")
    }
    fn code(&self) -> PathBuf {
        self.root.join("home/code")
    }
    fn cmd(&self, args: &[&str]) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_worktrash"));
        c.args(args)
            .env("HOME", self.home())
            .env("WORKTRASH_TRASH_DIR", self.root.join("trash"))
            .env("WORKTRASH_CONFIG_DIR", self.root.join("config"))
            .env_remove("ANDROID_HOME")
            .env_remove("ANDROID_SDK_ROOT")
            .env_remove("ANDROID_AVD_HOME");
        c
    }
    /// Runs it: what it printed, both ways, and whether it went well.
    fn run(&self, args: &[&str]) -> (String, bool) {
        let out = self.cmd(args).output().expect("runs");
        let text = [out.stdout, out.stderr].concat();
        (
            String::from_utf8_lossy(&text).into_owned(),
            out.status.success(),
        )
    }
    fn ok(&self, args: &[&str]) -> String {
        let (text, ok) = self.run(args);
        assert!(ok, "{args:?}: {text}");
        text
    }
    fn json(&self, args: &[&str]) -> serde_json::Value {
        serde_json::from_str(&self.ok(args)).expect("JSON")
    }
    /// A project with `node_modules` nobody used for 40 days.
    fn project(&self, name: &str) -> PathBuf {
        let m = self.code().join(name).join("node_modules");
        fill(&m);
        std::fs::write(self.code().join(name).join("package.json"), "{}").expect("write");
        age(&self.code().join(name), 40);
        m
    }
}

fn fill(dir: &Path) {
    std::fs::create_dir_all(dir).expect("dirs");
    std::fs::write(dir.join("a.js"), vec![1u8; 2_000_000]).expect("write");
}

/// Makes everything under `p` look last touched `days` ago.
fn age(p: &Path, days: u64) {
    set_time(p, SystemTime::now() - Duration::from_secs(days * 86_400));
}

fn set_time(p: &Path, t: SystemTime) {
    if std::fs::symlink_metadata(p).is_ok_and(|m| m.is_dir()) {
        for e in std::fs::read_dir(p).expect("read").flatten() {
            set_time(&e.path(), t);
        }
    }
    let _ = std::fs::File::open(p).and_then(|f| f.set_modified(t));
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["-c", "user.name=t", "-c", "user.email=t@localhost"])
        .args(["-c", "commit.gpgsign=false", "-c", "gc.auto=0"])
        .args(["-c", "maintenance.auto=false"])
        .args(args)
        .output()
        .expect("git");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// A repository with a worktree on `topic`, idle for two days.
fn worktree(p: &Place) -> (PathBuf, PathBuf) {
    let (repo, wt) = (p.code().join("app"), p.code().join("app-topic"));
    std::fs::create_dir_all(&repo).expect("dirs");
    git(&repo, &["init", "-q", "-b", "main"]);
    std::fs::write(repo.join("a.txt"), "a").expect("write");
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-qm", "a"]);
    git(
        &repo,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "topic",
            wt.to_str().expect("path"),
        ],
    );
    age(&wt, 2);
    age(&repo.join(".git/worktrees/app-topic"), 2);
    (repo, wt)
}

#[test]
fn undo_works_from_another_run_and_history_tells() {
    let p = Place::new("undo");
    let (a, b) = (p.project("a"), p.project("b"));
    p.ok(&["--clean", "--yes", "--only", "deps"]);
    assert!(!a.exists() && !b.exists());
    assert!(p.ok(&["history"]).contains("in the Trash"));
    assert!(p.ok(&["undo"]).contains("put back 2 of 2"));
    assert!(a.join("a.js").exists() && b.join("a.js").exists());
    let (said, ok) = p.run(&["undo"]);
    assert!(!ok && said.contains("nothing to undo"), "{said}");
    let h = p.json(&["history", "--json"]);
    assert_eq!(
        (
            h[0]["batch"].as_u64(),
            h[0]["items"][0]["in_trash"].as_bool()
        ),
        (Some(1), Some(false))
    );
}

#[test]
fn undo_never_takes_another_folder_that_got_its_name_in_the_trash() {
    let p = Place::new("name");
    let a = p.project("a");
    p.ok(&["--clean", "--yes", "--only", "deps"]);
    let at = p.root.join("trash/node_modules");
    std::fs::remove_dir_all(&at).expect("emptied");
    std::fs::create_dir(&at).expect("someone else's");
    let (said, ok) = p.run(&["undo", "1"]);
    assert!(!ok && said.contains("no longer in the Trash"), "{said}");
    assert!(at.exists() && !a.exists());
}

#[test]
fn a_worktree_comes_back_as_a_checkout_on_its_branch() {
    let p = Place::new("tree");
    let (repo, wt) = worktree(&p);
    p.ok(&["--clean", "--yes", "--only", "worktrees"]);
    assert!(!wt.exists());
    assert!(
        !git(&repo, &["worktree", "list"]).contains("app-topic"),
        "its branch is free"
    );
    p.ok(&["undo"]);
    assert_eq!(git(&wt, &["status", "--porcelain", "--branch"]), "## topic");
    assert!(git(&repo, &["worktree", "list"]).contains("app-topic"));
    let left = std::fs::read_dir(p.root.join("config/worktrees"))
        .expect("read")
        .count();
    assert_eq!(left, 0, "the copy undo needed is gone");
}

#[test]
fn a_worktree_whose_branch_is_used_elsewhere_comes_back_off_it() {
    let p = Place::new("taken");
    let (repo, wt) = worktree(&p);
    let head = git(&wt, &["rev-parse", "HEAD"]);
    p.ok(&["--clean", "--yes", "--only", "worktrees"]);
    git(&repo, &["switch", "-q", "topic"]);
    let said = p.ok(&["undo"]);
    assert!(said.contains("not on topic"), "{said}");
    assert_eq!(git(&wt, &["rev-parse", "HEAD"]), head);
    assert_eq!(
        git(&wt, &["status", "--porcelain", "--branch"]),
        "## HEAD (no branch)"
    );
    assert_eq!(git(&repo, &["branch", "--show-current"]), "topic");
}

#[test]
fn what_you_keep_never_goes() {
    let p = Place::new("keep");
    let (a, b) = (p.project("a"), p.project("b"));
    let (_, wt) = worktree(&p);
    p.ok(&[
        "keep",
        p.code().join("a").to_str().expect("path"),
        wt.to_str().expect("path"),
    ]);
    assert!(p.ok(&["keep"]).contains("~/code/a"));
    let j = p.json(&["--json"]);
    assert_eq!(j["worktrees"][0]["can_go"], false);
    p.ok(&["--clean", "--yes"]);
    assert!(a.exists() && wt.exists() && !b.exists());
    p.ok(&["unkeep", p.code().join("a").to_str().expect("path")]);
    p.ok(&["--clean", "--yes"]);
    assert!(!a.exists() && wt.exists());
}

#[test]
fn settings_it_cannot_read_stop_everything() {
    let p = Place::new("bad");
    let a = p.project("a");
    std::fs::create_dir_all(p.root.join("config")).expect("dirs");
    std::fs::write(p.root.join("config/config"), "keeep = ~/code/a\n").expect("write");
    let (said, ok) = p.run(&["--clean", "--yes"]);
    assert!(!ok && said.contains("line 1: no such setting"), "{said}");
    assert!(a.exists());
}

#[test]
fn settings_say_where_to_look_and_how_old_is_old() {
    let p = Place::new("set");
    let (a, _) = (p.project("a"), p.project("b"));
    std::fs::create_dir_all(p.root.join("config")).expect("dirs");
    std::fs::write(
        p.root.join("config/config"),
        "folder = ~/code/a\nold = 50\n",
    )
    .expect("write");
    let j = p.json(&["--json"]);
    assert_eq!(j["folders"].as_array().map(Vec::len), Some(1));
    assert_eq!(j["folders"][0]["path"], a.to_str().expect("path"));
    assert_eq!(j["folders"][0]["can_go"], false, "40 days isn't 50");
}

#[test]
fn a_folder_inside_a_checkout_still_asks_its_git() {
    let p = Place::new("inside");
    let m = p.project("a/web");
    let repo = p.code().join("a");
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["add", "-f", "."]);
    git(&repo, &["commit", "-qm", "with modules"]);
    let j = p.json(&["--json", m.parent().and_then(Path::to_str).expect("path")]);
    assert_eq!(
        j["folders"].as_array().map(Vec::len),
        Some(0),
        "tracked is source"
    );
}

#[test]
fn shared_caches_only_when_asked() {
    let p = Place::new("shared");
    let npm = p.home().join(".npm/_cacache");
    fill(&npm);
    age(&npm, 40);
    p.ok(&["--clean", "--yes"]);
    assert!(npm.exists());
    assert!(p.ok(&["--list", "--shared"]).contains("Shared caches"));
    p.ok(&["--clean", "--yes", "--shared"]);
    assert!(!npm.exists());
    p.ok(&["undo"]);
    assert!(npm.join("a.js").exists());
}

#[test]
fn an_emulator_is_only_picked_by_hand_and_keeps_its_image() {
    let p = Place::new("avd");
    let avd = p.home().join(".android/avd/Pixel_9.avd");
    fill(&avd);
    std::fs::write(avd.with_extension("ini"), "target=x").expect("write");
    let rel = "system-images/android-36/google_apis/arm64-v8a";
    std::fs::write(avd.join("config.ini"), format!("image.sysdir.1={rel}/\n")).expect("write");
    let sdk = p.home().join("Android/Sdk");
    let old = sdk.join("system-images/android-30/google_apis/arm64-v8a");
    fill(&sdk.join(rel));
    fill(&old);
    age(&p.home(), 90);
    p.ok(&["--clean", "--yes", "--shared"]);
    assert!(avd.exists() && sdk.join(rel).exists());
    assert!(!old.exists(), "no emulator runs on it");
}

#[cfg(target_os = "macos")]
#[test]
fn a_simulator_goes_through_simctl_and_never_when_it_runs() {
    use std::os::unix::fs::PermissionsExt;
    let p = Place::new("sim");
    let base = p.home().join("Library/Developer/CoreSimulator/Devices");
    for id in ["DEAD", "BUSY", "GOOD"] {
        std::fs::create_dir_all(base.join(id).join("data")).expect("dirs");
        std::fs::write(base.join(id).join("data/x"), vec![1u8; 25_000_000]).expect("write");
    }
    age(&base, 90);
    let dev = |id: &str, state: &str, ok: bool| {
        format!(r#"{{"udid":"{id}","name":"iPhone","state":"{state}","isAvailable":{ok}}}"#)
    };
    let list = format!(
        r#"{{"devices":{{"com.apple.CoreSimulator.SimRuntime.iOS-26-1":[{},{},{}]}}}}"#,
        dev("DEAD", "Shutdown", false),
        dev("BUSY", "Booted", false),
        dev("GOOD", "Shutdown", true)
    );
    let bin = p.root.join("bin");
    std::fs::create_dir_all(&bin).expect("dirs");
    std::fs::write(bin.join("list"), list).expect("write");
    let xcrun = bin.join("xcrun");
    let script = format!(
        "#!/bin/sh\n[ \"$2\" = list ] && exec cat {0}/list\necho \"$2 $3\" >> {0}/did\n",
        bin.display()
    );
    std::fs::write(&xcrun, script).expect("write");
    std::fs::set_permissions(&xcrun, PermissionsExt::from_mode(0o755)).expect("mode");
    let path = format!("{}:{}", bin.display(), std::env::var("PATH").expect("PATH"));
    let out = p
        .cmd(&["--clean", "--yes", "--only", "shared"])
        .env("PATH", path)
        .output()
        .expect("runs");
    let said = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(said.contains("1 simulator deleted for good"), "{said}");
    let did = std::fs::read_to_string(bin.join("did")).expect("did something");
    assert_eq!(did, "delete DEAD\n");
}

#[test]
fn the_schedule_moves_what_is_old_and_only_when_the_disk_is_full() {
    let p = Place::new("plan");
    let a = p.project("a");
    std::fs::create_dir_all(p.root.join("config")).expect("dirs");
    let set = |s: &str| std::fs::write(p.root.join("config/config"), s).expect("write");
    set("schedule-old = 30\n");
    assert!(p.ok(&["schedule", "run"]).contains("can go"));
    assert!(a.exists(), "it only says so unless told to clean");
    set("schedule-old = 60\nschedule-does = clean\n");
    p.ok(&["schedule", "run"]);
    assert!(a.exists(), "40 days isn't 60");
    set("schedule-old = 30\nschedule-does = clean\nschedule-below = 100\n");
    assert!(p.ok(&["schedule", "run"]).contains("Moved"));
    assert!(!a.exists());
    p.ok(&["undo"]);
    assert!(a.exists());
}

#[test]
fn an_agent_can_find_trash_and_undo() {
    let p = Place::new("mcp");
    let (a, wt) = (p.project("a"), worktree(&p).1);
    std::fs::write(wt.join("work.txt"), "mine").expect("write");
    let call = |id: u8, tool: &str, args: serde_json::Value| serde_json::json!({"jsonrpc":"2.0","id":id,"method":"tools/call","params":{"name":tool,"arguments":args}});
    let id = a.to_str().expect("path");
    let lines = [
        call(1, "find", serde_json::json!({"paths": [p.code()]})),
        call(2, "trash", serde_json::json!({"ids": [id, wt]})),
        call(3, "history", serde_json::json!({})),
        call(4, "undo", serde_json::json!({})),
    ];
    let mut child = p
        .cmd(&["mcp"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("starts");
    let mut stdin = child.stdin.take().expect("stdin");
    for l in lines {
        writeln!(stdin, "{l}").expect("write");
    }
    drop(stdin);
    let out = child.wait_with_output().expect("ends");
    let said: Vec<serde_json::Value> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(|l| {
            let v: serde_json::Value = serde_json::from_str(l).expect("JSON");
            assert_eq!(v["result"]["isError"], false, "{v}");
            let text = v["result"]["content"][0]["text"].as_str().expect("text");
            serde_json::from_str(text).expect("JSON in it")
        })
        .collect();
    assert_eq!(
        (said[0]["found"].as_u64(), said[0]["can_go"].as_u64()),
        (Some(2), Some(1))
    );
    assert_eq!(said[1]["moved"], serde_json::json!([id]));
    assert_eq!(said[1]["not_moved"][0]["why"], "1 uncommitted file");
    assert_eq!(said[2][0]["items"][0]["in_trash"], true);
    assert_eq!(said[3]["items"][0]["back"], true);
    assert!(a.exists() && wt.exists());
}

/// Builds with the Cargo running these tests, or another toolchain.
fn cargo(dir: &Path, toolchain: Option<&str>) -> String {
    let mut c = match toolchain {
        Some(t) => {
            let mut c = Command::new("rustup");
            c.args(["run", t, "cargo"]);
            c
        }
        None => Command::new(env!("CARGO")),
    };
    let out = c
        .args(["build", "--offline"])
        .current_dir(dir)
        .env_remove("CARGO_TARGET_DIR")
        .env_remove("CARGO_BUILD_BUILD_DIR")
        .env_remove("RUSTC")
        .env_remove("RUSTC_WRAPPER")
        .env_remove("CARGO")
        .env_remove("RUSTUP_TOOLCHAIN")
        .output()
        .expect("cargo");
    let said = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(out.status.success(), "{said}");
    said
}

fn holds(dir: &Path, part: &str) -> bool {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .any(|e| {
            let n = e.file_name().to_string_lossy().into_owned();
            (n.contains(part) && e.path().extension().is_some_and(|x| x == "rlib"))
                || (e.path().is_dir() && holds(&e.path(), part))
        })
}

fn trims(toolchain: Option<&str>) {
    let p = Place::new(&format!("trim{}", toolchain.unwrap_or("")));
    let app = p.code().join("app");
    let krate = |dir: &Path, name: &str, deps: &str, main: &str, text: &str| {
        std::fs::create_dir_all(dir.join("src")).expect("dirs");
        let toml = format!(
            "[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n[dependencies]\n{deps}"
        );
        std::fs::write(dir.join("Cargo.toml"), toml).expect("write");
        std::fs::write(dir.join("src").join(main), text).expect("write");
    };
    let blob = "pub static BLOB: &[u8] = include_bytes!(\"blob\");";
    for (name, deps) in [
        ("deep", ""),
        ("used", "deep = { path = \"../deep\" }\n"),
        ("dropped", ""),
    ] {
        krate(&app.join(name), name, deps, "lib.rs", blob);
        std::fs::write(app.join(name).join("src/blob"), vec![7u8; 2_000_000]).expect("write");
    }
    let used = "used = { path = \"used\" }\n";
    let both = format!("{used}dropped = {{ path = \"dropped\" }}\n");
    let main = "fn main() { println!(\"{}\", used::BLOB.len()); }";
    krate(&app, "app", &both, "main.rs", main);
    cargo(&app, toolchain);
    // Sources before what was built from them, or Cargo builds it all again.
    age(&app, 41);
    age(&app.join("target"), 40);
    // Today: one dependency less, and only the program is built again.
    krate(&app, "app", used, "main.rs", &format!("{main} // today"));
    let said = cargo(&app, toolchain);
    assert!(!said.contains("Compiling used"), "{said}");

    let target = app.join("target");
    let j = p.json(&["--json"]);
    assert_eq!(
        j["folders"][0]["can_go"], false,
        "the build itself is in use"
    );
    assert_eq!(j["trims"][0]["can_go"], true, "{j}");
    assert!(j["trims"][0]["old_bytes"].as_u64() > Some(2_000_000), "{j}");

    let lock = std::fs::File::open(target.join("debug/.cargo-lock")).expect("lock file");
    lock.lock().expect("a build");
    assert!(p.ok(&["--clean", "--yes"]).contains("a build is running"));
    assert!(holds(&target, "dropped"));
    drop(lock);

    p.ok(&["--clean", "--yes"]);
    assert!(!holds(&target, "dropped"), "nothing uses it any more");
    assert!(
        holds(&target, "used") && holds(&target, "deep"),
        "old, but in today's build"
    );
    assert!(target.join("debug/app").exists());
    let said = cargo(&app, toolchain);
    assert!(
        !said.contains("Compiling"),
        "nothing it needs was taken: {said}"
    );

    p.ok(&["undo"]);
    assert!(holds(&target, "dropped"));
    krate(&app, "app", &both, "main.rs", main);
    let said = cargo(&app, toolchain);
    assert!(
        !said.contains("Compiling dropped"),
        "what came back is as good as before: {said}"
    );
}

#[test]
fn old_parts_of_a_build_in_use_go_and_the_build_does_not_notice() {
    trims(None);
}

/// Cargo kept everything in `deps` and `.fingerprint` until 2026.
/// `OLD_CARGO=1.85 cargo test --test features -- --ignored`
#[test]
#[ignore = "needs an older toolchain"]
fn old_parts_go_from_an_older_cargos_build_too() {
    trims(Some(
        &std::env::var("OLD_CARGO").expect("OLD_CARGO names a toolchain"),
    ));
}
