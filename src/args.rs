//! The command line's flags.

use std::path::PathBuf;

use worktrash::rules::Kind;

const HELP: &str = "worktrash: what your work left on disk and can be made again

USAGE
  worktrash [PATH...] [OPTIONS]

Looks through PATH (default: your home folder) for finished git worktrees, node_modules and its like in
other languages, old builds and caches. In a terminal it opens a picker: choose, press enter, and they
move to the Trash.

LOOK
  --list           print the list instead of opening the picker
  --all            list everything, also what's recent, in use or holds work
  --only <KINDS>   only these, comma separated: worktrees, deps, builds, caches
  --old <DAYS>     dependencies, builds and caches unused for this long will go (default: 30)
  --idle <DAYS>    anything touched more recently is in use and stays (default: 1)
  --depth <N>      how deep to look (default: 8)
  --json           print JSON
  --app            open the window instead

CLEAN
  --clean          move everything marked `will go` to the Trash (asks first)
  --delete         delete for good instead of using the Trash
  -y, --yes        don't ask (needed when not in a terminal)
  --branches       also delete a removed worktree's branch when the default branch has all its commits

  -h, --help       this help
  -V, --version    the version";

#[allow(
    clippy::struct_excessive_bools,
    reason = "one field per command-line flag"
)]
pub struct Args {
    pub roots: Vec<PathBuf>,
    pub only: Vec<Kind>,
    pub list: bool,
    pub all: bool,
    pub json: bool,
    pub app: bool,
    pub clean: bool,
    pub delete: bool,
    pub yes: bool,
    pub branches: bool,
    pub idle_days: f64,
    pub old_days: f64,
    pub depth: usize,
}

pub fn parse(args: impl Iterator<Item = String>) -> Result<Args, String> {
    let mut a = Args {
        roots: Vec::new(),
        only: Kind::ALL.to_vec(),
        list: false,
        all: false,
        json: false,
        app: false,
        clean: false,
        delete: false,
        yes: false,
        branches: false,
        idle_days: 1.0,
        old_days: 30.0,
        depth: 8,
    };
    let mut it = args;
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--list" => a.list = true,
            "--all" => a.all = true,
            "--json" => a.json = true,
            "--app" => a.app = true,
            "--clean" => a.clean = true,
            "--delete" => a.delete = true,
            "-y" | "--yes" => a.yes = true,
            "--branches" => a.branches = true,
            "--only" => a.only = kinds(&value(&mut it, "--only", "a kind")?)?,
            "--idle" => a.idle_days = days(&value(&mut it, "--idle", "a number of days")?)?,
            "--old" => a.old_days = days(&value(&mut it, "--old", "a number of days")?)?,
            "--depth" => {
                let v = value(&mut it, "--depth", "a number")?;
                a.depth = v
                    .parse()
                    .map_err(|_| format!("--depth: not a number: {v}"))?;
            }
            "-h" | "--help" => {
                println!("{HELP}");
                std::process::exit(0);
            }
            "-V" | "--version" => {
                println!("worktrash {}", env!("CARGO_PKG_VERSION"));
                std::process::exit(0);
            }
            s if s.starts_with('-') => return Err(format!("unknown option {s} (see --help)")),
            p => a.roots.push(PathBuf::from(p)),
        }
    }
    // `--all` asks to see everything, which the picker does by itself; as a flag it means the list.
    a.list |= a.all;
    if a.roots.is_empty() {
        a.roots
            .push(worktrash::home().ok_or("no home folder: pass a path to scan")?);
    }
    match a.roots.iter().find(|r| !r.is_dir()) {
        Some(r) => Err(format!("not a folder: {}", r.display())),
        None => Ok(a),
    }
}

fn value(it: &mut impl Iterator<Item = String>, flag: &str, what: &str) -> Result<String, String> {
    it.next().ok_or(format!("{flag} needs {what}"))
}

fn days(v: &str) -> Result<f64, String> {
    v.parse()
        .ok()
        .filter(|d: &f64| d.is_finite() && *d >= 0.0)
        .ok_or(format!("not a number of days: {v}"))
}

fn kinds(v: &str) -> Result<Vec<Kind>, String> {
    v.split(',')
        .map(|k| {
            Kind::from_id(k.trim()).ok_or_else(|| {
                format!("--only: no such kind: {k} (there is {})", crate::kind_ids())
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(v: &[&str]) -> Result<Args, String> {
        parse(v.iter().map(|s| (*s).to_string()).chain([".".to_string()]))
    }

    #[test]
    fn only_takes_a_list_of_kinds() {
        assert!(p(&["--only", "deps,builds"]).is_ok_and(|a| a.only == [Kind::Deps, Kind::Build]));
        assert!(p(&["--only", "photos"]).is_err_and(|e| e.contains("worktrees, deps")));
    }

    #[test]
    fn days_are_days() {
        assert!(p(&["--old", "7"]).is_ok_and(|a| (a.old_days - 7.0).abs() < 0.01));
        for bad in ["-3", "soon", "NaN", "inf"] {
            assert!(p(&["--old", bad]).is_err(), "{bad}");
        }
    }
}
