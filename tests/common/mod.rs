//! A home, settings and a Trash that are nobody's, and what to put in them.
#![allow(dead_code, reason = "each test file uses its own part of it")]

use std::io::{BufRead as _, BufReader, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, SystemTime};

pub struct Place {
    pub root: PathBuf,
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

impl Place {
    pub fn new(name: &str) -> Place {
        let root =
            std::env::temp_dir().join(format!("worktrash-new-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("home/code")).expect("dirs");
        Place {
            root: std::fs::canonicalize(root).expect("root"),
        }
    }
    pub fn home(&self) -> PathBuf {
        self.root.join("home")
    }
    pub fn code(&self) -> PathBuf {
        self.root.join("home/code")
    }
    pub fn cmd(&self, args: &[&str]) -> Command {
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
    pub fn run(&self, args: &[&str]) -> (String, bool) {
        let out = self.cmd(args).output().expect("runs");
        let text = [out.stdout, out.stderr].concat();
        (
            String::from_utf8_lossy(&text).into_owned(),
            out.status.success(),
        )
    }
    pub fn ok(&self, args: &[&str]) -> String {
        let (text, ok) = self.run(args);
        assert!(ok, "{args:?}: {text}");
        text
    }
    pub fn json(&self, args: &[&str]) -> serde_json::Value {
        serde_json::from_str(&self.ok(args)).expect("JSON")
    }
    /// A project with `node_modules` nobody used for 40 days.
    pub fn project(&self, name: &str) -> PathBuf {
        let m = self.code().join(name).join("node_modules");
        fill(&m);
        std::fs::write(self.code().join(name).join("package.json"), "{}").expect("write");
        age(&self.code().join(name), 40);
        m
    }
}

pub fn fill(dir: &Path) {
    std::fs::create_dir_all(dir).expect("dirs");
    std::fs::write(dir.join("a.js"), vec![1u8; 2_000_000]).expect("write");
}

/// Makes everything under `p` look last touched `days` ago.
pub fn age(p: &Path, days: u64) {
    set_time(p, SystemTime::now() - Duration::from_secs(days * 86_400));
}

pub fn set_time(p: &Path, t: SystemTime) {
    if std::fs::symlink_metadata(p).is_ok_and(|m| m.is_dir()) {
        for e in std::fs::read_dir(p).expect("read").flatten() {
            set_time(&e.path(), t);
        }
    }
    let _ = std::fs::File::open(p).and_then(|f| f.set_modified(t));
}

pub fn git(dir: &Path, args: &[&str]) -> String {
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
pub fn worktree(p: &Place) -> (PathBuf, PathBuf) {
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

/// A coding agent: asks one thing at a time, so the world can change in between.
pub struct Agent(Child);

impl Drop for Agent {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Agent {
    pub fn new(p: &Place) -> Agent {
        let mut c = p.cmd(&["mcp"]);
        c.stdin(Stdio::piped()).stdout(Stdio::piped());
        Agent(c.spawn().expect("starts"))
    }
    /// What the tool said, or why it wouldn't.
    pub fn call(
        &mut self,
        tool: &str,
        args: &serde_json::Value,
    ) -> Result<serde_json::Value, String> {
        let ask = serde_json::json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": {"name": tool, "arguments": args}});
        writeln!(self.0.stdin.as_mut().expect("stdin"), "{ask}").expect("asks");
        let mut line = String::new();
        // One answer per question, so nothing is left behind in the buffer.
        BufReader::new(self.0.stdout.as_mut().expect("stdout"))
            .read_line(&mut line)
            .expect("answers");
        let v: serde_json::Value = serde_json::from_str(&line).expect("JSON");
        let text = v["result"]["content"][0]["text"].as_str().expect("text");
        if v["result"]["isError"] == true {
            Err(text.into())
        } else {
            Ok(serde_json::from_str(text).expect("JSON in it"))
        }
    }
}
