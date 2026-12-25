# Changelog

## 0.3.1

- **Changed**: each bar on the app's ruler now shows all that its stop would pick, so the bars grow toward the recent
  end. They used to show only what fell between one stop and the next, and counted folders in use.

## 0.3.0

- **Old parts of builds you still use**: a Cargo `target` you use every day used to stay whole, however big. Now the
  pieces no recent build was made with can go, and the next build doesn't notice. Never while a build runs.
- **Undo, any time**: `worktrash undo` puts back the last move, also after the app was closed. `worktrash history` lists
  them all. A worktree comes back as a working checkout.
- **Always keep**: `worktrash keep PATH`, `K` in the picker, or Keep in the app's list.
- **By itself**: `worktrash schedule weekly` says what could go; with `--clean` it moves it to the Trash.
- **Shared caches**, off by default: package managers' caches, iOS simulators, Android emulators. `--shared`, `s` in the
  picker, or the app's settings.
- **Settings** in the app (`⌘,`), in one file the command line reads too: folders, depth, what's in use, what's kept.
- **For coding agents**: `worktrash mcp` lets one find, trash and undo, and nothing more.
- **Changed**: `--clean` also takes old build parts unused for 30 days. Leave them out with
  `--only worktrees,deps,builds,caches`.
- **Changed**: `worktrash undo`, `history`, `keep`, `unkeep`, `schedule`, `config` and `mcp` are commands now. For a folder
  of that name, write `./undo`.
- **Fixed**: a worktree that holds another worktree in an ignored folder (`.claude/worktrees`), a clone with work, or
  submodules now stays. So does a build folder that is a checkout itself, like a `dist` for a pages branch.
- **Fixed**: cleaning no longer drops git's records of worktrees on a disk that isn't connected.
- **Fixed**: a Cargo build folder counts as used when Cargo last built in it, and never goes during a build.
- **Fixed**: run from a git hook or alias, it asked the calling repository about everything.
- **Fixed**: the picker said "to the Trash" with `--delete` too.
- **Fixed**: looking at a folder inside a repository now asks that repository's git too, so tracked files there are never
  taken for output.

## 0.2.1

- **App**: a kind with nothing to delete, such as builds that were all used today, is now greyed out and its
  tooltip says why. Clicking it used to do nothing, without a word. Same for its heading in the list and Select all.
- **App**: a kind whose only folder was used today no longer picks it when clicked. Pick it in the list if you mean it.

## 0.2.0

worktrash now finds more than worktrees, lets you pick, and comes with a Mac app.

- **Old builds, dependencies and caches**: `node_modules`, `target`, virtual environments, `DerivedData`,
  Gradle, .NET, Elixir, Zig, Unity and more, in twenty-odd languages and tools. A folder counts only beside
  the file that remakes it, and never when git tracks something in it.
- **Worktrash.app**: a map of your disk where every folder is as big as the space it takes. Drag the ruler to
  pick by age and the map shows only that; pick tiles, a whole kind or everything; put it all back with one
  click. Apple silicon, macOS 13 or later.
- **A picker in the terminal**: `worktrash` alone now opens it. Space picks one, `a` picks all, `/` finds.
- **The Trash instead of deleting**: what you remove goes to the Trash. `--delete` deletes for good.
- **Changed**: `--clean` now also moves dependencies, builds and caches unused for 30 days, after asking.
  For what 0.1 did, use `worktrash --clean --only worktrees --delete`.
