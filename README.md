# worktrash

**Everything your work left on disk that can be made again.** See it move at
[mokh.xyz/worktrash](https://mokh.xyz/worktrash/).

Finished git worktrees, `node_modules` and its like in twenty-odd languages and tools, old builds, caches. `worktrash`
finds them, shows how much each one takes and how long nobody used it, and moves the ones you pick to the
Trash. Your code, your branches and your commits stay.

![The worktrash window: a map of folders sized by the space they take](docs/app-light.png)

## The app

Every tile is a folder, as big as the space it takes. Drag along the ruler to pick everything nobody used for
a week, a month, a year: the map shows those, and nothing more recent. Click a tile to leave it out. Anything
newer waits in the list beside it, where you can pick it by hand, a whole kind at a time, or with **Select
all**. Then they drop into the Trash.

**Put back** undoes the move, every folder in its place. **Free the space now** deletes what worktrash
moved, and nothing else in your Trash.

**[Download Worktrash.dmg](https://github.com/WispAgents/worktrash/releases/latest/download/Worktrash.dmg)** for
Macs with Apple silicon, macOS 13 or later. It's signed and notarized by Apple. On an Intel Mac, Linux or
Windows, use the command line below.

It's a native window built with [Rune](https://github.com/anomalyco/rune), in its own crate. To build it:

```sh
app/scripts/bundle.sh        # builds app/dist/Worktrash.app (macOS)
cd app && cargo run --release   # or run it straight away
```

| Key | |
|---|---|
| `⌘A` / `esc` | pick all / none |
| `←` `→` | move along the ruler |
| `⌘⌫` | move what's picked to the Trash |
| `⌘Z` | put it back |
| `⌘R` | look again |

## The command line

```sh
cargo install --git https://github.com/WispAgents/worktrash worktrash
```

or a binary for macOS, Linux or Windows from the
[latest release](https://github.com/WispAgents/worktrash/releases/latest). It needs `git` on your PATH. `gh`
is optional: when it's installed and signed in, pull requests are read from GitHub too.

`worktrash` opens a picker:

```console
 47 GB picked, 24 of 33

> [-] Builds         8 of 11 picked, 25 GB
    [x]   13 GB ■■■■■■■■   41d  Rust                       ~/code/engine/target
    [ ]  8.2 GB ■■■■■      12d  Rust                       ~/code/orbit/target
    [x]  6.1 GB ■■■■       95d  Xcode                      ~/code/shop-ios/DerivedData
   …
 space pick   a all   n none   o old ones   / find   enter move to Trash   q quit
```

```sh
worktrash ~/code              # look somewhere else
worktrash --list              # print the list, touch nothing
worktrash --only deps,builds  # only some kinds: worktrees, deps, builds, caches
worktrash --clean --old 90    # move what nobody used for 90 days to the Trash (asks first)
worktrash --json              # for scripts and agents
```

| Option | |
|---|---|
| `--list`, `--all` | print what can go; `--all` adds what's recent, in use or holds work, with why |
| `--only <KINDS>` | `worktrees`, `deps`, `builds`, `caches`, comma separated |
| `--old <DAYS>` | dependencies, builds and caches unused for this long will go (default `30`) |
| `--idle <DAYS>` | anything touched more recently is in use and stays (default `1`) |
| `--clean` | move everything marked `will go` to the Trash, asking first |
| `--delete` | delete for good instead of using the Trash |
| `-y`, `--yes` | don't ask (required when not in a terminal) |
| `--branches` | also delete a removed worktree's branch, only when the default branch has every commit on it |
| `--depth <N>` | how deep to look (default `8`) |
| `--app` | open the window |

**Changed in 0.2:** `--clean` covers dependencies, builds and caches too, and moves to the Trash instead of
deleting. For what 0.1 did, use `worktrash --clean --only worktrees --delete`.

## What it finds

| | |
|---|---|
| Dependencies | `node_modules`, Python virtual environments (any name), `.tox`, CocoaPods, Carthage, `vendor` (PHP, Go, Ruby), Elixir `deps`, `.terraform` |
| Builds | Cargo `target` (also shared ones with any name), Gradle, Maven, sbt, Xcode DerivedData, SwiftPM, CMake, Flutter, .NET, `.next` `.nuxt` `.svelte-kit` and `dist`, Elixir, Erlang, OCaml, Haskell, Zig, Gleam, Unreal |
| Caches | Turbo, Vite, Parcel, Angular, mypy, pytest, Ruff, `.gradle`, `.dart_tool`, Zig, Unity, Godot |
| Worktrees | every linked git worktree, from any agent or by hand |

## What goes and what stays

**A name is never enough.** `node_modules` counts beside a `package.json`, `target` beside a `Cargo.toml`, a
virtual environment by its `pyvenv.cfg`. On top of that:

- a folder with one file tracked by git is source, and never listed;
- everyday words (`dist`, `build`, `bin`, `out`) count only when git ignores them;
- symlinks are never followed, and other apps' own folders (`~/Library`, editor extensions, global
  packages, `.app` bundles) are left alone. Xcode's DerivedData is the one exception;
- under 1 MB isn't worth listing;
- each folder is checked again right before it goes. One used since the scan stays.

"Unused" is the newest of: the last build or install in it, the files beside it, and the checkout's last
commit, switch or pull.

**A worktree goes only when nothing lives in it alone:**

- no modified, staged or untracked file (ignored files like `node_modules` and `target` don't count: they
  can be rebuilt);
- HEAD is still on its branch's tip, so every commit is on the branch. A detached HEAD must be on a commit
  some branch, tag or remote already holds;
- and git could tell. When it can't read the folder, it stays.

**It stays, whatever else is true, when:**

- it was touched in the last day (`--idle`): someone, or some agent, is probably still in it;
- its branch has an open pull request;
- it's locked (`git worktree lock`);
- another tool manages it: Conductor's workspaces, and wisp's own folders (wisp cleans those itself).

**When it goes:**

- only the folder goes, to the Trash (with `--delete`: `git worktree remove`, never `--force`). The branch
  stays: `git worktree add <path> <branch>` brings it back;
- each folder is checked again right before it goes, and one that changed since the scan stays;
- entries for folders already deleted by hand are pruned (`git worktree prune`);
- with `--branches`, a branch is deleted only when the default branch already has all of its commits.

The STATE column says why: `3 uncommitted files`, `commits off its branch`, `PR #12 open`,
`PR #12 merged`, `merged` (also squash merges, which `git branch --merged` misses),
`2 commits not pushed (branch kept)`, `clean`, `in use`, `locked`, `Conductor's, left alone`.

## How it works

One parallel walk finds repositories and folders, never following symlinks and never looking inside what it
found. Then git is asked about each one, and the disk. Sizes are blocks actually used, like `du`. A package
hard-linked from a store (pnpm) counts only when no link outside the folder keeps it. Nothing is written to
your repos except the removals you ask for (and a throwaway object `git gc` drops, from the squash-merge
check).

## About

Made by the team building [wisp](https://github.com/WispAgents/wisp), which runs your coding agents as
code and keeps every task they did next to the code they wrote. Follow along at
[@trywispagents](https://x.com/trywispagents).

MIT licensed.
