//! Which folders a tool can make again, in every language we know. A name alone is never enough: a
//! folder counts only next to the project file that rebuilds it (`node_modules` beside `package.json`),
//! or with that tool's own signature inside (`pyvenv.cfg`, `.rustc_info.json`).
//!
//! Before anything is listed, git has its say too (see `folders.rs`): a folder with a tracked file in it
//! is source, not output.

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    Worktree,
    Deps,
    Build,
    /// Old pieces of a build that's still in use (see `trim.rs`).
    Trim,
    Cache,
    /// What all projects share (see `shared.rs`). Only looked for when asked.
    Shared,
}

impl Kind {
    pub const ALL: [Kind; 6] = [
        Kind::Worktree,
        Kind::Deps,
        Kind::Build,
        Kind::Trim,
        Kind::Cache,
        Kind::Shared,
    ];
    /// What's looked for unless told otherwise.
    pub const USUAL: [Kind; 5] = [
        Kind::Worktree,
        Kind::Deps,
        Kind::Build,
        Kind::Trim,
        Kind::Cache,
    ];

    /// The name people read.
    pub fn title(self) -> &'static str {
        match self {
            Kind::Worktree => "Worktrees",
            Kind::Deps => "Dependencies",
            Kind::Build => "Builds",
            Kind::Trim => "Old build parts",
            Kind::Cache => "Caches",
            Kind::Shared => "Shared caches",
        }
    }

    /// The name `--only` and `--json` use.
    pub fn id(self) -> &'static str {
        match self {
            Kind::Worktree => "worktrees",
            Kind::Deps => "deps",
            Kind::Build => "builds",
            Kind::Trim => "trims",
            Kind::Cache => "caches",
            Kind::Shared => "shared",
        }
    }

    pub fn from_id(s: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.id() == s)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rule {
    /// The folder's name.
    pub dirs: &'static [&'static str],
    /// One of these sits beside it (`*.csproj` matches by ending). Empty: `inside` alone decides.
    pub beside: &'static [&'static str],
    /// One of these sits inside it. Empty: not asked.
    pub inside: &'static [&'static str],
    pub kind: Kind,
    pub tech: &'static str,
    /// What makes it again.
    pub back: &'static str,
    /// The name is a common word (`build`, `bin`): it counts only when git ignores it.
    pub common_word: bool,
}

const fn rule(
    dirs: &'static [&'static str],
    beside: &'static [&'static str],
    kind: Kind,
    tech: &'static str,
    back: &'static str,
) -> Rule {
    Rule {
        dirs,
        beside,
        inside: &[],
        kind,
        tech,
        back,
        common_word: false,
    }
}

const fn common(r: Rule) -> Rule {
    Rule {
        common_word: true,
        ..r
    }
}

const fn holding(r: Rule, inside: &'static [&'static str]) -> Rule {
    Rule { inside, ..r }
}

const GRADLE: &[&str] = &[
    "build.gradle",
    "build.gradle.kts",
    "settings.gradle",
    "settings.gradle.kts",
];
const PYTHON: &[&str] = &[
    "pyproject.toml",
    "setup.py",
    "setup.cfg",
    "requirements.txt",
    "tox.ini",
    "noxfile.py",
    "Pipfile",
];
const DOTNET: &[&str] = &["*.csproj", "*.fsproj", "*.vbproj"];
const TERRAFORM: &[&str] = &["*.tf", "*.tofu"];

