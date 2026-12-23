//! What you set once: where to look, what to always keep, and what runs by itself. One file of
//! `key = value` lines, made to be edited by hand too. A line nobody understands is an error, never
//! skipped: a typo in `keep` must not cost a folder.

use std::path::{Path, PathBuf};

use crate::{git, home};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Every {
    Day,
    Week,
    Month,
}

impl Every {
    pub const ALL: [Every; 3] = [Every::Day, Every::Week, Every::Month];

    pub fn id(self) -> &'static str {
        match self {
            Every::Day => "daily",
            Every::Week => "weekly",
            Every::Month => "monthly",
        }
    }

    pub fn from_id(s: &str) -> Option<Every> {
        Every::ALL.into_iter().find(|e| e.id() == s)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Schedule {
    /// None: nothing runs by itself.
    pub every: Option<Every>,
    /// Move things to the Trash; otherwise only say what could go.
    pub clean: bool,
    pub old_days: f64,
    /// Only when less than this much of the disk is free, in percent. 0: always.
    pub below: u8,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    /// Where to look. Empty: the home folder.
    pub folders: Vec<PathBuf>,
    /// Never touched, nor anything in them.
    pub keep: Vec<PathBuf>,
    pub depth: usize,
    pub idle_days: f64,
    pub old_days: f64,
    pub shared: bool,
    pub schedule: Schedule,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            folders: Vec::new(),
            keep: Vec::new(),
            depth: 8,
            idle_days: 1.0,
            old_days: 30.0,
            shared: false,
            schedule: Schedule {
                every: None,
                clean: false,
                old_days: 60.0,
                below: 0,
            },
        }
    }
}

/// Our own folder: the settings, the history, and what undo needs.
pub fn dir() -> Result<PathBuf, String> {
    if let Some(d) = std::env::var_os("WORKTRASH_CONFIG_DIR") {
        return Ok(PathBuf::from(d));
    }
    let base = if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| home().map(|h| h.join(".config")))
    };
    Ok(base.ok_or("no home folder")?.join("worktrash"))
}

pub fn file() -> Result<PathBuf, String> {
    Ok(dir()?.join("config"))
}

fn read() -> Result<String, String> {
    let f = file()?;
    match std::fs::read_to_string(&f) {
        Ok(s) => Ok(s),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(e) => Err(format!("can't read {}: {e}", f.display())),
    }
}

pub fn load() -> Result<Config, String> {
    parse(&read()?).map_err(|e| {
        let f = file().map(|f| f.display().to_string()).unwrap_or_default();
        format!("{f}, {e}")
    })
}

/// `~/code` in full, with its symlinks resolved when it exists.
pub fn full(s: &str) -> PathBuf {
    let p = match (s.strip_prefix('~'), home()) {
        (Some(""), Some(h)) => h,
        (Some(rest), Some(h)) if rest.starts_with(['/', '\\']) => h.join(&rest[1..]),
        _ => PathBuf::from(s),
    };
    git::canon(&p)
}

fn parse(text: &str) -> Result<Config, String> {
    let mut c = Config::default();
    for (n, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let bad = |why: &str| format!("line {}: {why}: {line}", n + 1);
        let (key, v) = line
            .split_once('=')
            .map(|(k, v)| (k.trim(), v.trim()))
            .ok_or_else(|| bad("not `key = value`"))?;
        let days = || {
            v.parse()
                .ok()
                .filter(|d: &f64| d.is_finite() && *d >= 0.0)
                .ok_or_else(|| bad("not a number of days"))
        };
        let path = || {
            let p = full(v);
            if v.is_empty() || !p.is_absolute() {
                return Err(bad("needs a whole path"));
            }
            // `keep = ~/code/a # mine` would keep a folder that isn't there, and lose the one that is.
            if v.contains(" #") || v.contains("\t#") {
                return Err(bad("a comment goes on a line of its own"));
            }
            Ok(p)
        };
        match key {
            "folder" => c.folders.push(path()?),
            "keep" => c.keep.push(path()?),
            "depth" => c.depth = v.parse().map_err(|_| bad("not a number"))?,
            "idle" => c.idle_days = days()?,
            "old" => c.old_days = days()?,
            "shared" => {
                c.shared = match v {
                    "yes" => true,
                    "no" => false,
                    _ => return Err(bad("yes or no")),
                }
            }
            "schedule" => {
                c.schedule.every = match v {
                    "off" => None,
                    _ => Some(
                        Every::from_id(v).ok_or_else(|| bad("off, daily, weekly or monthly"))?,
                    ),
                }
            }
            "schedule-does" => {
                c.schedule.clean = match v {
                    "clean" => true,
                    "tell" => false,
                    _ => return Err(bad("clean or tell")),
                }
            }
            "schedule-old" => c.schedule.old_days = days()?,
            "schedule-below" => {
                c.schedule.below = v
                    .parse()
                    .ok()
                    .filter(|p| *p <= 100)
                    .ok_or_else(|| bad("not a percentage"))?;
            }
            _ => return Err(bad("no such setting")),
        }
    }
    Ok(c)
}

