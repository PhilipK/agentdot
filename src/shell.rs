//! Where a shell command goes, as far as its text tells: agents often work in a worktree with
//! nothing but `cd ../task && ...`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Folders `command` changes to or makes worktrees in, in order, when run in `cwd`. They may not
/// exist.
pub fn visits(command: &str, cwd: &Path, home: &Path) -> Vec<PathBuf> {
    let mut at = cwd.to_path_buf();
    let mut vars = HashMap::new();
    let mut found = Vec::new();
    for words in commands(command) {
        let words: Vec<String> = words.iter().map(|w| expand(w, &vars, home)).collect();
        let mut words = words.iter().map(String::as_str).peekable();
        while let Some((name, value)) = words.peek().and_then(|w| assignment(w)) {
            vars.insert(name.to_string(), value.to_string());
            words.next();
        }
        match words.next() {
            Some("cd" | "pushd") => {
                if let Some(dir) = words.find(|w| !w.starts_with('-')) {
                    at = at.join(dir);
                    found.push(at.clone());
                }
            }
            Some("git") => {
                let mut base = at.clone();
                while words.peek() == Some(&"-C") {
                    words.next();
                    base = base.join(words.next().unwrap_or(""));
                }
                if words.next() == Some("worktree") && words.next() == Some("add") {
                    while let Some(w) = words.next() {
                        if matches!(w, "-b" | "-B" | "--reason") {
                            words.next();
                        } else if !w.starts_with('-') {
                            found.push(base.join(w));
                            break;
                        }
                    }
                }
            }
            _ => {}
        }
    }
    found
}

/// The words of each simple command, up to the first heredoc: what follows is not shell.
fn commands(text: &str) -> Vec<Vec<String>> {
    let mut all = Vec::new();
    let mut current: Vec<String> = Vec::new();
    let mut word: Option<String> = None;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '<' if chars.peek() == Some(&'<') => {
                chars.next();
                if chars.peek() != Some(&'<') {
                    break;
                }
                // A here string is a word like any other.
                chars.next();
                current.extend(word.take());
            }
            // Arithmetic, where << shifts.
            '(' if chars.peek() == Some(&'(') && word.as_ref().is_some_and(|w| w.ends_with('$')) => {
                while let Some(c) = chars.next() {
                    if c == ')' && chars.next_if_eq(&')').is_some() {
                        break;
                    }
                }
            }
            '\\' if chars.peek() == Some(&'\n') => {
                chars.next();
            }
            '\\' if matches!(chars.peek(), Some(' ' | '\'' | '"' | '\\')) => {
                word.get_or_insert_default().extend(chars.next());
            }
            '\'' => {
                let w = word.get_or_insert_default();
                w.extend(chars.by_ref().take_while(|&q| q != c));
            }
            '"' => {
                let w = word.get_or_insert_default();
                while let Some(q) = chars.next().filter(|&q| q != '"') {
                    let escaped = (q == '\\').then(|| chars.next_if(|e| matches!(e, '"' | '\\' | '$' | '`'))).flatten();
                    w.push(escaped.unwrap_or(q));
                }
            }
            ';' | '&' | '|' | '(' | ')' | '\n' => {
                current.extend(word.take());
                if !current.is_empty() {
                    all.push(std::mem::take(&mut current));
                }
            }
            c if c.is_whitespace() => current.extend(word.take()),
            c => word.get_or_insert_default().push(c),
        }
    }
    current.extend(word);
    all.push(current);
    all
}

fn assignment(word: &str) -> Option<(&str, &str)> {
    let (name, value) = word.split_once('=')?;
    let ok = !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
    ok.then_some((name, value))
}

/// Fill in a leading `~`, `$HOME` or variable the command set itself.
fn expand(word: &str, vars: &HashMap<String, String>, home: &Path) -> String {
    let home = home.to_string_lossy();
    if let Some((name, value)) = assignment(word) {
        return format!("{name}={}", expand(value, vars, Path::new(home.as_ref())));
    }
    let (head, tail) = word.split_at(word.find('/').unwrap_or(word.len()));
    let name = head.strip_prefix('$').map(|n| n.trim_start_matches('{').trim_end_matches('}'));
    match name {
        _ if head == "~" => format!("{home}{tail}"),
        Some("HOME") => format!("{home}{tail}"),
        Some(n) if vars.contains_key(n) => format!("{}{tail}", vars[n]),
        _ => word.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(command: &str) -> Vec<String> {
        let v = visits(command, Path::new("/src/app"), Path::new("/home/me"));
        v.iter().map(|p| p.to_string_lossy().replace('\\', "/")).collect()
    }

    #[test]
    fn follows_cd() {
        assert_eq!(at("cd /src/app-task && cargo test"), ["/src/app-task"]);
        assert_eq!(at("cd ~/wt/task; ls"), ["/home/me/wt/task"]);
        assert_eq!(at("cd \"$HOME/wt/a b\" | x"), ["/home/me/wt/a b"]);
        assert_eq!(at("cd /a\ncd b"), ["/a", "/a/b"]);
        assert_eq!(at("W=/wt; M=$W/x cd ${W}/task"), ["/wt/task"]);
        assert_eq!(at("(cd ../task && make)"), ["/src/app/../task"]);
        assert!(at("cd").is_empty());
        assert!(at("cd -").is_empty());
        assert!(at("echo cd /x; grep 'a; cd /y' f; ls ../task").is_empty());
    }

    #[test]
    fn follows_new_worktrees() {
        assert_eq!(at("git worktree add -q ../task -b task"), ["/src/app/../task"]);
        assert_eq!(at("git fetch -q && git -C /src/app worktree add -b t /wt/t main"), ["/wt/t"]);
        assert!(at("git worktree list; git worktree remove ../task").is_empty());
    }

    #[test]
    fn escaped_quotes_stay_in_their_string() {
        assert_eq!(at(r#"echo "say \"hi\" now"; cd /wt"#), ["/wt"]);
        assert!(at(r#"git commit -m "a \"b; cd /evil; c""#).is_empty());
        assert_eq!(at(r"echo 'a\'; cd /wt"), ["/wt"]);
    }

    #[test]
    fn shifts_and_here_strings_are_not_heredocs() {
        assert_eq!(at("x=$((1<<2)); cd /wt"), ["/wt"]);
        assert_eq!(at("cat <<< hi; cd /wt"), ["/wt"]);
    }

    #[test]
    fn heredocs_are_not_shell() {
        assert_eq!(at("cd /wt && python3 - <<'E'\ncd /other\nE"), ["/wt"]);
    }
}
