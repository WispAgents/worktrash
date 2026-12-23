# worktrash

**Everything your work left on disk that can be made again.** See it move at
[mokh.xyz/worktrash](https://mokh.xyz/worktrash/).

Finished git worktrees, `node_modules` and its like in twenty-odd languages and tools, old builds, the old parts of
builds you still use, caches. `worktrash`
finds them, shows how much each one takes and how long nobody used it, and moves the ones you pick to the
Trash. Your code, your branches and your commits stay.

![The worktrash window: a map of folders sized by the space they take](docs/app-light.png)

## The app

Every tile is a folder, as big as the space it takes. Drag along the ruler to pick everything nobody used for
a week, a month, a year: the map shows those, and nothing more recent. Click a tile to leave it out. Anything
newer waits in the list beside it, where you can pick it by hand, a whole kind at a time, or with **Select
all**. Then they drop into the Trash.

**Put back** undoes the move, every folder in its place. **Free the space now** deletes what worktrash
moved, and nothing else in your Trash. Quit and come back tomorrow: the last move can still be put back.

**Keep** beside a folder in the list means it's never touched again. **Settings** says where to look, what always
stays, whether to list what all projects share, and whether to clean up by itself.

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
| `⌘,` | settings |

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

> [-] Builds           8 of 11 picked, 25 GB
    [x]   13 GB ■■■■■■■■   41d  Rust                       ~/code/engine/target
    [ ]  8.2 GB ■■■■■      12d  Rust                       ~/code/orbit/target
    [x]  6.1 GB ■■■■       95d  Xcode                      ~/code/shop-ios/DerivedData
   …
 space pick   a all   n none   o old ones   / find
 enter move to Trash   K keep   u undo last   s show shared caches   q quit
```

```sh
worktrash ~/code              # look somewhere else
worktrash --list              # print the list, touch nothing
worktrash --only deps,builds  # only some kinds: worktrees, deps, builds, trims, caches, shared
worktrash --shared            # also package caches, simulators and emulators
worktrash --clean --old 90    # move what nobody used for 90 days to the Trash (asks first)
worktrash --json              # for scripts and agents
worktrash undo                # put back what was moved last, today or next week
```

| Option | |
|---|---|
| `--list`, `--all` | print what can go; `--all` adds what's recent, in use or holds work, with why |
| `--only <KINDS>` | `worktrees`, `deps`, `builds`, `trims`, `caches`, `shared`, comma separated |
| `--shared` | also what all projects share (off by default) |
| `--old <DAYS>` | dependencies, builds and caches unused for this long will go (default `30`) |
| `--idle <DAYS>` | anything touched more recently is in use and stays (default `1`) |
| `--clean` | move everything marked `will go` to the Trash, asking first |
| `--delete` | delete for good instead of using the Trash |
| `-y`, `--yes` | don't ask (required when not in a terminal) |
| `--branches` | also delete a removed worktree's branch, only when the default branch has every commit on it |
| `--depth <N>` | how deep to look (default `8`) |
| `--app` | open the window |

In the picker, `K` always keeps a folder, `u` undoes the last move and `s` shows the shared caches.

### Undo, keep, schedule

| Command | |
|---|---|
| `worktrash undo [N]` | put back the last move, or number `N` of the history |
| `worktrash history` | what was moved, and what is still in the Trash |
| `worktrash keep PATH…` | never touch these, nor anything in them. Without a path: list them |
| `worktrash unkeep PATH…` | no longer keep them |
| `worktrash schedule weekly` | say every Monday what could go. `--clean` moves it to the Trash instead |
| `worktrash config` | the settings, and where their file is |

A worktree comes back as a working checkout. If its branch has moved on or is checked out elsewhere by then, it comes
back on the same commit without the branch, and says so. Undo can't bring back what left the Trash, and on Windows the
Recycle Bin has to do it.

The schedule takes `daily`, `weekly` or `monthly`, `--old 60` (days unused) and `--below 10` (only when less than 10%
of the disk is free). launchd, systemd or the Task Scheduler starts it; nothing of ours runs in between. macOS may ask
once to let it into Documents, Desktop or Downloads.

The settings are lines in `~/.config/worktrash/config` (`%APPDATA%\worktrash\config` on Windows), shared by the app and
the command line:

```ini
folder = ~/code
keep = ~/code/shop
old = 30
shared = yes
```

Comments go on lines of their own, starting with `#`. A line it can't read stops it from removing anything, and it says so
when a folder you keep isn't there.

### For coding agents

```sh
claude mcp add worktrash -- worktrash mcp
```

Any agent that speaks MCP can then `find` what can go, `trash` it, and `undo`. It can only move what `find` gave it, never
what's in use, holds work or can't be put back, and it can't delete for good. To clean up after itself, it can count things
as unused sooner than your settings do, but only in the worktree it names. Shared caches are out of its reach unless
your settings turn them on.

## What it finds

| | |
|---|---|
| Dependencies | `node_modules`, Python virtual environments (any name), `.tox`, CocoaPods, Carthage, `vendor` (PHP, Go, Ruby), Elixir `deps`, `.terraform` |
| Builds | Cargo `target` (also shared ones with any name), Gradle, Maven, sbt, Xcode DerivedData, SwiftPM, CMake, Flutter, .NET, `.next` `.nuxt` `.svelte-kit` and `dist`, Elixir, Erlang, OCaml, Haskell, Zig, Gleam, Unreal |
| Old build parts | in a Cargo `target` you still use: pieces no recent build was made with, old `incremental` data |
| Caches | Turbo, Vite, Parcel, Angular, mypy, pytest, Ruff, `.gradle`, `.dart_tool`, Zig, Unity, Godot |
| Worktrees | every linked git worktree, from any agent or by hand |
| Shared caches, with `--shared` | npm, Yarn, pnpm, Bun, uv, pip, Cargo, Gradle, NuGet, Homebrew, CocoaPods, Playwright, Puppeteer, iOS device support, iOS simulators, Android emulators and system images |

## What goes and what stays

**A name is never enough.** `node_modules` counts beside a `package.json`, `target` beside a `Cargo.toml`, a
virtual environment by its `pyvenv.cfg`. On top of that:

- a folder with one file tracked by git is source, and never listed;
- a folder that is a checkout itself, or holds another worktree or a clone with work your remotes don't have, stays;
- everyday words (`dist`, `build`, `bin`, `out`) count only when git ignores them;
- symlinks are never followed, and other apps' own folders (`~/Library`, editor extensions, global
  packages, `.app` bundles) are left alone, but for Xcode's DerivedData and what `--shared` lists;