/// The file's text for `c`: only the lines that changed move, so comments stay where they are.
fn rewrite(text: &str, c: &Config) -> String {
    let home = home().map(|h| h.display().to_string()).unwrap_or_default();
    let paths = |v: &[PathBuf]| v.iter().map(|p| crate::tilde(p, &home)).collect();
    let d = Config::default();
    let one = |same: bool, v: String| if same { Vec::new() } else { vec![v] };
    let s = &c.schedule;
    let wanted: [(&str, Vec<String>); 10] = [
        ("folder", paths(&c.folders)),
        ("keep", paths(&c.keep)),
        ("depth", one(c.depth == d.depth, c.depth.to_string())),
        (
            "idle",
            one(same(c.idle_days, d.idle_days), c.idle_days.to_string()),
        ),
        (
            "old",
            one(same(c.old_days, d.old_days), c.old_days.to_string()),
        ),
        ("shared", one(!c.shared, "yes".into())),
        (
            "schedule",
            one(
                s.every.is_none(),
                s.every.map_or("off", Every::id).to_string(),
            ),
        ),
        ("schedule-does", one(!s.clean, "clean".into())),
        (
            "schedule-old",
            one(
                same(s.old_days, d.schedule.old_days),
                s.old_days.to_string(),
            ),
        ),
        ("schedule-below", one(s.below == 0, s.below.to_string())),
    ];
    let mut lines: Vec<String> = text.lines().map(String::from).collect();
    for (key, values) in wanted {
        let is = |l: &String| {
            !l.trim_start().starts_with('#')
                && l.split_once('=').is_some_and(|(k, _)| k.trim() == key)
        };
        let at = lines.iter().position(is).unwrap_or(lines.len());
        lines.retain(|l| !is(l));
        let new = values.into_iter().map(|v| format!("{key} = {v}"));
        lines.splice(at..at, new);
    }
    lines.iter().fold(String::new(), |o, l| o + l + "\n")
}

fn same(a: f64, b: f64) -> bool {
    (a - b).abs() < f64::EPSILON
}

fn save(c: &Config, old: &str) -> Result<(), String> {
    for p in c.keep.iter().chain(&c.folders) {
        let t = p.to_string_lossy();
        if t.contains(['\n', '\r']) || t.contains(" #") || t.contains("\t#") || t.trim() != t {
            return Err(format!(
                "a path with a line break, ` #` or a space at its end can't be saved: {t:?}"
            ));
        }
    }
    let f = file()?;
    let f = std::fs::canonicalize(&f).unwrap_or(f); // a link into someone's dotfiles stays a link
    let tmp = f.with_extension(format!("new-{}", std::process::id()));
    std::fs::write(&tmp, rewrite(old, c))
        .and_then(|()| std::fs::rename(&tmp, &f))
        .map_err(|e| format!("can't save {}: {e}", f.display()))
}

