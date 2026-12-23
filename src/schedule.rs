//! Cleaning up by itself. The system's own scheduler starts us (launchd, systemd or the Task Scheduler):
//! nothing of ours keeps running in between.

use std::io::Write as _;
use std::path::Path;
#[cfg(unix)]
use std::path::PathBuf;
use std::process::{Command, Stdio};

use crate::config::{self, Config, Every};
use crate::sweep::{self, How, Item, Options};
use crate::{history, now_ms, size};

#[cfg(target_os = "macos")]
const LABEL: &str = "dev.trywisp.worktrash.schedule";

fn sh(cmd: &str, args: &[&str]) -> Result<String, String> {
    let out = Command::new(cmd)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("{cmd}: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        let e = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(format!("{cmd}: {e}"))
    }
}

/// What the scheduler must know to find what this terminal finds: where `git` and `gh` are, and where
/// the settings are when they were moved.
#[cfg(not(windows))]
fn environment() -> Vec<(&'static str, String)> {
    let mut path: Vec<String> = std::env::var("PATH")
        .unwrap_or_default()
        .split(':')
        .filter(|p| !p.is_empty())
        .map(String::from)
        .collect();
    for p in ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin", "/bin"] {
        if !path.iter().any(|q| q == p) {
            path.push(p.into());
        }
    }
    let mut env = vec![("PATH", path.join(":"))];
    for k in [
        "WORKTRASH_CONFIG_DIR",
        "XDG_CONFIG_HOME",
        "WORKTRASH_TRASH_DIR",
    ] {
        if let Ok(v) = std::env::var(k) {
            env.push((k, v));
        }
    }
    env
}

#[cfg(any(target_os = "macos", test))]
fn xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// A job for launchd. It runs at ten, or when the Mac wakes up after that.
#[cfg(any(target_os = "macos", test))]
fn plist(label: &str, exe: &str, every: Every, env: &[(&str, String)]) -> String {
    use std::fmt::Write as _;
    let key = |k: &str, n: u8| format!("<key>{k}</key><integer>{n}</integer>");
    let when = match every {
        Every::Day => String::new(),
        Every::Week => key("Weekday", 1),
        Every::Month => key("Day", 1),
    };
    let env = env.iter().fold(String::new(), |mut o, (k, v)| {
        let _ = write!(o, "<key>{k}</key><string>{}</string>", xml(v));
        o
    });
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
<plist version=\"1.0\"><dict>\n\
<key>Label</key><string>{label}</string>\n\
<key>ProgramArguments</key><array><string>{}</string><string>schedule</string><string>run</string></array>\n\
<key>StartCalendarInterval</key><dict>{when}{}{}</dict>\n\
<key>EnvironmentVariables</key><dict>{env}</dict>\n\
<key>ProcessType</key><string>Background</string>\n\
<key>LowPriorityIO</key><true/>\n\
</dict></plist>\n",
        xml(exe),
        key("Hour", 10),
        key("Minute", 0),
    )
}

/// Starts or stops the schedule in `c`. The settings themselves are saved by the caller.
pub fn apply(c: &Config) -> Result<(), String> {
    match c.schedule.every {
        Some(e) => {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            install(&exe, e)
        }
        None => remove(),
    }
}

#[cfg(target_os = "macos")]
fn job() -> Result<PathBuf, String> {
    let home = crate::home().ok_or("no home folder")?;
    Ok(home.join(format!("Library/LaunchAgents/{LABEL}.plist")))
}

#[cfg(target_os = "macos")]
fn install(exe: &Path, every: Every) -> Result<(), String> {
    let f = job()?;
    let exe = exe.to_str().ok_or("our own path can't be written down")?;
    remove()?;
    std::fs::create_dir_all(f.parent().unwrap_or(&f))
        .and_then(|()| std::fs::write(&f, plist(LABEL, exe, every, &environment())))
        .map_err(|e| format!("can't write {}: {e}", f.display()))?;
    let me = format!("gui/{}", sh("id", &["-u"])?);
    sh("launchctl", &["bootstrap", &me, &f.to_string_lossy()]).map(|_| ())
}