/// First match wins, so a name shared by two tools lists the stricter one first.
pub const RULES: &[Rule] = &[
    // JavaScript
    rule(
        &["node_modules"],
        &["package.json"],
        Kind::Deps,
        "Node",
        "npm install",
    ),
    rule(
        &["bower_components"],
        &["bower.json"],
        Kind::Deps,
        "Bower",
        "bower install",
    ),
    rule(
        &[
            ".next",
            ".nuxt",
            ".output",
            ".svelte-kit",
            ".astro",
            ".vercel",
            ".docusaurus",
            ".expo",
        ],
        &["package.json"],
        Kind::Build,
        "Node",
        "npm run build",
    ),
    rule(
        &[
            ".turbo",
            ".parcel-cache",
            ".angular",
            ".vite",
            ".nx",
            ".rollup.cache",
            ".nyc_output",
            ".wrangler",
        ],
        &["package.json"],
        Kind::Cache,
        "Node",
        "fills up again by itself",
    ),
    // Rust
    rule(
        &["target"],
        &["Cargo.toml"],
        Kind::Build,
        "Rust",
        "cargo build",
    ),
    // Java, Kotlin, Scala, Clojure, Android
    rule(
        &["target"],
        &["pom.xml"],
        Kind::Build,
        "Maven",
        "mvn package",
    ),
    rule(
        &["target"],
        &["build.sbt", "plugins.sbt"],
        Kind::Build,
        "Scala",
        "sbt compile",
    ),
    rule(
        &["target"],
        &["project.clj"],
        Kind::Build,
        "Clojure",
        "lein compile",
    ),
    rule(
        &["build", ".cxx"],
        GRADLE,
        Kind::Build,
        "Gradle",
        "gradle build",
    ),
    rule(
        &[".gradle"],
        GRADLE,
        Kind::Cache,
        "Gradle",
        "fills up again by itself",
    ),
    // Swift, Objective-C
    rule(
        &[".build"],
        &["Package.swift"],
        Kind::Build,
        "Swift",
        "swift build",
    ),
    rule(
        &["Pods"],
        &["Podfile"],
        Kind::Deps,
        "CocoaPods",
        "pod install",
    ),
    common(rule(
        &["DerivedData", "build"],
        &["*.xcodeproj", "*.xcworkspace", "Podfile"],
        Kind::Build,
        "Xcode",
        "build in Xcode",
    )),
    rule(
        &["Carthage"],
        &["Cartfile"],
        Kind::Deps,
        "Carthage",
        "carthage bootstrap",
    ),
    // Dart, Flutter
    rule(
        &["build"],
        &["pubspec.yaml"],
        Kind::Build,
        "Flutter",
        "flutter build",
    ),
    rule(
        &[".dart_tool"],
        &["pubspec.yaml"],
        Kind::Cache,
        "Dart",
        "dart pub get",
    ),
    // Python (virtual environments are told by `pyvenv.cfg`, whatever their name: see `signature`)
    rule(&[".tox", ".nox"], PYTHON, Kind::Deps, "Python", "tox"),
    rule(
        &[
            ".mypy_cache",
            ".pytest_cache",
            ".ruff_cache",
            ".hypothesis",
            ".ipynb_checkpoints",
        ],
        &[],
        Kind::Cache,
        "Python",
        "fills up again by itself",
    ),
    common(rule(
        &["build", "dist"],
        PYTHON,
        Kind::Build,
        "Python",
        "python -m build",
    )),
    // PHP, Ruby, Go
    holding(
        rule(
            &["vendor"],
            &["composer.json"],
            Kind::Deps,
            "PHP",
            "composer install",
        ),
        &["autoload.php"],
    ),
    holding(
        rule(&["vendor"], &["go.mod"], Kind::Deps, "Go", "go mod vendor"),
        &["modules.txt"],
    ),
    common(holding(
        rule(
            &["vendor"],
            &["Gemfile"],
            Kind::Deps,
            "Ruby",
            "bundle install",
        ),
        &["bundle"],
    )),
    // .NET
    holding(
        rule(&["obj"], DOTNET, Kind::Build, ".NET", "dotnet build"),
        &["project.assets.json", "Debug", "Release"],
    ),
    common(rule(&["bin"], DOTNET, Kind::Build, ".NET", "dotnet build")),
    // Elixir, Erlang, OCaml, Haskell, Elm, Gleam
    rule(
        &["_build"],
        &["mix.exs"],
        Kind::Build,
        "Elixir",
        "mix compile",
    ),
    rule(
        &["deps"],
        &["mix.exs"],
        Kind::Deps,
        "Elixir",
        "mix deps.get",
    ),
    rule(
        &["_build"],
        &["rebar.config"],
        Kind::Build,
        "Erlang",
        "rebar3 compile",
    ),
    rule(
        &["_build"],
        &["dune-project"],
        Kind::Build,
        "OCaml",
        "dune build",
    ),
    rule(
        &["dist-newstyle", ".stack-work"],
        &["*.cabal", "stack.yaml", "cabal.project"],
        Kind::Build,
        "Haskell",
        "cabal build",
    ),
    rule(
        &["elm-stuff"],
        &["elm.json"],
        Kind::Cache,
        "Elm",
        "elm make",
    ),
    rule(
        &["build"],
        &["gleam.toml"],
        Kind::Build,
        "Gleam",
        "gleam build",
    ),
    // Zig, C and C++
    rule(
        &["zig-out"],
        &["build.zig"],
        Kind::Build,
        "Zig",
        "zig build",
    ),
    rule(
        &[".zig-cache", "zig-cache"],
        &["build.zig"],
        Kind::Cache,
        "Zig",
        "zig build",
    ),
    // Infrastructure
    rule(
        &[".terraform"],
        TERRAFORM,
        Kind::Deps,
        "Terraform",
        "terraform init",
    ),
    // Games
    rule(
        &["Library"],
        &["ProjectSettings"],
        Kind::Cache,
        "Unity",
        "open it in Unity",
    ),
    rule(
        &[".godot"],
        &["project.godot"],
        Kind::Cache,
        "Godot",
        "open it in Godot",
    ),
    rule(
        &["Intermediate", "DerivedDataCache"],
        &["*.uproject"],
        Kind::Build,
        "Unreal",
        "build in Unreal",
    ),
    // Last: words any web project uses for its output.
    common(rule(
        &["dist", "build", "out", "coverage", "storybook-static"],
        &["package.json"],
        Kind::Build,
        "Node",
        "npm run build",
    )),
];