/// Changes the settings as they are on the disk now, one worktrash at a time: what another one saved
/// meanwhile stays. `f` may refuse, and then nothing changes. Gives back the settings after it.
pub fn update(f: impl FnOnce(&mut Config) -> Result<(), String>) -> Result<Config, String> {
    let dir = dir()?;
    let say = |e: std::io::Error| format!("can't write in {}: {e}", dir.display());
    std::fs::create_dir_all(&dir).map_err(say)?;
    let lock = std::fs::File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join("lock"))
        .map_err(say)?;
    lock.lock().map_err(say)?;
    let old = read()?;
    let mut c = load()?;
    let was = c.clone();
    f(&mut c)?;
    if c != was {
        save(&c, &old)?;
    }
    Ok(c)
}

impl Config {
    /// Where to look. An error when none of the folders is there; one of several may be on a disk that
    /// isn't connected.
    pub fn roots(&self) -> Result<Vec<PathBuf>, String> {
        if self.folders.is_empty() {
            let home = home().ok_or("no home folder: pass a path to scan")?;
            return Ok(vec![git::canon(&home)]);
        }
        let there: Vec<_> = self
            .folders
            .iter()
            .filter(|p| p.is_dir())
            .cloned()
            .collect();
        if there.is_empty() {
            return Err("none of the folders in the settings is there".into());
        }
        Ok(there)
    }

    /// Kept paths that aren't there: a typo keeps nothing.
    pub fn lost(&self) -> impl Iterator<Item = &PathBuf> {
        self.keep.iter().filter(|p| !p.exists())
    }
}

/// Whether `path` is always kept: it's in a kept folder, or holds one. Git may name a folder another way
/// than the settings do (through a link, or in other capitals), so its real name counts too.
pub fn keeps(keep: &[PathBuf], path: &Path) -> bool {
    let real = git::canon(path);
    keep.iter().any(|k| {
        [path, &real]
            .iter()
            .any(|p| p.starts_with(k) || k.starts_with(p))
    })
}

/// Always keeps `path` from now on, or no longer. Returns whether anything changed.
pub fn set_kept(path: &Path, on: bool) -> Result<bool, String> {
    let path = git::canon(path);
    let mut changed = false;
    update(|c| {
        let had = c.keep.contains(&path);
        changed = had != on;
        c.keep.retain(|k| *k != path);
        if on {
            c.keep.push(path.clone());
        }
        Ok(())
    })?;
    Ok(changed)
}

#[allow(
    clippy::cast_precision_loss,
    reason = "a number of days, not of centuries"
)]
pub fn in_days(ms: i64) -> f64 {
    ms as f64 / crate::policy::DAY_MS as f64
}

/// `30 days`, `1 day`, `1.5 days`.
pub fn days(d: f64) -> String {
    format!("{d} day{}", if same(d, 1.0) { "" } else { "s" })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)] // `/a` isn't a whole path on Windows
    #[test]
    fn it_reads_what_it_writes_and_leaves_comments_alone() {
        let text = "# mine\nkeep = /a\n\nold = 90\n# the end\n";
        let mut c = parse(text).expect("parses");
        assert_eq!(rewrite(text, &c), text);
        c.keep.push("/b c".into());
        c.old_days = 30.0;
        c.shared = true;
        c.schedule.every = Some(Every::Week);
        c.schedule.below = 10;
        let new = rewrite(text, &c);
        assert!(new.starts_with("# mine\nkeep = /a\nkeep = /b c\n\n# the end\n"));
        assert_eq!(parse(&new).expect("parses again"), c);
    }

    #[test]
    fn a_line_it_does_not_know_is_an_error() {
        for bad in [
            "keeep = /a",
            "keep",
            "keep =",
            "keep = code",
            "depth = deep",
            "old = -1",
            "shared = maybe",
            "schedule = hourly",
            "schedule-below = 101",
            "keep = /a # mine",
        ] {
            assert!(parse(bad).is_err_and(|e| e.contains("line 1")), "{bad}");
        }
    }

    #[test]
    fn keeping_covers_what_is_in_it_and_what_holds_it() {
        let keep = [PathBuf::from("/code/shop")];
        assert!(keeps(&keep, Path::new("/code/shop")));
        assert!(keeps(&keep, Path::new("/code/shop/node_modules")));
        assert!(keeps(&keep, Path::new("/code")), "it would go along");
        assert!(!keeps(&keep, Path::new("/code/shop-two")));
    }
}
