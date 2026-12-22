# Changelog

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
