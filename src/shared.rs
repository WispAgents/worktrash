//! What every project shares: package managers' download caches, simulators, emulators. Only looked at
//! when asked, because emptying one slows down all your projects at once.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::folders::{self, Folder, SMALLEST};
use crate::rules::{Kind, Rule};
use crate::sweep::{Can, Item, Source};
use crate::{mtime_ms, par_map, size};

/// Things that only make sense together, in one folder that stays.
#[derive(Debug, Clone)]
pub struct Set {
    pub base: PathBuf,
    pub paths: Vec<PathBuf>,
    pub touched_ms: i64,
}

const fn rule(tech: &'static str, back: &'static str) -> Rule {
    Rule {
        dirs: &[],
        beside: &[],
        inside: &[],
        kind: Kind::Shared,
        tech,
        back,
        common_word: false,
    }
}

const FILLS: &str = "fills up again as you install";
const BROWSERS: &str = "npx playwright install";

/// Folders that hold only copies of what can be downloaded again, under the home folder. Left out on
/// purpose: `~/.m2/repository` and Go's modules (one holds what you installed by hand, the other is
/// read-only and `go clean -modcache` is the way), and models, which may be your own.
static CACHES: &[(&str, Rule)] = &[
    (".npm/_cacache", rule("npm cache", FILLS)),
    (".npm/_npx", rule("npx cache", FILLS)),
    (".cache/yarn", rule("Yarn cache", FILLS)),
    ("Library/Caches/Yarn", rule("Yarn cache", FILLS)),
    (".yarn/berry/cache", rule("Yarn cache", FILLS)),
    ("Library/pnpm/store", rule("pnpm store", FILLS)),
    (".local/share/pnpm/store", rule("pnpm store", FILLS)),
    ("AppData/Local/pnpm/store", rule("pnpm store", FILLS)),
    (".bun/install/cache", rule("Bun cache", FILLS)),
    (".cache/uv", rule("uv cache", FILLS)),
    ("AppData/Local/uv/cache", rule("uv cache", FILLS)),
    (".cache/pip", rule("pip cache", FILLS)),
    ("Library/Caches/pip", rule("pip cache", FILLS)),
    ("AppData/Local/pip/cache", rule("pip cache", FILLS)),
    (".cargo/registry/cache", rule("Cargo downloads", FILLS)),
    (".cargo/registry/src", rule("Cargo sources", FILLS)),
    (".gradle/caches", rule("Gradle cache", FILLS)),
    (".nuget/packages", rule("NuGet packages", FILLS)),
    ("Library/Caches/Homebrew", rule("Homebrew downloads", FILLS)),
    ("Library/Caches/CocoaPods", rule("CocoaPods cache", FILLS)),
    (
        "Library/Caches/ms-playwright",
        rule("Playwright browsers", BROWSERS),
    ),
    (
        ".cache/ms-playwright",
        rule("Playwright browsers", BROWSERS),
    ),
    (
        ".cache/puppeteer",
        rule("Puppeteer browsers", "npx puppeteer browsers install"),
    ),
];

static DEVICE_SUPPORT: Rule = rule(
    "iOS device support",
    "plug the device in: Xcode copies it again",
);
static IMAGE: Rule = rule("Android system image", "sdkmanager");
static EMULATOR: Rule = rule("Android emulator", "make a new one in Android Studio");
static SIMULATOR: Rule = rule("iOS simulator", "add a new one in Xcode");

