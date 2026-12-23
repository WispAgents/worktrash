//! What's old inside a Cargo build that's still in use. A `target` grows for ever: Cargo never drops what
//! an update, another branch or another toolchain left there.
//!
//! Cargo doesn't write down when a finished piece was last used, so its date alone lies: a library built
//! in spring is linked every day. What Cargo does write is what each piece was made from. So a piece is
//! as fresh as the newest thing built with it, however deep.

use std::collections::{BTreeMap, HashMap};
use std::fs::{self, File};
use std::path::{Path, PathBuf};

use crate::{modified_ms, mtime_ms, par_map, size};

/// One piece: files that only make sense together.
#[derive(Debug, Clone)]
pub struct Part {
    pub paths: Vec<PathBuf>,
    pub bytes: u64,
    pub used_ms: i64,
}

/// The pieces of one `target`, the longest unused first.
#[derive(Debug, Clone)]
pub struct Trim {
    pub target: PathBuf,
    pub parts: Vec<Part>,
    /// Only what was last used before this goes.
    pub before: i64,
}

struct Unit {
    paths: Vec<PathBuf>,
    /// What others name when they were made from it.
    prints: Vec<u64>,
    names: Vec<String>,
    deps: Vec<(String, u64)>,
    used_ms: i64,
}

fn dirs(p: &Path) -> Vec<PathBuf> {
    let Ok(rd) = fs::read_dir(p) else {
        return Vec::new();
    };
    rd.flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.path())
        .collect()
}

/// `target/debug`, `target/<platform>/release`: where Cargo builds.
fn profiles(target: &Path) -> Vec<PathBuf> {
    // With `build.build-dir` set, what's built is apart from what comes out, and only has the second lock.
    let is = |p: &PathBuf| {
        p.join(".fingerprint").is_dir()
            || p.join(".cargo-lock").is_file()
            || p.join(".cargo-build-lock").is_file()
    };
    let (mut found, rest): (Vec<_>, Vec<_>) = dirs(target).into_iter().partition(is);
    found.extend(rest.iter().flat_map(|p| dirs(p)).filter(is));
    found
}

