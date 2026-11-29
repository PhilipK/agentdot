# Agent instructions

## Always work in a git worktree

Several agents may work on this repo at the same time. Never edit files in the main checkout
directly; it belongs to `main` and is shared. The main checkout is the first entry of
`git worktree list`; below it is called `<main>`.

Before making any change, create your own worktree as a sibling directory on a new branch:

```sh
git -C <main> worktree add ../agentimals-<task> -b <task>
cd ../agentimals-<task>
```

Use a short kebab-case `<task>` name (for example `agentimals-mute-shortcut`). Do all edits, builds and tests inside that worktree. Check `git worktree list` first so you don't reuse a name another agent is using.

When the work is done and verified:

1. Commit on your branch.
2. Rebase onto the latest main: `git fetch && git rebase main` (resolve conflicts in your worktree, not in main).
3. Merge into main and push from the main checkout:
   ```sh
   git -C <main> merge --ff-only <task>
   git -C <main> push
   ```
   If the fast forward fails because main moved, rebase again and retry.
4. Clean up: `git worktree remove ../agentimals-<task>` and `git branch -d <task>`.

Never resolve another agent's merge conflicts or uncommitted changes in the main checkout. If main is dirty or mid merge, leave it alone and tell the user.

## Checks

CI runs `cargo clippy --all-targets -- -D warnings` and `cargo test` on Linux, Windows and
macOS. Run both before committing.