/// Tells `add` about each one found under `home`.
pub fn look(home: &Path, idle_ms: i64, now: i64, add: &(dyn Fn(Item) + Sync)) {
    let mut found: Vec<(PathBuf, &'static Rule, String)> = CACHES
        .iter()
        .map(|(p, r)| (home.join(p), r, r.tech.to_string()))
        .collect();
    let xcode = home.join("Library/Developer/Xcode/iOS DeviceSupport");
    found.extend(subdirs(&xcode).into_iter().map(|p| {
        let n = format!("iOS {}", name(&p));
        (p, &DEVICE_SUPPORT, n)
    }));
    par_map(&found, |(p, r, name)| {
        if let Some(f) = folder(p, r) {
            add(item(f, name.clone(), now, idle_ms));
        }
    });
    android(home, idle_ms, now, add);
    simulators(home, now, add);
}

/// A cache folder worth a line. A link points at someone's other disk: not ours to follow.
fn folder(p: &Path, rule: &'static Rule) -> Option<Folder> {
    if !std::fs::symlink_metadata(p).is_ok_and(|m| m.is_dir()) {
        return None;
    }
    let bytes = size::reclaimable(p);
    let touched_ms = folders::touched_ms(p);
    (bytes >= SMALLEST).then(|| Folder {
        path: p.to_path_buf(),
        rule,
        project: p.to_path_buf(),
        repo: None,
        bytes,
        used_ms: touched_ms,
        touched_ms,
        holds: None,
    })
}

fn item(f: Folder, name: String, now: i64, idle_ms: i64) -> Item {
    let used = now - f.used_ms < idle_ms;
    Item {
        kind: Kind::Shared,
        path: f.path.clone(),
        name,
        tech: f.rule.tech,
        bytes: f.bytes,
        used_ms: f.used_ms,
        can: if used { Can::InUse } else { Can::Go },
        why: if used { "in use".into() } else { String::new() },
        back: f.rule.back.into(),
        kept: false,
        source: Source::Folder(f),
    }
}

fn subdirs(p: &Path) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(p) else {
        return Vec::new();
    };
    rd.flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.path())
        .collect()
}