fn name(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// The 16 hex digits Cargo ends a piece's names with: `libserde-0f3a….rlib`.
fn hash_of(file: &str) -> Option<&str> {
    let stem = file.split('.').next()?;
    let (_, h) = stem.rsplit_once('-')?;
    (h.len() == 16 && h.bytes().all(|b| b.is_ascii_hexdigit())).then_some(h)
}

/// Every piece in a profile, in Cargo's old layout (`.fingerprint/serde-<hash>`, files in `deps`) and in
/// the one since 2026 (`build/serde/<hash>`, a folder of its own).
fn units(profile: &Path) -> Vec<Unit> {
    let mut found: Vec<(Vec<PathBuf>, PathBuf)> = dirs(&profile.join("build"))
        .iter()
        .flat_map(|p| dirs(p))
        .filter_map(|u| {
            let f = u.join("fingerprint");
            f.is_dir().then(|| (vec![u], f))
        })
        .collect();
    let old = dirs(&profile.join(".fingerprint"));
    if !old.is_empty() {
        let mut files: HashMap<String, Vec<PathBuf>> = HashMap::new();
        for d in ["deps", "build", "examples"] {
            for e in fs::read_dir(profile.join(d))
                .into_iter()
                .flatten()
                .flatten()
            {
                if let Some(h) = hash_of(&e.file_name().to_string_lossy()) {
                    files.entry(h.into()).or_default().push(e.path());
                }
            }
        }
        for f in old {
            let mut paths = hash_of(&name(&f))
                .and_then(|h| files.remove(h))
                .unwrap_or_default();
            paths.push(f.clone());
            found.push((paths, f));
        }
    }
    par_map(&found, |(paths, print)| read_unit(paths.clone(), print))
        .into_iter()
        .flatten()
        .collect()
}

/// None: something in it doesn't read the way Cargo writes it, so it's not ours to judge.
fn read_unit(paths: Vec<PathBuf>, print: &Path) -> Option<Unit> {
    let mut unit = Unit {
        paths,
        prints: Vec::new(),
        names: Vec::new(),
        deps: Vec::new(),
        used_ms: 0,
    };
    for e in fs::read_dir(print).ok()? {
        let e = e.ok()?;
        let m = e.metadata().ok()?;
        unit.used_ms = unit.used_ms.max(modified_ms(&m)?);
        let n = e.file_name().to_string_lossy().into_owned();
        if let Some(stem) = n.strip_suffix(".json") {
            // `lib-serde_json` is the piece called `serde_json`.
            unit.names.push(stem.replace('-', "_"));
            let json: serde_json::Value = serde_json::from_slice(&fs::read(e.path()).ok()?).ok()?;
            for dep in json.get("deps")?.as_array()? {
                unit.deps
                    .push((dep.get(1)?.as_str()?.to_string(), dep.get(3)?.as_u64()?));
            }
        } else if m.len() == 16
            && let Ok(hex) = fs::read_to_string(e.path())
            && let Ok(print) = u64::from_str_radix(&hex, 16)
        {
            unit.prints.push(print.swap_bytes());
        }
    }
    (!unit.names.is_empty()).then_some(unit)
}

/// Makes every piece as fresh as the newest one built with it.
fn spread(units: &mut [Unit]) {
    let mut by_print: HashMap<u64, Vec<usize>> = HashMap::new();
    for (n, u) in units.iter().enumerate() {
        for p in &u.prints {
            by_print.entry(*p).or_default().push(n);
        }
    }
    let made_from: Vec<Vec<usize>> = units
        .iter()
        .map(|u| {
            let of = |(dep, print): &(String, u64)| {
                by_print.get(print).cloned().unwrap_or_else(|| {
                    // Built again since, so the print moved on: every piece of that name counts.
                    let end = format!("_{}", dep.replace('-', "_"));
                    (0..units.len())
                        .filter(|&n| units[n].names.iter().any(|s| s.ends_with(&end)))
                        .collect()
                })
            };
            u.deps.iter().flat_map(of).collect()
        })
        .collect();
    let mut order: Vec<usize> = (0..units.len()).collect();
    order.sort_by_key(|&n| std::cmp::Reverse(units[n].used_ms));
    let mut seen = vec![false; units.len()];
    for n in order {
        let t = units[n].used_ms;
        let mut todo = vec![n];
        while let Some(n) = todo.pop() {
            if std::mem::replace(&mut seen[n], true) {
                continue; // reached from something newer
            }
            units[n].used_ms = units[n].used_ms.max(t);
            todo.extend(&made_from[n]);
        }
    }
}

/// The newest date in a folder: a build writes something new right inside.
fn session_ms(dir: &Path) -> i64 {
    fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| modified_ms(&e.metadata().ok()?))
        .chain(mtime_ms(dir))
        .max()
        .unwrap_or(i64::MAX)
}

/// When Cargo last built anything there.
pub fn newest(target: &Path) -> i64 {
    let mut found = Vec::new();
    for p in profiles(target) {
        found.extend(dirs(&p.join("incremental")));
        found.extend(dirs(&p.join(".fingerprint")));
        let units = dirs(&p.join("build"));
        found.extend(
            units
                .iter()
                .flat_map(|u| dirs(u))
                .map(|u| u.join("fingerprint")),
        );
    }
    found.retain(|p| p.is_dir());
    par_map(&found, |d| session_ms(d))
        .into_iter()
        .max()
        .unwrap_or(0)
}

/// The pieces last used before `before`. The programs themselves (`target/release/app`) are never among
/// them: someone may run one from there.
pub fn read(target: &Path, before: i64) -> Trim {
    let mut old: Vec<(Vec<PathBuf>, i64)> = Vec::new();
    for p in profiles(target) {
        let mut units = units(&p);
        spread(&mut units);
        old.extend(units.into_iter().map(|u| (u.paths, u.used_ms)));
        old.extend(dirs(&p.join("incremental")).into_iter().map(|d| {
            let t = session_ms(&d);
            (vec![d], t)
        }));
    }
    old.retain(|(_, t)| *t < before);
    let mut parts = par_map(&old, |(paths, used_ms)| Part {
        paths: paths.clone(),
        bytes: paths.iter().map(|p| bytes(p)).sum(),
        used_ms: *used_ms,
    });
    parts.sort_by_key(|p| p.used_ms);
    Trim {
        target: target.to_path_buf(),
        parts,
        before,
    }
}