- under 1 MB isn't worth listing;
- each folder is checked again right before it goes. One used since the scan stays.

"Unused" is the newest of: the last build or install in it, the files beside it, and the checkout's last
commit, switch or pull.

**Old parts of a build** are found the way Cargo sees them. A library built in spring may be linked every day, so its age
says nothing: a piece is as fresh as the newest thing built with it. The programs themselves (`target/release/app`) stay.
Cargo's own lock is held meanwhile, so nothing goes while a build runs.

**Simulators and emulators** hold apps and data of their own, so they only go when you pick them one by one. A simulator
is deleted at once, through Apple's `simctl`: the Trash can't hold it. Only one whose iOS version is gone, so it can't
start any more, counts as old.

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
- another worktree is somewhere inside it, or a clone with work of its own;
- it has submodules: their commits may be nowhere else;
- another tool manages it: Conductor's workspaces, and wisp's own folders (wisp cleans those itself).

**When it goes:**

- only the folder goes, to the Trash (with `--delete`: `git worktree remove`, never `--force`). The branch
  stays: `git worktree add <path> <branch>` brings it back;
- each folder is checked again right before it goes, and one that changed since the scan stays;
- git's records of worktrees you deleted by hand are dropped, but not those on a disk that isn't connected;
- with `--branches`, a branch is deleted only when the default branch already has all of its commits.

The STATE column says why: `3 uncommitted files`, `commits off its branch`, `PR #12 open`,
`PR #12 merged`, `merged` (also squash merges, which `git branch --merged` misses),
`2 commits not pushed (branch kept)`, `clean`, `in use`, `locked`, `Conductor's, left alone`.

## How it works

One parallel walk finds repositories and folders, never following symlinks and never looking inside what it
found. Then git is asked about each one, and the disk. Sizes are blocks actually used, like `du`. A package
hard-linked from a store (pnpm) counts only when no link outside the folder keeps it. Nothing is written to
your repos except the removals and undos you ask for (and a throwaway object `git gc` drops, from the squash-merge
check).

## About

Made by the team building [wisp](https://github.com/WispAgents/wisp), which runs your coding agents as
code and keeps every task they did next to the code they wrote. Follow along at
[@trywispagents](https://x.com/trywispagents).

MIT licensed.
