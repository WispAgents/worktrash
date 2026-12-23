//! Moving a folder to the system's Trash, and back.

use std::path::{Path, PathBuf};

use crate::trim;

/// The list of what a gathered folder holds, kept in it so it can be put back.
const LIST: &str = ".worktrash-parts";

/// What the folder in the Trash is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Shape {
    /// The folder itself.
    #[default]
    Whole,
    /// Old pieces of the build at `from`, gathered in one folder.
    Build,
    /// Things that belong together in `from`, gathered in one folder.
    Set,
}

/// A linked worktree in the Trash, and what makes it a checkout again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tree {
    pub common: PathBuf,
    pub head: String,
    pub branch: Option<String>,
    /// Our copy of git's record of it.
    pub record: PathBuf,
}

/// A folder in the Trash: where it was, and where it is now (None: the system didn't say, so only the
/// system can put it back).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Trashed {
    pub from: PathBuf,
    pub at: Option<PathBuf>,
    pub shape: Shape,
    /// The folder's own number and birth. The Trash gives a name away again once it's free.
    pub mark: Option<(u64, u64)>,
    pub tree: Option<Tree>,
}

/// Whether what we moved is still in the Trash.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum There {
    Yes,
    No,
    /// The system won't say.
    Unknown,
}

fn mark(p: &Path) -> std::io::Result<Option<(u64, u64)>> {
    let m = std::fs::symlink_metadata(p)?;
    let born = m
        .created()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| u64::try_from(d.as_nanos()).unwrap_or(0));
    #[cfg(unix)]
    let id = {
        use std::os::unix::fs::MetadataExt;
        m.ino()
    };
    #[cfg(not(unix))]
    let id = 0;
    Ok((id != 0 || born != 0).then_some((id, born)))
}

impl Trashed {
    pub fn there(&self) -> There {
        let Some(at) = &self.at else {
            return There::Unknown;
        };
        match mark(at) {
            Ok(m) if self.mark.is_none() || m == self.mark => There::Yes,
            Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => There::Unknown,
            // The Trash itself isn't there: its disk isn't connected, which says nothing.
            Err(_) if !at.parent().is_some_and(Path::is_dir) => There::Unknown,
            _ => There::No,
        }
    }

    /// Where it is, once we know it's really it.
    fn found(&self) -> Result<&Path, String> {
        let at = self.at.as_deref().ok_or(if cfg!(windows) {
            "put it back from the Recycle Bin"
        } else {
            "put it back from the Trash itself"
        })?;
        match self.there() {
            There::Yes => Ok(at),
            There::No => Err("it's no longer in the Trash".into()),
            There::Unknown if !at.parent().is_some_and(Path::is_dir) => {
                Err("the Trash it's in isn't there now (a disk that isn't connected?)".into())
            }
            There::Unknown => Err(
                "the system won't open the Trash for this program (Full Disk Access allows it)"
                    .into(),
            ),
        }
    }
}

/// Moves `path` to the Trash. Nothing is copied, so it's instant whatever the size, and the space comes
/// back when the Trash is emptied.
pub fn put(path: &Path) -> Result<Trashed, String> {
    let mark = mark(path).ok().flatten();
    // A test must never reach the real Trash, so it can name another folder.
    let at = match std::env::var_os("WORKTRASH_TRASH_DIR") {
        Some(dir) => Some(move_into(path, Path::new(&dir))?),
        None => system(path)?,
    };
    Ok(Trashed {
        from: path.to_path_buf(),
        at,
        mark,
        ..Trashed::default()
    })
}

/// Moves some of what's in `base` to the Trash as one folder called `name`: a thousand pieces would bury
/// everything else in there. All of them go or none.
pub fn put_parts(
    base: &Path,
    paths: &[PathBuf],
    name: &str,
    shape: Shape,
) -> Result<Trashed, String> {
    let dates = trim::Dates::of(base, paths.iter());
    let r = gather(base, paths, name)
        .and_then(|(room, moved)| put(&room).inspect_err(|_| scatter(base, &room, &moved)));
    dates.restore();
    r.map(|t| Trashed {
        from: base.to_path_buf(),
        shape,
        ..t
    })
}

