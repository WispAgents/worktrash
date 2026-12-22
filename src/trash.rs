//! Moving a folder to the system's Trash, and back.

use std::path::{Path, PathBuf};

/// A folder in the Trash: where it was, and where it is now (None: the system didn't say, so only the
/// system can put it back).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trashed {
    pub from: PathBuf,
    pub at: Option<PathBuf>,
}

/// Moves `path` to the Trash. Nothing is copied, so it's instant whatever the size, and the space comes
/// back when the Trash is emptied.
pub fn put(path: &Path) -> Result<Trashed, String> {
    // A test must never reach the real Trash, so it can name another folder.
    let at = match std::env::var_os("WORKTRASH_TRASH_DIR") {
        Some(dir) => Some(move_into(path, Path::new(&dir))?),
        None => system(path)?,
    };
    Ok(Trashed {
        from: path.to_path_buf(),
        at,
    })
}

/// Puts a folder back where it was. Refuses when something is there again.
pub fn put_back(t: &Trashed) -> Result<(), String> {
    let at = t.at.as_ref().ok_or("put it back from the Trash itself")?;
    if t.from.exists() {
        return Err("there is a new folder in its place".into());
    }
    if let Some(parent) = t.from.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    std::fs::rename(at, &t.from).map_err(|e| e.to_string())
}

/// Deletes a folder we moved to the Trash, and nothing else in there.
pub fn delete(t: &Trashed) -> Result<(), String> {
    let at = t.at.as_ref().ok_or("empty the Trash to free its space")?;
    std::fs::remove_dir_all(at).map_err(|e| e.to_string())
}

fn move_into(path: &Path, dir: &Path) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let name = path
        .file_name()
        .ok_or("it has no name")?
        .to_string_lossy()
        .into_owned();
    // Making the folder claims the name: of two moves at once, only one can.
    let mut to = None;
    for n in 1..10_000 {
        let p = match n {
            1 => dir.join(&name),
            n => dir.join(format!("{name} {n}")),
        };
        match std::fs::create_dir(&p) {
            Ok(()) => {
                to = Some(p);
                break;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.to_string()),
        }
    }
    let to = to.ok_or("the Trash is full of that name")?;
    // Windows doesn't move a folder over an empty one, as the others do.
    #[cfg(windows)]
    std::fs::remove_dir(&to).map_err(|e| e.to_string())?;
    std::fs::rename(path, &to).map_err(|e| {
        let _ = std::fs::remove_dir(&to);
        e.to_string()
    })?;
    Ok(to)
}

#[cfg(target_os = "macos")]
fn system(path: &Path) -> Result<Option<PathBuf>, String> {
    use objc2_foundation::{NSFileManager, NSString, NSURL};
    let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
    let mut at = None;
    NSFileManager::defaultManager()
        .trashItemAtURL_resultingItemURL_error(&url, Some(&mut at))
        .map_err(|e| e.localizedDescription().to_string())?;
    Ok(at
        .and_then(|u| u.path())
        .map(|p| PathBuf::from(p.to_string())))
}

/// The freedesktop.org Trash every Linux file manager reads: the folder in `files`, and a note of where
/// it came from in `info`.
#[cfg(all(unix, not(target_os = "macos")))]
fn system(path: &Path) -> Result<Option<PathBuf>, String> {
    let data = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| crate::home().map(|h| h.join(".local/share")))
        .ok_or("no home folder")?;
    let trash = data.join("Trash");
    let at = move_into(path, &trash.join("files"))
        .map_err(|e| format!("{e} (on another disk? --delete removes it for good)"))?;
    let info = trash.join("info");
    let name = at.file_name().unwrap_or_default().to_string_lossy();
    let when = std::process::Command::new("date")
        .arg("+%Y-%m-%dT%H:%M:%S")
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default();
    let note = format!(
        "[Trash Info]\nPath={}\nDeletionDate={when}\n",
        percent(&path.to_string_lossy())
    );
    std::fs::create_dir_all(&info)
        .and_then(|()| std::fs::write(info.join(format!("{name}.trashinfo")), note))
        .map_err(|e| e.to_string())?;
    Ok(Some(at))
}

#[cfg(all(unix, not(target_os = "macos")))]
fn percent(s: &str) -> String {
    use std::fmt::Write as _;
    s.bytes().fold(String::new(), |mut o, b| {
        if b.is_ascii_alphanumeric() || b"/-_.~".contains(&b) {
            o.push(b as char);
        } else {
            let _ = write!(o, "%{b:02X}");
        }
        o
    })
}

/// The Recycle Bin. Windows doesn't say where a folder lands in it.
#[cfg(windows)]
#[allow(unsafe_code, reason = "the one Windows call that recycles")]
fn system(path: &Path) -> Result<Option<PathBuf>, String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Shell::{
        FO_DELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT,
        FOF_WANTNUKEWARNING, SHFILEOPSTRUCTW, SHFileOperationW,
    };
    // A list of paths, each ended by a zero, ended by one more.
    let from: Vec<u16> = path.as_os_str().encode_wide().chain([0, 0]).collect();
    let flags =
        FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT | FOF_WANTNUKEWARNING;
    let mut op = SHFILEOPSTRUCTW {
        hwnd: std::ptr::null_mut(),
        wFunc: FO_DELETE,
        pFrom: from.as_ptr(),
        pTo: std::ptr::null(),
        #[allow(
            clippy::cast_possible_truncation,
            reason = "the flags all fit in 16 bits"
        )]
        fFlags: flags as u16,
        fAnyOperationsAborted: 0,
        hNameMappings: std::ptr::null_mut(),
        lpszProgressTitle: std::ptr::null(),
    };
    // SAFETY: `op` and the zero-ended path it points to both live through the call.
    let code = unsafe { SHFileOperationW(&raw mut op) };
    if code != 0 || op.fAnyOperationsAborted != 0 || path.exists() {
        return Err(format!("Windows couldn't recycle it (code {code})"));
    }
    Ok(None)
}