const RUST_ANYWHERE: Rule = rule(&[], &[], Kind::Build, "Rust", "cargo build");
const VENV: Rule = rule(&[], &[], Kind::Deps, "Python", "pip install");
const CMAKE: Rule = rule(&[], &[], Kind::Build, "CMake", "cmake --build");

/// The rule for a folder called `name` whose parent holds `siblings`.
pub fn by_name(name: &str, siblings: &[String]) -> impl Iterator<Item = &'static Rule> {
    RULES.iter().filter(move |r| {
        r.dirs.contains(&name)
            && (r.beside.is_empty() || siblings.iter().any(|s| r.beside.iter().any(|b| fits(b, s))))
    })
}

/// All a virtual environment holds. One made inside a project's own folder has the project in it too.
const VENV_HOLDS: &[&str] = &[
    "pyvenv.cfg",
    "bin",
    "lib",
    "lib64",
    "include",
    "share",
    "etc",
    "man",
    "Scripts",
    "Lib",
    "Include",
    ".gitignore",
    ".lock",
    ".DS_Store",
    "CACHEDIR.TAG",
];

/// The rule for a folder that shows what it is by what it holds, whatever it's called: a shared Cargo
/// target dir, a virtual environment, an out-of-source `CMake` build.
pub fn signature(entries: &[String]) -> Option<&'static Rule> {
    let has = |n: &str| entries.iter().any(|e| e == n);
    if [".git", "src", "Cargo.toml", "CMakeLists.txt"]
        .into_iter()
        .any(has)
    {
        None // a project built in its own folder
    } else if has(".rustc_info.json") {
        Some(&RUST_ANYWHERE)
    } else if has("pyvenv.cfg") && entries.iter().all(|e| VENV_HOLDS.contains(&e.as_str())) {
        Some(&VENV)
    } else if has("CMakeCache.txt") {
        Some(&CMAKE)
    } else {
        None
    }
}

fn fits(pattern: &str, name: &str) -> bool {
    match pattern.strip_prefix('*') {
        Some(end) => name.len() > end.len() && name.ends_with(end),
        None => name == pattern,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| (*s).to_string()).collect()
    }

    fn tech(name: &str, siblings: &[&str]) -> Option<&'static str> {
        by_name(name, &names(siblings)).next().map(|r| r.tech)
    }

    #[test]
    fn a_name_needs_its_project_file() {
        assert_eq!(tech("node_modules", &["package.json"]), Some("Node"));
        assert_eq!(tech("node_modules", &["notes.txt"]), None);
        assert_eq!(tech("target", &["Cargo.toml"]), Some("Rust"));
        assert_eq!(tech("target", &["pom.xml"]), Some("Maven"));
        assert_eq!(tech("target", &["photos"]), None);
        assert_eq!(tech("obj", &["App.csproj"]), Some(".NET"));
        assert_eq!(
            tech("obj", &[".csproj"]),
            None,
            "an ending alone is no file"
        );
        assert_eq!(tech("deps", &["mix.exs"]), Some("Elixir"));
        assert_eq!(tech("deps", &["Makefile"]), None);
    }

    #[test]
    fn common_words_wait_for_git() {
        for (name, beside) in [("dist", "package.json"), ("bin", "App.csproj")] {
            let r = by_name(name, &names(&[beside])).next().expect("a rule");
            assert!(r.common_word, "{name}");
        }
        assert!(
            !by_name("build", &names(&["build.gradle"]))
                .next()
                .expect("gradle")
                .common_word
        );
    }

    #[test]
    fn signatures_work_under_any_name() {
        let t = |v: &[&str]| signature(&names(v)).map(|r| r.tech);
        assert_eq!(t(&[".rustc_info.json", "debug"]), Some("Rust"));
        assert_eq!(t(&["pyvenv.cfg", "bin", "lib"]), Some("Python"));
        assert_eq!(t(&["CMakeCache.txt", "CMakeFiles"]), Some("CMake"));
        assert_eq!(
            t(&["CMakeCache.txt", "CMakeLists.txt"]),
            None,
            "built in its own source"
        );
        assert_eq!(
            t(&["pyvenv.cfg", "bin", "lib", "app.py"]),
            None,
            "a project with a venv in it"
        );
        assert_eq!(t(&[".rustc_info.json", "debug", "src"]), None);
        assert_eq!(t(&["src"]), None);
    }

    #[test]
    fn ids_round_trip() {
        for k in Kind::ALL {
            assert_eq!(Kind::from_id(k.id()), Some(k));
        }
        assert_eq!(Kind::from_id("photos"), None);
    }
}
