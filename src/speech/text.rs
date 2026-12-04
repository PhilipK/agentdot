//! An answer in markdown made fit to be heard: what only makes sense on screen is left there.

/// Most characters read out; a longer answer stops at a sentence before this.
pub const MAX_CHARS: usize = 1200;

/// Said in place of what is cut off.
pub const REST: &str = "The rest is on screen.";

/// `markdown` as plain sentences, at most about `max` characters.
pub fn for_ear(markdown: &str, max: usize) -> String {
    let mut out: Vec<String> = Vec::new();
    // What was left out last, so a run of code or table lines is mentioned once.
    let mut left_out: Option<&str> = None;
    let mut fence: Option<&str> = None;
    let say = |out: &mut Vec<String>, line: String| {
        let line = line.trim().to_string();
        if !line.is_empty() {
            out.push(line);
        }
    };
    for raw in markdown.lines() {
        let line = raw.trim();
        if let Some(f) = fence {
            if line.starts_with(f) {
                fence = None;
            }
            continue;
        }
        if let Some(f) = ["```", "~~~"].into_iter().find(|f| line.starts_with(f)) {
            fence = Some(f);
            if left_out != Some("code") {
                say(&mut out, "There is code on screen.".into());
                left_out = Some("code");
            }
            continue;
        }
        if line.starts_with('|') {
            if left_out != Some("table") {
                say(&mut out, "There is a table on screen.".into());
                left_out = Some("table");
            }
            continue;
        }
        if line.is_empty() {
            continue;
        }
        left_out = None;
        if is_rule(line) {
            continue;
        }
        let (body, ends) = strip_block(line);
        let mut text = inline(body);
        if ends && !text.is_empty() && !text.ends_with(['.', '!', '?', ':', ';']) {
            text.push('.');
        }
        say(&mut out, text);
    }
    cut(&out.join(" "), max)
}

/// `---`, `***` and the like.
fn is_rule(line: &str) -> bool {
    let c: String = line.chars().filter(|c| !c.is_whitespace()).collect();
    c.len() >= 3 && (c.chars().all(|c| c == '-') || c.chars().all(|c| c == '*') || c.chars().all(|c| c == '_'))
}

/// A line without its heading, list or quote marks, and whether it stands on its own (and so needs
/// a full stop to be read as one).
fn strip_block(line: &str) -> (&str, bool) {
    let mut line = line;
    while let Some(rest) = line.strip_prefix('>') {
        line = rest.trim_start();
    }
    let hashes = line.chars().take_while(|&c| c == '#').count();
    if hashes > 0 && line[hashes..].starts_with(' ') {
        return (line[hashes..].trim(), true);
    }
    for mark in ["- [ ] ", "- [x] ", "- ", "* ", "+ "] {
        if let Some(rest) = line.strip_prefix(mark) {
            return (rest, true);
        }
    }
    let digits = line.chars().take_while(char::is_ascii_digit).count();
    if digits > 0 && (line[digits..].starts_with(". ") || line[digits..].starts_with(") ")) {
        return (line[digits + 2..].trim_start(), true);
    }
    (line, false)
}

/// Text inside a line: links become their words, code its words, marks go, paths their file name.
fn inline(text: &str) -> String {
    let mut s = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find(['[', '`']) {
        s.push_str(&rest[..i]);
        rest = &rest[i..];
        if let Some(after) = rest.strip_prefix('`') {
            match after.find('`') {
                Some(end) => {
                    s.push_str(&words(&after[..end]));
                    rest = &after[end + 1..];
                }
                None => {
                    rest = after;
                }
            }
            continue;
        }
        // [text](url): keep the text.
        match link(rest) {
            Some((label, len)) => {
                s.push_str(label);
                rest = &rest[len..];
            }
            None => {
                s.push('[');
                rest = &rest[1..];
            }
        }
    }
    s.push_str(rest);
    let s = s.replace("**", "").replace("__", "").replace('*', "");
    let s = s.replace(" → ", " to ").replace("→", " to ").replace(" -> ", " to ");
    s.split_whitespace().map(word).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ")
}

/// A markdown link at the start of `s`: its text and how long it is.
fn link(s: &str) -> Option<(&str, usize)> {
    let close = s.find(']')?;
    let after = s[close + 1..].strip_prefix('(')?;
    let end = after.find(')')?;
    Some((&s[1..close], close + 2 + end + 1))
}