#[cfg(target_os = "macos")]
fn remove() -> Result<(), String> {
    let f = job()?;
    if !f.exists() {
        return Ok(());
    }
    // Not loaded is fine: it's the file that brings it back at the next login.
    let _ = sh(
        "launchctl",
        &["bootout", &format!("gui/{}/{LABEL}", sh("id", &["-u"])?)],
    );
    std::fs::remove_file(&f).map_err(|e| format!("can't remove {}: {e}", f.display()))
}

#[cfg(all(unix, not(target_os = "macos")))]
fn unit_dir() -> Result<PathBuf, String> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| crate::home().map(|h| h.join(".config")))
        .ok_or("no home folder")?;
    Ok(base.join("systemd/user"))
}

#[cfg(all(unix, not(target_os = "macos")))]
fn install(exe: &Path, every: Every) -> Result<(), String> {
    let dir = unit_dir()?;
    let exe = exe.to_str().ok_or("our own path can't be written down")?;
    // systemd reads `%` and `"` in a unit for itself.
    let quote = |s: &str| {
        format!(
            "\"{}\"",
            s.replace('\\', "\\\\")
                .replace('"', "\\\"")
                .replace('%', "%%")
        )
    };
    let env = environment().iter().fold(String::new(), |o, (k, v)| {
        o + "Environment=" + &quote(&format!("{k}={v}")) + "\n"
    });
    let service = format!(
        "[Unit]\nDescription=worktrash, by itself\n\n[Service]\nType=oneshot\n{env}ExecStart={} schedule run\n",
        quote(exe)
    );
    let timer = format!(
        "[Unit]\nDescription=worktrash, by itself\n\n[Timer]\nOnCalendar={}\nPersistent=true\n\n[Install]\nWantedBy=timers.target\n",
        match every {
            Every::Day => "*-*-* 10:00",
            Every::Week => "Mon *-*-* 10:00",
            Every::Month => "*-*-01 10:00",
        }
    );
    std::fs::create_dir_all(&dir)
        .and_then(|()| std::fs::write(dir.join("worktrash.service"), service))
        .and_then(|()| std::fs::write(dir.join("worktrash.timer"), timer))
        .map_err(|e| format!("can't write in {}: {e}", dir.display()))?;
    sh("systemctl", &["--user", "daemon-reload"])?;
    sh(
        "systemctl",
        &["--user", "enable", "--now", "worktrash.timer"],
    )
    .map(|_| ())
}

#[cfg(all(unix, not(target_os = "macos")))]
fn remove() -> Result<(), String> {
    let dir = unit_dir()?;
    if !dir.join("worktrash.timer").exists() {
        return Ok(());
    }
    sh(
        "systemctl",
        &["--user", "disable", "--now", "worktrash.timer"],
    )?;
    for f in ["worktrash.timer", "worktrash.service"] {
        std::fs::remove_file(dir.join(f)).map_err(|e| e.to_string())?;
    }
    sh("systemctl", &["--user", "daemon-reload"]).map(|_| ())
}

#[cfg(windows)]
fn install(exe: &Path, every: Every) -> Result<(), String> {
    let run = format!("\"{}\" schedule run", exe.display());
    let mut args = vec![
        "/Create",
        "/F",
        "/TN",
        "worktrash",
        "/ST",
        "10:00",
        "/TR",
        &run,
    ];
    args.extend(match every {
        Every::Day => ["/SC", "DAILY"].as_slice(),
        Every::Week => ["/SC", "WEEKLY", "/D", "MON"].as_slice(),
        Every::Month => ["/SC", "MONTHLY", "/D", "1"].as_slice(),
    });
    sh("schtasks", &args).map(|_| ())
}

#[cfg(windows)]
fn remove() -> Result<(), String> {
    if sh("schtasks", &["/Query", "/TN", "worktrash"]).is_err() {
        return Ok(());
    }
    sh("schtasks", &["/Delete", "/F", "/TN", "worktrash"]).map(|_| ())
}