fn name(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// An emulator that's running holds locks in its folder.
fn runs(avd: &Path) -> bool {
    subdirs(avd)
        .iter()
        .any(|d| d.extension().is_some_and(|e| e == "lock"))
}

fn android(home: &Path, idle_ms: i64, now: i64, add: &(dyn Fn(Item) + Sync)) {
    let env = |k: &str| {
        std::env::var_os(k)
            .map(PathBuf::from)
            .filter(|p| p.is_dir())
    };
    let base = env("ANDROID_AVD_HOME").unwrap_or_else(|| home.join(".android/avd"));
    let mut images_used: Vec<(String, String)> = Vec::new();
    for avd in subdirs(&base) {
        let Some(who) = name(&avd).strip_suffix(".avd").map(String::from) else {
            continue;
        };
        let config = std::fs::read_to_string(avd.join("config.ini")).unwrap_or_default();
        for l in config.lines().filter(|l| l.starts_with("image.sysdir")) {
            if let Some((_, v)) = l.split_once('=') {
                let v = v.trim().trim_end_matches(['/', '\\']).replace('\\', "/");
                images_used.push((v, who.clone()));
            }
        }
        let bytes = size::reclaimable(&avd);
        if bytes < SMALLEST {
            continue;
        }
        let ini = base.join(format!("{who}.ini"));
        let touched_ms = folders::touched_ms(&avd);
        let running = runs(&avd);
        add(Item {
            kind: Kind::Shared,
            path: avd.clone(),
            name: who.replace('_', " "),
            tech: EMULATOR.tech,
            bytes,
            used_ms: touched_ms,
            can: if running { Can::Stay } else { Can::Ask },
            why: if running {
                "running".into()
            } else {
                "the apps and data in it go too".into()
            },
            back: EMULATOR.back.into(),
            kept: false,
            source: Source::Set(Set {
                paths: std::iter::once(avd)
                    .chain(ini.is_file().then_some(ini))
                    .collect(),
                base: base.clone(),
                touched_ms,
            }),
        });
    }
    let sdk = env("ANDROID_HOME")
        .or_else(|| env("ANDROID_SDK_ROOT"))
        .or_else(|| {
            [
                "Library/Android/sdk",
                "Android/Sdk",
                "AppData/Local/Android/Sdk",
            ]
            .iter()
            .map(|p| home.join(p))
            .find(|p| p.is_dir())
        });
    let Some(sdk) = sdk else { return };
    let images: Vec<PathBuf> = subdirs(&sdk.join("system-images"))
        .iter()
        .flat_map(|api| subdirs(api))
        .flat_map(|tag| subdirs(&tag))
        .collect();
    par_map(&images, |p| {
        let Some(f) = folder(p, &IMAGE) else { return };
        let rel = p
            .strip_prefix(&sdk)
            .unwrap_or(p)
            .to_string_lossy()
            .replace('\\', "/");
        let by = images_used.iter().find(|(i, _)| *i == rel);
        let title = rel.trim_start_matches("system-images/").replace('/', " ");
        let mut i = item(f, title, now, idle_ms);
        i.back = format!("sdkmanager \"{}\"", rel.replace('/', ";"));
        if let Some((_, who)) = by {
            i.can = Can::Ask;
            i.why = format!("the emulator {} runs on it", who.replace('_', " "));
        }
        add(i);
    });
}

fn simctl(args: &[&str]) -> Result<Vec<u8>, String> {
    let run = |dir: Option<&str>| {
        let mut c = Command::new("xcrun");
        if let Some(d) = dir {
            c.env("DEVELOPER_DIR", d);
        }
        c.arg("simctl")
            .args(args)
            .stdin(Stdio::null())
            .output()
            .map_err(|e| format!("xcrun: {e}"))
    };
    let mut out = run(None)?;
    // The command line tools have no `simctl`; Xcode may still be there, only not the one selected.
    let xcode = "/Applications/Xcode.app/Contents/Developer";
    if !out.status.success()
        && String::from_utf8_lossy(&out.stderr).contains("unable to find utility")
        && Path::new(xcode).is_dir()
    {
        out = run(Some(xcode))?;
    }
    if out.status.success() {
        Ok(out.stdout)
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

fn simulators(home: &Path, now: i64, add: &(dyn Fn(Item) + Sync)) {
    let base = home.join("Library/Developer/CoreSimulator/Devices");
    // Without Xcode, asking for `simctl` opens a window that offers to install it.
    if !cfg!(target_os = "macos") || subdirs(&base).is_empty() {
        return;
    }
    let Some(all) = simctl(&["list", "devices", "-j"])
        .ok()
        .and_then(|o| serde_json::from_slice::<serde_json::Value>(&o).ok())
    else {
        return;
    };
    let mut found = Vec::new();
    for (runtime, list) in all["devices"].as_object().into_iter().flatten() {
        // `com.apple.CoreSimulator.SimRuntime.iOS-26-1`
        let os = runtime.rsplit('.').next().unwrap_or_default();
        let os = os.replacen('-', " ", 1).replace('-', ".");
        for d in list.as_array().into_iter().flatten() {
            let s = |k: &str| d[k].as_str().unwrap_or_default().to_string();
            let dir = base.join(s("udid"));
            if !s("udid").is_empty() && dir.is_dir() {
                let ok = d["isAvailable"].as_bool().unwrap_or(true);
                found.push((
                    s("udid"),
                    format!("{}, {os}", s("name")),
                    s("state"),
                    ok,
                    dir,
                ));
            }
        }
    }
    par_map(&found, |(id, name, state, available, dir)| {
        let bytes = size::disk_usage(dir);
        // A device nobody started takes a few MB.
        if bytes < 20 * SMALLEST {
            return;
        }
        let (can, why) = match (state.as_str(), available) {
            ("Shutdown", false) => (Can::Go, "can't start: its system isn't installed"),
            ("Shutdown", true) => (Can::Ask, "the apps and data in it go too"),
            _ => (Can::Stay, "running"),
        };
        add(Item {
            kind: Kind::Shared,
            path: dir.clone(),
            name: name.clone(),
            tech: SIMULATOR.tech,
            bytes,
            used_ms: mtime_ms(&dir.join("data"))
                .into_iter()
                .chain(mtime_ms(&dir.join("device.plist")))
                .max()
                .unwrap_or(now),
            can,
            why: why.into(),
            back: SIMULATOR.back.into(),
            kept: false,
            source: Source::Simulator(id.clone()),
        });
    });
}

/// Deletes a simulator the way Xcode does. It never goes through the Trash.
pub fn delete_simulator(id: &str) -> Result<(), String> {
    let all = simctl(&["list", "devices", "-j"])?;
    let all: serde_json::Value = serde_json::from_slice(&all).map_err(|e| e.to_string())?;
    let state = all["devices"]
        .as_object()
        .into_iter()
        .flat_map(|o| o.values())
        .flat_map(|l| l.as_array().into_iter().flatten())
        .find(|d| d["udid"] == id)
        .map(|d| d["state"].clone());
    match state {
        None => Err("it's gone already".into()),
        Some(s) if s == "Shutdown" => simctl(&["delete", id]).map(|_| ()),
        Some(_) => Err("it's running".into()),
    }
}

/// Whether an emulator started since the scan.
pub fn set_busy(s: &Set) -> Option<&'static str> {
    let avd = s.paths.first()?;
    if runs(avd) {
        Some("it's running")
    } else if folders::touched_ms(avd) > s.touched_ms {
        Some("used since the scan")
    } else {
        None
    }
}
