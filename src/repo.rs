//! Which repository a directory belongs to and the branch checked out there, read straight from
//! git's files. Worktrees count as the repository they were made from.

use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Repo {
    /// Full path of the main checkout, or of the directory itself outside git.
    pub key: String,
    /// What a person may call it: the folder's name, and the name in the origin URL.
    pub names: Vec<String>,
}

impl Repo {
    pub fn of(dir: &Path) -> Repo {
        let (root, git) = match find(dir) {
            Some(f) => (f.root, Some(f.common)),
            None => (dir.to_path_buf(), None),
        };
        let root = std::fs::canonicalize(&root).unwrap_or(root);
        let folder = root.file_name().map(|n| n.to_string_lossy().into_owned());
        let origin = git.and_then(|g| std::fs::read_to_string(g.join("config")).ok()).and_then(|c| origin_name(&c));
        let mut names: Vec<String> = folder.into_iter().chain(origin).collect();
        names.dedup();
        Repo { key: root.to_string_lossy().into_owned(), names }
    }

    /// True when `name` is this repository's folder, origin name or full path.
    pub fn is_called(&self, name: &str) -> bool {
        self.key == name || self.names.iter().any(|n| n.eq_ignore_ascii_case(name))
    }
}

/// The branch checked out in `dir`, or the short commit when HEAD is detached.
pub fn branch(dir: &Path) -> Option<String> {
    let head = std::fs::read_to_string(find(dir)?.git.join("HEAD")).ok()?;
    let head = head.trim();
    match head.strip_prefix("ref:") {
        Some(name) => {
            let name = name.trim();
            let name = name.strip_prefix("refs/heads/").unwrap_or(name);
            // Repositories with reftables keep a placeholder here.
            (name != ".invalid" && !name.is_empty()).then(|| name.to_string())
        }
        None => (head.len() >= 7 && head.bytes().all(|b| b.is_ascii_hexdigit())).then(|| head[..7].to_string()),
    }
}

/// The checkout `dir` is in, told apart by its git directory.
pub fn checkout(dir: &Path) -> Option<PathBuf> {
    Some(find(dir)?.git)
}

/// Whether `dir` is in a worktree rather than the main checkout.
pub fn in_worktree(dir: &Path) -> bool {
    find(dir).is_some_and(|f| f.git != f.common)
}

struct Found {
    /// The main checkout.
    root: PathBuf,
    /// The checkout's own git directory, which for a worktree is not the repository's.
    git: PathBuf,
    /// The repository's git directory.
    common: PathBuf,
}

/// The repository `dir` is in.
fn find(dir: &Path) -> Option<Found> {
    for at in dir.ancestors() {
        let dot = at.join(".git");
        if dot.is_dir() {
            return Some(Found { root: at.to_path_buf(), git: dot.clone(), common: dot });
        }
        let Ok(text) = std::fs::read_to_string(&dot) else { continue };
        let git = at.join(text.trim().strip_prefix("gitdir:")?.trim());
        // Only worktrees have a commondir; a submodule is a repository of its own.
        let Ok(common) = std::fs::read_to_string(git.join("commondir")) else {
            return Some(Found { root: at.to_path_buf(), git: git.clone(), common: git });
        };
        let common = git.join(common.trim());
        let common = std::fs::canonicalize(&common).unwrap_or(common);
        let root = match common.file_name() {
            Some(n) if n == ".git" => common.parent()?.to_path_buf(),
            // Worktrees of a bare repository.
            _ => common.clone(),
        };
        return Some(Found { root, git, common });
    }
    None
}

/// The repository's name in the origin URL of a git config.
fn origin_name(config: &str) -> Option<String> {
    let mut in_origin = false;
    for line in config.lines().map(str::trim) {
        if line.starts_with('[') {
            in_origin = line == "[remote \"origin\"]";
        } else if in_origin
            && let Some((k, v)) = line.split_once('=')
            && k.trim() == "url"
        {
            let v = v.trim().trim_end_matches('/');
            let name = v.rsplit(['/', ':']).next()?;
            let name = name.strip_suffix(".git").unwrap_or(name);
            return (!name.is_empty()).then(|| name.to_string());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("agentimals-repo-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::canonicalize(dir).unwrap()
    }

    #[test]
    fn subfolders_and_worktrees_are_their_repo() {
        let t = temp("wt");
        let main = t.join("glance");
        std::fs::create_dir_all(main.join("src/deep")).unwrap();
        let wt_git = main.join(".git/worktrees/task");
        std::fs::create_dir_all(&wt_git).unwrap();
        std::fs::write(wt_git.join("commondir"), "../..\n").unwrap();
        std::fs::write(
            main.join(".git/config"),
            "[core]\n\tbare = false\n[remote \"origin\"]\n\turl = git@github.com:me/agentimals.git\n",
        )
        .unwrap();
        let wt = t.join("agentimals-task");
        std::fs::create_dir_all(wt.join("src")).unwrap();
        std::fs::write(wt.join(".git"), format!("gitdir: {}\n", wt_git.display())).unwrap();
        let repo = Repo::of(&main);
        assert_eq!(repo.names, ["glance", "agentimals"]);
        assert!(repo.is_called("Agentimals") && repo.is_called("glance") && repo.is_called(&repo.key));
        assert!(!repo.is_called("agentimals-task"));
        assert_eq!(Repo::of(&main.join("src/deep")), repo);
        assert_eq!(Repo::of(&wt.join("src")), repo);
        // Each checkout has its own branch.
        assert_eq!(branch(&main), None);
        std::fs::write(main.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
        std::fs::write(wt_git.join("HEAD"), "ref: refs/heads/fix/task\n").unwrap();
        assert_eq!(branch(&main.join("src/deep")).as_deref(), Some("main"));
        assert_eq!(branch(&wt.join("src")).as_deref(), Some("fix/task"));
        std::fs::write(wt_git.join("HEAD"), "4cec830aa11bb22cc33dd44ee55ff66778899000\n").unwrap();
        assert_eq!(branch(&wt).as_deref(), Some("4cec830"));
        std::fs::write(wt_git.join("HEAD"), "ref: refs/heads/.invalid\n").unwrap();
        assert_eq!(branch(&wt), None);
        let _ = std::fs::remove_dir_all(t);
    }

    #[test]
    fn submodules_and_plain_folders_stand_alone() {
        let t = temp("sub");
        let main = t.join("app");
        std::fs::create_dir_all(main.join(".git/modules/lib")).unwrap();
        std::fs::create_dir_all(main.join("lib")).unwrap();
        std::fs::write(main.join("lib/.git"), "gitdir: ../.git/modules/lib\n").unwrap();
        assert_eq!(Repo::of(&main.join("lib")).names, ["lib"]);
        let plain = t.join("notes");
        std::fs::create_dir_all(&plain).unwrap();
        assert_eq!(Repo::of(&plain).key, plain.to_string_lossy());
        assert_eq!(branch(&plain), None);
        let _ = std::fs::remove_dir_all(t);
    }

    #[test]
    fn origin_names() {
        let cfg = |url: &str| format!("[remote \"up\"]\nurl = x/other\n[remote \"origin\"]\n  url = {url}\n");
        assert_eq!(origin_name(&cfg("https://github.com/me/app.git")).as_deref(), Some("app"));
        assert_eq!(origin_name(&cfg("host:app/")).as_deref(), Some("app"));
        assert_eq!(origin_name("[core]\n"), None);
    }
}