/// One run: what it did, in a sentence. None: the disk has room enough, so it didn't look.
pub fn run() -> Result<Option<String>, String> {
    let c = config::load()?;
    let o = Options::new(&c, c.roots()?);
    if c.schedule.below > 0
        && let Some((free, total)) = o.roots.first().and_then(|r| crate::disk(r))
        && u128::from(free) * 100 >= u128::from(total) * u128::from(c.schedule.below)
    {
        return Ok(None);
    }
    let old_ms = sweep::days_ms(c.schedule.old_days);
    let o = Options { old_ms, ..o };
    let r = sweep::sweep(&o, &|_| {});
    let now = now_ms();
    let going: Vec<Item> = r
        .items
        .iter()
        .filter(|i| i.suggested(now, old_ms))
        // What can't come back only ever goes when a person says so.
        .filter(|i| !i.is_final())
        .cloned()
        .collect();
    let going = sweep::without_covered(going);
    let days = config::days(c.schedule.old_days);
    if !c.schedule.clean {
        let bytes: u64 = going.iter().map(|i| i.bytes).sum();
        return Ok(Some(if going.is_empty() {
            format!("Nothing unused for {days}.")
        } else {
            format!(
                "{} can go: {} unused for {days}. Open worktrash to pick.",
                size::human(bytes),
                folders(going.len())
            )
        }));
    }
    let batch = history::new_batch();
    let (mut n, mut bytes) = (0, 0);
    for i in &going {
        if sweep::remove(i, How::Trash, o.idle_ms, batch).is_ok() {
            sweep::forget(i);
            n += 1;
            bytes += i.bytes;
        }
    }
    Ok(Some(if n == 0 {
        format!("Nothing moved: nothing was unused for {days}.")
    } else {
        format!(
            "Moved {} to the Trash: {}. `worktrash undo` puts it back.",
            size::human(bytes),
            folders(n)
        )
    }))
}

fn folders(n: usize) -> String {
    format!("{n} folder{}", if n == 1 { "" } else { "s" })
}

/// A run started by the scheduler: nobody reads its output, so it says it with a notification.
pub fn run_and_tell() -> Result<(), String> {
    let said = run();
    match &said {
        Ok(None) => {}
        Ok(Some(s)) => {
            // A kept path that isn't there keeps nothing: a typo should show the first time.
            let c = config::load()?;
            let lost: Vec<_> = c.lost().map(|p| p.display().to_string()).collect();
            let s = if lost.is_empty() {
                s.clone()
            } else {
                format!("{s} You keep {}, but nothing is there.", lost.join(", "))
            };
            let _ = writeln!(std::io::stdout(), "{s}");
            if !s.starts_with("Nothing") {
                notify(&s);
            }
        }
        Err(e) => notify(&format!("The scheduled cleanup didn't run: {e}")),
    }
    said.map(|_| ())
}

fn notify(text: &str) {
    // Tests run the real program; they must not pop up on someone's screen.
    if std::env::var_os("WORKTRASH_TRASH_DIR").is_some() {
        return;
    }
    if cfg!(target_os = "macos") {
        // The text is an argument, never part of the script.
        let script =
            "on run a\ndisplay notification (item 1 of a) with title \"worktrash\"\nend run";
        let _ = sh("osascript", &["-e", script, text]);
    } else if cfg!(unix) {
        let _ = sh("notify-send", &["worktrash", text]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_job_says_when_and_escapes_what_it_holds() {
        let env = [("PATH", "/a&b:/bin".to_string())];
        let p = plist("l", "/Apps/<x>/worktrash", Every::Week, &env);
        assert!(p.contains("<string>/Apps/&lt;x&gt;/worktrash</string><string>schedule</string>"));
        assert!(p.contains("<key>PATH</key><string>/a&amp;b:/bin</string>"));
        assert!(p.contains("<key>Weekday</key><integer>1</integer><key>Hour</key>"));
        assert!(!plist("l", "x", Every::Day, &env).contains("Weekday"));
    }
}
