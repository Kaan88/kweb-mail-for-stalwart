//! Where a script's marker comments can stand (Bulwark 1.24, `lib/sieve/scan.ts`).
//!
//! The lines that set parts of the script apart (the server rules region, the external header,
//! the away message's comment) are `#` comments. A rule's value or a rejection text can hold the
//! same line inside a string; read as a marker there, it would be written back as live Sieve on
//! the next save (Bulwark's GHSA-r8v3-4qf2-r9vw). So a marker counts only on a comment line at
//! the top level of the script: outside every quoted string, `text:` block and bracketed
//! comment (RFC 5228 2.2 to 2.4), and outside every block, test list and string list.
//!
//! Only offsets of ASCII bytes are taken, so every one of them is a character boundary.

/// Past a quoted string whose opening quote is at `i`.
fn skip_string(b: &[u8], mut i: usize) -> usize {
    i += 1;
    while i < b.len() {
        match b[i] {
            b'\\' => i += 2,
            b'"' => return i + 1,
            _ => i += 1,
        }
    }
    b.len()
}

/// Past a bracketed comment whose slash is at `i`.
fn skip_block_comment(text: &str, i: usize) -> usize {
    text.get(i + 2..).and_then(|rest| rest.find("*/")).map_or(text.len(), |n| i + 2 + n + 2)
}

/// To the line break that ends a `#` comment starting at `i`.
fn skip_hash_comment(b: &[u8], mut i: usize) -> usize {
    while i < b.len() && b[i] != b'\n' {
        i += 1;
    }
    i
}

/// Whether a `text:` string starts at `i`: the tag, not the end of a longer word.
fn starts_text_block(b: &[u8], i: usize) -> bool {
    b.len() >= i + 5
        && b[i..i + 5].eq_ignore_ascii_case(b"text:")
        && (i == 0 || !(b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_'))
}

/// Past a `text:` string starting at `i`: every line up to and including the lone ".".
fn skip_text_block(text: &str, i: usize) -> usize {
    let Some(nl) = text[i..].find('\n') else { return text.len() };
    let mut line = i + nl + 1;
    while line < text.len() {
        let next = text[line..].find('\n').map_or(text.len(), |n| line + n + 1);
        let whole = &text[line..next];
        let content = whole.strip_suffix('\n').map_or(whole, |c| c.strip_suffix('\r').unwrap_or(c));
        if content == "." {
            return next;
        }
        line = next;
    }
    text.len()
}

/// The start offsets of the lines that hold nothing but a `#` comment (blank space before it
/// allowed) at the top level of `text`. Only these lines can be markers.
pub fn top_level_comment_lines(text: &str) -> Vec<usize> {
    let b = text.as_bytes();
    let mut found = Vec::new();
    let mut depth = 0usize;
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'"' => i = skip_string(b, i),
            b'/' if b.get(i + 1) == Some(&b'*') => i = skip_block_comment(text, i),
            b'#' => {
                let start = text[..i].rfind('\n').map_or(0, |n| n + 1);
                if depth == 0 && b[start..i].iter().all(|&c| c == b' ' || c == b'\t') {
                    found.push(start);
                }
                i = skip_hash_comment(b, i);
            }
            _ if starts_text_block(b, i) => i = skip_text_block(text, i),
            c => {
                match c {
                    b'{' | b'(' | b'[' => depth += 1,
                    b'}' | b')' | b']' => depth = depth.saturating_sub(1),
                    _ => {}
                }
                i += 1;
            }
        }
    }
    found
}

/// The line that starts at `start`, without its line break.
pub fn line_at(text: &str, start: usize) -> &str {
    let line = &text[start..text[start..].find('\n').map_or(text.len(), |n| start + n)];
    line.strip_suffix('\r').unwrap_or(line)
}

/// The start of a top-level comment line that is exactly `marker` (blank space around it
/// allowed), at or after `from`.
pub fn marker_line(text: &str, marker: &str, from: usize) -> Option<usize> {
    top_level_comment_lines(text).into_iter().find(|&start| start >= from && line_at(text, start).trim() == marker)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(text: &str) -> Vec<&str> {
        top_level_comment_lines(text).into_iter().map(|s| line_at(text, s)).collect()
    }

    #[test]
    fn only_comment_lines_at_the_top_level_count() {
        let text = [
            "# one",
            "  # two",
            "keep; # after a command",
            "if true {",
            "# inside a block",
            "}",
            "if header :contains \"Subject\" \"a",
            "# inside a string",
            "\" { keep; }",
            "/*",
            "# inside a comment",
            "*/",
            "vacation text:",
            "# inside a text block",
            ".",
            ";",
            "# three",
        ]
        .join("\n");
        assert_eq!(lines(&text), ["# one", "  # two", "# three"]);
    }

    #[test]
    fn an_escaped_quote_does_not_end_a_string() {
        let text = "if header :is \"X\" \"a\\\"\n# not a comment\" { keep; }\n# yes\n";
        assert_eq!(lines(text), ["# yes"]);
    }

    #[test]
    fn a_word_ending_in_text_is_no_text_block() {
        let text = "if header :is \"X\" \"y\" { context: }\n# yes\n";
        assert_eq!(lines(text), ["# yes"]);
    }

    #[test]
    fn an_unclosed_string_hides_the_rest() {
        assert!(lines("keep \"a\n# no\n").is_empty());
        assert!(lines("/* a\n# no\n").is_empty());
    }

    #[test]
    fn a_marker_line_is_found_from_an_offset() {
        let text = "# m\nkeep;\n  # m  \n";
        assert_eq!(marker_line(text, "# m", 0), Some(0));
        assert_eq!(marker_line(text, "# m", 1), Some(10));
        assert_eq!(marker_line(text, "# x", 0), None);
    }
}
