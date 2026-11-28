# Agent instructions

## Always work in a git worktree

Several agents work on this repo at the same time. Never edit files in the main checkout (`/home/philip/src/glance`) directly; it belongs to `main` and is shared.

Before making any change, create your own worktree as a sibling directory on a new branch:

```sh
git -C /home/philip/src/glance worktree add ../glance-<task> -b <task>
cd ../glance-<task>
```

Use a short kebab-case `<task>` name (for example `glance-mute-shortcut`). Do all edits, builds and tests inside that worktree. Check `git worktree list` first so you don't reuse a name another agent is using.

When the work is done and verified:

1. Commit on your branch.
2. Rebase onto the latest main: `git fetch && git rebase main` (resolve conflicts in your worktree, not in main).
3. Merge into main and push from the main checkout:
   ```sh
   git -C /home/philip/src/glance merge --ff-only <task>
   git -C /home/philip/src/glance push
   ```
   If the fast forward fails because main moved, rebase again and retry.
4. Clean up: `git worktree remove ../glance-<task>` and `git branch -d <task>`.

Never resolve another agent's merge conflicts or uncommitted changes in the main checkout. If main is dirty or mid merge, leave it alone and tell the user.