fn gather(base: &Path, paths: &[PathBuf], name: &str) -> Result<(PathBuf, Vec<PathBuf>), String> {
    let why = |e: std::io::Error| e.to_string();
    let rel = paths
        .iter()
        .map(|p| p.strip_prefix(base).map(Path::to_path_buf))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    let list: Vec<&str> = rel
        .iter()
        .map(|p| p.to_str().filter(|s| !s.contains('\n')))
        .collect::<Option<_>>()
        .ok_or("a name in it can't be written down")?;
    let room = (1..1000)
        .map(|n| match n {
            1 => base.join(name),
            n => base.join(format!("{name} {n}")),
        })
        .find(|p| !p.exists())
        .ok_or("no free name")?;
    std::fs::create_dir(&room).map_err(why)?;
    let mut moved = Vec::new();
    let r = std::fs::write(room.join(LIST), list.join("\n")).and_then(|()| {
        for p in &rel {
            let to = room.join(p);
            std::fs::create_dir_all(to.parent().unwrap_or(&room))?;
            std::fs::rename(base.join(p), &to)?;
            moved.push(p.clone());
        }
        Ok(())
    });
    match r {
        Ok(()) => Ok((room, moved)),
        Err(e) => {
            scatter(base, &room, &moved);
            Err(why(e))
        }
    }
}

/// Moves gathered things back to where they were. The room goes only when all of them left it.
fn scatter(base: &Path, room: &Path, moved: &[PathBuf]) {
    let back = moved
        .iter()
        .filter(|p| std::fs::rename(room.join(p), base.join(p)).is_ok())
        .count();
    if back == moved.len() {
        let _ = std::fs::remove_dir_all(room);
    }
}

/// Puts a folder back where it was. Refuses when something is there again.
pub fn put_back(t: &Trashed) -> Result<(), String> {
    let at = t.found()?;
    // Made again, it would be a folder with nothing but this in it, beside the project's new name.
    // A worktree stands by itself, and some tools clear the empty folder around it.
    if let (Some(_), Some(up)) = (&t.tree, t.from.parent()) {
        std::fs::create_dir_all(up).map_err(|e| e.to_string())?;
    }
    if !t.from.parent().is_some_and(Path::is_dir) {
        return Err("the folder it was in isn't there any more".into());
    }
    if t.shape != Shape::Whole {
        return parts_back(t, at);
    }
    if t.from.exists() {
        return Err("there is a new folder in its place".into());
    }
    let dates = trim::Dates::of(t.from.parent().unwrap_or(&t.from), std::iter::once(&t.from));
    std::fs::rename(at, &t.from).map_err(|e| e.to_string())?;
    dates.restore();
    drop_note(at);
    Ok(())
}

fn parts_back(t: &Trashed, at: &Path) -> Result<(), String> {
    use std::path::Component;
    let list = std::fs::read_to_string(at.join(LIST))
        .map_err(|e| format!("its list can't be read: {e}"))?;
    let rel: Vec<PathBuf> = list.lines().map(PathBuf::from).collect();
    if !rel
        .iter()
        .all(|p| p.components().all(|c| matches!(c, Component::Normal(_))))
    {
        return Err("its list was changed".into());
    }
    // A piece built again since is newer than ours; anything else there again is someone's.
    if t.shape == Shape::Set
        && rel
            .iter()
            .any(|p| t.from.join(p).exists() && at.join(p).exists())
    {
        return Err("there is a new one in its place".into());
    }
    let _held = trim::lock(&t.from)?;
    let to: Vec<PathBuf> = rel.iter().map(|p| t.from.join(p)).collect();
    let dates = trim::Dates::of(&t.from, to.iter());
    for (rel, to) in rel.iter().zip(&to) {
        let from = at.join(rel);
        if to.exists() || !from.exists() {
            continue; // built again, or put back by an earlier try
        }
        std::fs::create_dir_all(to.parent().unwrap_or(&t.from))
            .and_then(|()| std::fs::rename(&from, to))
            .map_err(|e| e.to_string())?;
    }
    dates.restore();
    std::fs::remove_dir_all(at).map_err(|e| e.to_string())?;
    drop_note(at);
    Ok(())
}

/// Deletes a folder we moved to the Trash, and nothing else in there.
pub fn delete(t: &Trashed) -> Result<(), String> {
    let at = t
        .found()
        .map_err(|e| format!("{e}; empty the Trash to free its space"))?;
    std::fs::remove_dir_all(at).map_err(|e| e.to_string())?;
    drop_note(at);
    Ok(())
}

/// Linux keeps a note beside each folder in the Trash; it goes when the folder does.
fn drop_note(at: &Path) {
    if cfg!(all(unix, not(target_os = "macos")))
        && std::env::var_os("WORKTRASH_TRASH_DIR").is_none()
        && let (Some(name), Some(trash)) = (at.file_name(), at.parent().and_then(Path::parent))
    {
        let name = format!("{}.trashinfo", name.to_string_lossy());
        let _ = std::fs::remove_file(trash.join("info").join(name));
    }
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
