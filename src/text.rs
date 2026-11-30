//! Short lines of text out of whatever agents say.

/// First non empty line, whitespace collapsed, capped in length.
pub fn one_line(text: &str, max: usize) -> String {
    let line = text
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("");
    let line: String = line.split_whitespace().collect::<Vec<_>>().join(" ");
    let line = line.trim_start_matches(['#', '*', '>', '-', ' ']).to_string();
    if line.chars().count() > max {
        let cut: String = line.chars().take(max.saturating_sub(1)).collect();
        format!("{cut}…")
    } else {
        line
    }
}

/// A message is one line, so line breaks and tabs become spaces. Other control characters go.
pub fn message_line(text: &str) -> String {
    let joined: Vec<&str> = text.split(['\r', '\n']).map(str::trim).filter(|l| !l.is_empty()).collect();
    let joined = joined.join(" ").replace('\t', " ");
    joined.chars().filter(|c| !c.is_control()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_line_truncates() {
        assert_eq!(one_line("\n\n  hello   world  \nnext", 100), "hello world");
        assert_eq!(one_line("abcdef", 4), "abc…");
    }

    #[test]
    fn line_breaks_become_spaces() {
        assert_eq!(message_line("fix the tests\r\n  then commit\n\n"), "fix the tests then commit");
        assert_eq!(message_line("  \n "), "");
        assert_eq!(message_line("a\tb\u{1b}[A\u{3}c"), "a b[Ac");
    }
}
