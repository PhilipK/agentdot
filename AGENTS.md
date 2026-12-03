# Agent instructions

## Worktrees

Several agents work on this repo at once, and they share the main checkout (the first entry of
`git worktree list`). Never edit in it; make every change in a worktree of your own beside it:

```sh
git -C <main> worktree add ../agentimals-<task> -b <task>
```

* If the main checkout is dirty or mid merge, that is another agent's work: leave it and tell the user.
* Never `git stash`: all worktrees share one stash, so a pop can take another agent's changes.
* Never `git reset --soft main` to squash: main may have moved, and that reverts what others did.
* To merge, rebase onto main in your worktree, then merge with `--ff-only`. Remove the worktree and
  branch afterwards.

## Checks

CI runs `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` and `cargo test` on Linux,
Windows and macOS, and `cargo deny check` (see `deny.toml`). Run `cargo fmt` before committing, and
check code behind `#[cfg]` for the other two platforms as well:

```sh
cargo clippy --all-targets --target x86_64-pc-windows-msvc -- -D warnings
cargo clippy --all-targets --target aarch64-apple-darwin -- -D warnings
```

## Docs

* The images in `docs/` are drawn by the overlay code. After changing how it looks, regenerate them with
  `cargo run --release --example screenshots`, and keep only the ones that should change.
* The README explains through its images; details go in `docs/guide.md`.