/// Code read out: short code as it is, a path as its file name.
fn words(code: &str) -> String {
    code.split_whitespace().map(word).collect::<Vec<_>>().join(" ")
}

/// One word as it is said: a web address as "a link", a path as its file name.
fn word(w: &str) -> String {
    let (core, tail) = split_tail(w);
    if core.starts_with("http://") || core.starts_with("https://") {
        return format!("a link{tail}");
    }
    let path = core.starts_with("~/")
        || (core.starts_with('/') && core.len() > 1)
        || core.matches('/').count() >= 2
        || core.matches('\\').count() >= 2;
    if path {
        let name = core.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next().unwrap_or(core);
        return format!("{name}{tail}");
    }
    w.to_string()
}

/// A word and the punctuation after it.
fn split_tail(w: &str) -> (&str, &str) {
    let cut = w.trim_end_matches(['.', ',', ';', ':', '!', '?', ')', '"', '\'']).len();
    (&w[..cut], &w[cut..])
}

/// At most about `max` characters, stopped at the end of a sentence, saying the rest is on screen.
fn cut(text: &str, max: usize) -> String {
    if text.len() <= max {
        return text.to_string();
    }
    let mut end = max;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    let head = &text[..end];
    let stop = head.rfind(['.', '!', '?']).map(|i| i + 1).filter(|&i| i > max / 3);
    let head = match stop {
        Some(i) => &head[..i],
        None => head.rfind(' ').map_or(head, |i| &head[..i]),
    };
    format!("{} {REST}", head.trim_end())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ear(md: &str) -> String {
        for_ear(md, MAX_CHARS)
    }

    #[test]
    fn plain_sentences_stay_as_they_are() {
        assert_eq!(ear("Done. The build passes."), "Done. The build passes.");
        assert_eq!(ear("One line\nwraps on."), "One line wraps on.");
    }

    #[test]
    fn marks_go_and_items_end_as_sentences() {
        let md = "## Summary\n\n- **Fixed** the *bug*\n- Added a test\n1. First step\n> quoted";
        assert_eq!(ear(md), "Summary. Fixed the bug. Added a test. First step. quoted");
    }

    #[test]
    fn code_and_tables_are_mentioned_once() {
        let md = "Run this:\n```sh\ncargo test\ncargo build\n```\nThen:\n| a | b |\n|---|---|\n| 1 | 2 |\nDone.";
        assert_eq!(ear(md), "Run this: There is code on screen. Then: There is a table on screen. Done.");
    }

    #[test]
    fn links_keep_their_words_and_addresses_go() {
        assert_eq!(ear("See [the guide](https://x.dev/guide)."), "See the guide.");
        assert_eq!(ear("At https://example.com, look."), "At a link, look.");
    }

    #[test]
    fn paths_are_said_as_their_file_name() {
        assert_eq!(ear("Edited `src/speech/text.rs` and ~/notes/todo.md."), "Edited text.rs and todo.md.");
        assert_eq!(ear("Read /etc/hosts first"), "Read hosts first");
        // Not a path.
        assert_eq!(ear("and/or `cargo test`"), "and/or cargo test");
    }

    #[test]
    fn arrows_are_words() {
        assert_eq!(ear("170 GB → 348 GB"), "170 GB to 348 GB");
    }

    #[test]
    fn rules_and_blank_lines_go() {
        assert_eq!(ear("A.\n\n---\n\nB."), "A. B.");
    }

    #[test]
    fn long_answers_stop_at_a_sentence() {
        let md = "This sentence is short. ".repeat(100);
        let said = for_ear(&md, 120);
        assert!(said.ends_with(&format!("short. {REST}")), "{said}");
        assert!(said.len() <= 120 + REST.len() + 1);
    }

    #[test]
    fn cutting_respects_characters() {
        let said = for_ear(&"æøå ".repeat(100), 51);
        assert!(said.ends_with(REST));
    }

    #[test]
    fn an_answer_of_only_code_says_so() {
        assert_eq!(ear("```\nx\n```"), "There is code on screen.");
        assert_eq!(ear(""), "");
    }
}