fn bytes(p: &Path) -> u64 {
    match fs::symlink_metadata(p) {
        Ok(m) if m.is_dir() => size::reclaimable(p),
        Ok(m) => size::file(&m),
        Err(_) => 0,
    }
}

impl Trim {
    /// What goes: pieces unused since `before`.
    pub fn going(&self) -> &[Part] {
        let n = self.parts.partition_point(|p| p.used_ms < self.before);
        &self.parts[..n]
    }

    pub fn bytes(&self) -> u64 {
        self.going().iter().map(|p| p.bytes).sum()
    }

    /// The last use of the freshest piece that goes.
    pub fn used_ms(&self) -> i64 {
        self.going().last().map_or(0, |p| p.used_ms)
    }
}

/// Holds Cargo's own locks on every profile, so no build starts while pieces move. Err: one is running.
pub fn lock(target: &Path) -> Result<Vec<File>, String> {
    let mut held = Vec::new();
    for p in profiles(target) {
        for e in fs::read_dir(&p).into_iter().flatten().flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            if !(n.starts_with(".cargo") && n.ends_with("lock")) {
                continue;
            }
            let f = File::options()
                .read(true)
                .write(true)
                .open(e.path())
                .map_err(|e| format!("can't tell whether a build is running: {e}"))?;
            match f.try_lock() {
                Ok(()) => held.push(f),
                Err(fs::TryLockError::WouldBlock) => return Err("a build is running".into()),
                Err(fs::TryLockError::Error(e)) => {
                    return Err(format!("can't tell whether a build is running: {e}"));
                }
            }
        }
    }
    Ok(held)
}

/// Remembers folders' dates and gives them back: moving a piece out must not look like a build.
pub struct Dates(BTreeMap<PathBuf, std::time::SystemTime>);

impl Dates {
    pub fn of<'a>(base: &Path, paths: impl Iterator<Item = &'a PathBuf>) -> Dates {
        let mut d = BTreeMap::new();
        for p in paths.filter_map(|p| p.parent()) {
            for up in p.ancestors().take_while(|a| a.starts_with(base)) {
                if d.contains_key(up) {
                    break;
                }
                if let Ok(t) = fs::metadata(up).and_then(|m| m.modified()) {
                    d.insert(up.to_path_buf(), t);
                }
            }
        }
        Dates(d)
    }

    pub fn restore(self) {
        for (p, t) in self.0 {
            let _ = File::open(p).and_then(|f| f.set_modified(t));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_end_names() {
        assert_eq!(
            hash_of("libserde-0123456789abcdef.rlib"),
            Some("0123456789abcdef")
        );
        assert_eq!(
            hash_of("serde-json-0123456789abcdef"),
            hash_of("x-0123456789abcdef.d")
        );
        assert_eq!(hash_of("app"), None);
        assert_eq!(hash_of("app-release"), None);
    }

    fn unit(print: u64, deps: &[(&str, u64)], used_ms: i64) -> Unit {
        Unit {
            paths: Vec::new(),
            prints: vec![print],
            names: vec![format!("lib_c{print}")],
            deps: deps.iter().map(|(n, h)| ((*n).into(), *h)).collect(),
            used_ms,
        }
    }

    #[test]
    fn a_piece_is_as_fresh_as_what_was_built_with_it() {
        // app(9) <- c2(1) <- c3(1); c4(2) <- c5(1); c6 is named by a print that moved on.
        let mut u = [
            unit(3, &[], 1),
            unit(2, &[("c3", 3)], 1),
            unit(1, &[("c2", 2), ("c6", 99)], 9),
            unit(4, &[("c5", 5)], 2),
            unit(5, &[], 1),
            unit(6, &[], 1),
        ];
        spread(&mut u);
        assert_eq!(u.map(|u| u.used_ms), [9, 9, 9, 2, 2, 9]);
    }
}
