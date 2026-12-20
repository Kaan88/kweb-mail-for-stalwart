//! Reading a script the way Bulwark's store does, without parsing Sieve.
//!
//! The rules come from the JSON in the metadata comment. Everything after the part the app
//! writes from those rules is the external section (rules other tools made), kept as text. The
//! only Sieve this reads is the `require` line's list of strings. The part the app writes is
//! found by generating it again: when the script starts with exactly that, the rest is
//! external; when it does not (another Bulwark version wrote it), the external header marks the
//! rest, and without the header the script is opaque: shown, never rewritten.
//!
//! Apart from that, [`is_stalwart_away_script`] recognises the one script Stalwart up to 1.1
//! generates for the away message, as a fixed shape compared piece by piece (not parsed).

use super::{
    generate::{
        escape_string, generate, generate_before_1_24, js_trim, mentions_include, Options, EXTERNAL_HEADER,
        SERVER_RULES_BEGIN, SERVER_RULES_END,
    },
    model::{Metadata, METADATA_BEGIN, METADATA_END},
    scan::{line_at, marker_line},
};

#[derive(Debug, Clone, PartialEq)]
pub enum Reading {
    /// Blank: no rules and nothing to keep.
    Empty,
    /// No metadata comment: written by something else. Shown, never rewritten.
    Foreign,
    /// A metadata comment that cannot be read, or a script whose rule part is not what the
    /// comment says and has nothing to mark where the external part begins.
    Opaque,
    Rules(Box<Parsed>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Parsed {
    pub meta: Metadata,
    /// The `require` tokens the script had that nothing of ours accounts for (`include` is
    /// ours, unless the external part uses it).
    pub external_requires: Vec<String>,
    /// The external section as text, trimmed.
    pub external: String,
    /// The rule part of the script is not what this code writes from the metadata (another
    /// version wrote it): saving writes it as this code does.
    pub differs: bool,
    /// The script the away message's include names, as written ("vacation" or Stalwart 1.2's
    /// "managed"); `None` when there is no include or its name was not found.
    pub vacation_script_name: Option<String>,
    /// The include stands outside the audience test and runs for every sender: the away message
    /// was off when the script was written.
    pub vacation_audience_idle: bool,
    /// The server rules region (Bulwark 1.22), trimmed; "" when there is none.
    pub server_rules: String,
}

/// The strings of the `require` statement at the start of `s` (after blank space), and the text
/// after its `;`. `Ok(None)` when the text does not start with one.
fn require_statement(s: &str) -> Result<Option<(Vec<String>, &str)>, ()> {
    let t = s.trim_start();
    let Some(after) = t.strip_prefix("require") else { return Ok(None) };
    if after.chars().next().is_some_and(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Ok(None);
    }
    let mut tokens = Vec::new();
    let mut chars = after.char_indices().peekable();
    let mut in_list = false;
    while let Some((i, c)) = chars.next() {
        match c {
            c if c.is_whitespace() => {}
            '[' if !in_list => in_list = true,
            ']' if in_list => in_list = false,
            ',' if in_list => {}
            '"' => {
                let mut token = String::new();
                loop {
                    match chars.next() {
                        Some((_, '"')) => break,
                        Some((_, '\\')) => token.push(chars.next().ok_or(())?.1),
                        Some((_, c)) => token.push(c),
                        None => return Err(()),
                    }
                }
                tokens.push(token);
            }
            ';' if !in_list => return Ok(Some((tokens, &after[i + 1..]))),
            _ => return Err(()),
        }
    }
    Err(())
}

/// The index just past the line holding `at`.
fn line_end(text: &str, at: usize) -> usize {
    text[at..].find('\n').map_or(text.len(), |n| at + n + 1)
}

/// The first server rules region in `text` (Bulwark's `extractServerRules`): the text without it,
/// and what sits between the markers, trimmed. `None` when there is none or its end is missing.
/// Both markers count only as comment lines at the top level (Bulwark 1.24): the same lines inside
/// a rule's value are data.
pub fn server_rules_region(text: &str) -> Option<(String, String)> {
    let begin = marker_line(text, SERVER_RULES_BEGIN, 0)?;
    let inside = line_end(text, begin);
    let end = marker_line(text, SERVER_RULES_END, inside)?;
    let after = line_end(text, end);
    Some((format!("{}{}", &text[..begin], &text[after..]), js_trim(&text[inside..end]).to_string()))
}

/// How the part the app writes was written, beyond the metadata.
#[derive(Debug, Clone, Default, PartialEq)]
struct How {
    name: Option<String>,
    idle: bool,
    server_rules: String,
}

/// The name in the away message's include statement and whether it stands outside the audience
/// test (Bulwark's parser: the first `include` statement on a line of its own in the block that
/// "# Vacation auto-reply" opens).
fn vacation_include(text: &str, meta: &Metadata) -> (Option<String>, bool) {
    if !meta.include_vacation {
        return (None, false);
    }
    let Some(comment) = marker_line(text, "# Vacation auto-reply", 0) else { return (None, false) };
    let block_end = text[comment..].find("\n\n").map_or(text.len(), |n| comment + n);
    let block = &text[comment..block_end];
    let mut at = 0;
    for line in block.split_inclusive('\n') {
        let t = line.trim_start_matches([' ', '\t']);
        if let Some(rest) =
            t.strip_prefix("include").filter(|r| !r.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_'))
        {
            if let Some(q) = rest.find(['"', ';']).filter(|&q| rest.as_bytes()[q] == b'"') {
                let mut name = String::new();
                let mut chars = rest[q + 1..].chars();
                let mut closed = false;
                while let Some(c) = chars.next() {
                    match c {
                        '"' => {
                            closed = true;
                            break;
                        }
                        '\\' => name.extend(chars.next()),
                        c => name.push(c),
                    }
                }
                let tail: String = chars.collect();
                if closed && tail.trim_start_matches([' ', '\t']).starts_with(';') && !name.is_empty() {
                    let before = block[..at].trim_end();
                    let idle = meta.vacation_audience.is_some() && !before.ends_with('{');
                    return (Some(name), idle);
                }
            }
        }
        at += line.len();
    }
    (None, false)
}

fn options<'a>(how: &'a How, meta: &Metadata, tokens: &'a [String], extensions: &'a [String]) -> Options<'a> {
    Options {
        external_requires: tokens,
        include_vacation: meta.include_vacation,
        vacation_script_name: how.name.as_deref().unwrap_or(""),
        vacation_audience_idle: how.idle,
        server_rules: &how.server_rules,
        extensions,
    }
}

/// The text after the rule part when `text` starts with what the generator writes from `meta`.
fn exact_match<'a>(
    text: &'a str,
    meta: &Metadata,
    how: &How,
    tokens: &[String],
    extensions: &[String],
) -> Option<&'a str> {
    let expected = generate(meta, "", &options(how, meta, tokens, extensions));
    let expected = expected.strip_suffix('\n').unwrap_or(&expected);
    text.strip_prefix(expected).filter(|rest| rest.is_empty() || rest.starts_with('\n'))
}

/// [`exact_match`] for the rule part as Bulwark 1.22 and 1.23 wrote it, with the line breaks of a
/// value that names one line kept.
fn match_before_1_24<'a>(
    text: &'a str,
    meta: &Metadata,
    how: &How,
    tokens: &[String],
    extensions: &[String],
) -> Option<&'a str> {
    let expected = generate_before_1_24(meta, "", &options(how, meta, tokens, extensions));
    let expected = expected.strip_suffix('\n').unwrap_or(&expected);
    text.strip_prefix(expected).filter(|rest| rest.is_empty() || rest.starts_with('\n'))
}

/// The text after the rule part when `text` starts with what the generator writes from `meta`
/// for the server's extensions with the spam guard's and mailbox ids' ones added or taken away.
fn variant_match<'a>(
    text: &'a str,
    meta: &Metadata,
    how: &How,
    tokens: &[String],
    extensions: &[String],
) -> Option<&'a str> {
    const GUARD: [&str; 2] = ["spamtestplus", "relational"];
    let base: Vec<String> =
        extensions.iter().filter(|e| !GUARD.contains(&e.as_str()) && *e != "mailboxid").cloned().collect();
    // A part written without the guard or mailbox ids has no token for them: a script that names
    // the extension and lacks the part was edited by hand and stays opaque.
    let named = |t: &str| tokens.iter().any(|x| x == t);
    let combos = [(false, false), (false, true), (true, false), (true, true)];
    combos
        .into_iter()
        .filter(|&(guard, mailboxid)| (guard || !named("spamtestplus")) && (mailboxid || !named("mailboxid")))
        .find_map(|(guard, mailboxid)| {
            let mut ext = base.clone();
            if guard {
                ext.extend(GUARD.iter().map(|e| e.to_string()));
            }
            if mailboxid {
                ext.push("mailboxid".into());
            }
            exact_match(text, meta, how, tokens, &ext)
        })
}

/// The metadata of a script whose comment can be read, whatever follows it.
pub fn metadata_of(raw: &str) -> Option<Metadata> {
    let text = raw.replace("\r\n", "\n");
    let begin = text.find(METADATA_BEGIN)?;
    if !text[..begin].trim().is_empty() {
        return None;
    }
    let json_from = begin + METADATA_BEGIN.len();
    let end = text[json_from..].find(METADATA_END)? + json_from;
    Metadata::from_json(&text[json_from..end])
}

/// A script without a metadata comment that holds nothing but its `require` and the server rules
/// region (a host made it to run its own rules): read as no rules with the region kept, as
/// Bulwark 1.22 does.
fn only_server_rules(text: &str) -> Option<Parsed> {
    let (cleaned, server_rules) = server_rules_region(text)?;
    let (tokens, rest) = match require_statement(&cleaned) {
        Ok(Some((tokens, rest))) => (tokens, rest),
        Ok(None) => (Vec::new(), cleaned.as_str()),
        Err(()) => return None,
    };
    if !rest.trim().is_empty() || server_rules.is_empty() {
        return None;
    }
    Some(Parsed {
        meta: Metadata::default(),
        external_requires: tokens.into_iter().filter(|t| t != "include").collect(),
        external: String::new(),
        differs: true,
        vacation_script_name: None,
        vacation_audience_idle: false,
        server_rules,
    })
}

/// `text` with the `require` statement after `head_end` written as the generator writes it (sorted,
/// each token once), and whether that changed it.
fn canonical_require(text: String, head_end: usize) -> (String, bool) {
    let after = &text[head_end..];
    let Ok(Some((tokens, rest))) = require_statement(after) else { return (text, false) };
    let lead = after.len() - after.trim_start().len();
    let sorted: std::collections::BTreeSet<&String> = tokens.iter().collect();
    let list: Vec<String> = sorted.iter().map(|t| format!("\"{}\"", escape_string(t))).collect();
    let canon = format!("{}{}require [{}];{rest}", &text[..head_end], &after[..lead], list.join(", "));
    match canon == text {
        true => (text, false),
        false => (canon, true),
    }
}

/// What a script says. `extensions` is what the server lists (the same list that decided
/// what the script's author wrote).
pub fn read(raw: &str, extensions: &[String]) -> Reading {
    let text = raw.replace("\r\n", "\n");
    if text.trim().is_empty() {
        return Reading::Empty;
    }
    let Some(begin) = text.find(METADATA_BEGIN) else {
        return match only_server_rules(&text) {
            Some(parsed) => Reading::Rules(Box::new(parsed)),
            None => Reading::Foreign,
        };
    };
    if !text[..begin].trim().is_empty() {
        return Reading::Opaque;
    }
    let json_from = begin + METADATA_BEGIN.len();
    let Some(end) = text[json_from..].find(METADATA_END).map(|e| e + json_from) else { return Reading::Opaque };
    let Some(meta) = Metadata::from_json(&text[json_from..end]) else { return Reading::Opaque };
    let head_end = end + METADATA_END.len();
    // The `require` list in the order and form the generator writes it: its order means nothing,
    // and a host that adds `include` for its server rules may put it first.
    let (text, reordered) = canonical_require(text, head_end);
    // The server rules region is the host's, kept as it is wherever it stands; it is written back
    // first after `require`.
    let region = server_rules_region(&text[head_end..]);
    let cleaned = match &region {
        Some((rest, _)) => format!("{}{rest}", &text[..head_end]),
        None => text.clone(),
    };
    let (tokens, body_from) = match require_statement(&cleaned[head_end..]) {
        Ok(Some((tokens, rest))) => (tokens, cleaned.len() - rest.len()),
        Ok(None) => (Vec::new(), head_end),
        Err(()) => return Reading::Opaque,
    };
    let (name, idle) = vacation_include(&cleaned[body_from..], &meta);
    let how = How { name, idle, server_rules: region.as_ref().map(|(_, r)| r.clone()).unwrap_or_default() };

    // Ours as written here; then as written for other extensions, or with the line breaks Bulwark
    // 1.22 and 1.23 kept in values; then, for a region that stood elsewhere, ours without it.
    let exact = exact_match(&text, &meta, &how, &tokens, extensions);
    let variant = match exact {
        Some(_) => None,
        None => variant_match(&text, &meta, &how, &tokens, extensions)
            .or_else(|| match_before_1_24(&text, &meta, &how, &tokens, extensions)),
    };
    let moved = match (exact.or(variant), &region) {
        (None, Some(_)) => {
            let bare = How { server_rules: String::new(), ..how.clone() };
            exact_match(&cleaned, &meta, &bare, &tokens, extensions)
                .or_else(|| variant_match(&cleaned, &meta, &bare, &tokens, extensions))
        }
        _ => None,
    };
    let (external_text, differs) = match (exact, variant.or(moved)) {
        (Some(rest), _) => {
            let rest = js_trim(rest);
            (js_trim(rest.strip_prefix(EXTERNAL_HEADER).unwrap_or(rest)).to_string(), false)
        }
        (None, Some(rest)) => {
            // Written by this generator when the server offered other extensions (it gained or
            // lost the spam test or mailbox ids since), by Bulwark 1.22 or 1.23 with a line break
            // in a value, or with the server rules elsewhere: ours all the same, written anew on
            // save.
            let rest = js_trim(rest);
            (js_trim(rest.strip_prefix(EXTERNAL_HEADER).unwrap_or(rest)).to_string(), true)
        }
        _ => {
            // Another version wrote the rule part. The header, on a line of its own, marks
            // where the external part begins: only at the top level, never inside a rule's value.
            let from = marker_line(&cleaned[body_from..], EXTERNAL_HEADER, 0).map(|start| {
                let at = body_from + start;
                at + line_at(&cleaned, at).find(EXTERNAL_HEADER).unwrap_or(0)
            });
            match from {
                Some(i) => (js_trim(&cleaned[i + EXTERNAL_HEADER.len()..]).to_string(), true),
                None => return Reading::Opaque,
            }
        }
    };
    let keep_include = mentions_include(&external_text);
    // Read through another set of extensions, a token the server no longer lists was ours
    // (the server would refuse it in a script anyway).
    let gone = |t: &String| variant.is_some() && !extensions.is_empty() && !extensions.contains(t);
    let external_requires = tokens.into_iter().filter(|t| (t != "include" || keep_include) && !gone(t)).collect();
    Reading::Rules(Box::new(Parsed {
        meta,
        external_requires,
        external: external_text,
        differs: differs || reordered,
        vacation_script_name: how.name,
        vacation_audience_idle: how.idle,
        server_rules: how.server_rules,
    }))
}

/// The text after Sieve comments and blank space at the start of `text` (`#` to the end of the
/// line, `/* ... */`); `None` when a block comment does not end.
fn after_comments(mut text: &str) -> Option<&str> {
    loop {
        text = text.trim_start();
        if text.starts_with('#') {
            text = &text[line_end(text, 0)..];
        } else if let Some(rest) = text.strip_prefix("/*") {
            text = &rest[rest.find("*/")? + 2..];
        } else {
            return Some(text);
        }
    }
}

/// The `require` tokens a script starts with, after its comments (the metadata comment among
/// them) and with the server rules region taken out; empty when it starts with none or the list
/// cannot be read. The only Sieve this reads.
pub fn leading_requires(raw: &str) -> Vec<String> {
    let text = raw.replace("\r\n", "\n");
    let text = server_rules_region(&text).map_or(text, |(rest, _)| rest);
    match after_comments(&text).map(require_statement) {
        Some(Ok(Some((tokens, _)))) => tokens,
        _ => Vec::new(),
    }
}

/// A string as the away script's builder writes it (only `\` and `"` escaped, each with a `\`),
/// after its opening quote: its text and what follows the closing quote.
fn builder_string(s: &str) -> Option<(String, &str)> {
    let mut out = String::new();
    let mut chars = s.char_indices();
    while let Some((i, c)) = chars.next() {
        match c {
            '"' => return Some((out, &s[i + 1..])),
            '\\' => match chars.next() {
                Some((_, e @ ('\\' | '"'))) => out.push(e),
                _ => return None,
            },
            c => out.push(c),
        }
    }
    None
}

/// Whether `raw` is exactly the script Stalwart up to 1.1 writes for the away message
/// (`crates/jmap/src/vacation/set.rs`, `build_script`, the same from 0.5 to 1.1.1):
///
/// ```text
/// require ["vacation", "relational", "date"];
///
/// if currentdate :value "ge" "iso8601" "<from>" {     (with a start date)
/// if currentdate :value "le" "iso8601" "<until>" {    (with an end date)
/// vacation :mime :subject "<subject>" "<MIME body>";  (":subject" only with a subject)
/// }                                                    (one per date)
/// ```
///
/// with CRLF line ends. This recognises that one generated shape, nothing else: on Stalwart 1.2
/// "vacation" is an ordinary name, and a script of that name is the away message's leftover only
/// when it is this.
pub fn is_stalwart_away_script(raw: &str) -> bool {
    let text = raw.replace("\r\n", "\n");
    let Some(mut rest) = text.strip_prefix("require [\"vacation\", \"relational\", \"date\"];\n\n") else {
        return false;
    };
    let mut blocks = 0;
    for op in ["ge", "le"] {
        let head = format!("if currentdate :value \"{op}\" \"iso8601\" \"");
        let Some(after) = rest.strip_prefix(head.as_str()) else { continue };
        let Some(end) = after.find('"') else { return false };
        let date = &after[..end];
        if date.is_empty() || !date.chars().all(|c| c.is_ascii_digit() || "-:.TZ+".contains(c)) {
            return false;
        }
        let Some(next) = after[end + 1..].strip_prefix(" {\n") else { return false };
        rest = next;
        blocks += 1;
    }
    let Some(mut rest) = rest.strip_prefix("vacation :mime ") else { return false };
    if let Some(after) = rest.strip_prefix(":subject \"") {
        match builder_string(after) {
            Some((subject, next)) if !subject.contains(['\r', '\n']) => match next.strip_prefix(' ') {
                Some(next) => rest = next,
                None => return false,
            },
            _ => return false,
        }
    }
    let Some((_, next)) = rest.strip_prefix('"').and_then(builder_string) else { return false };
    let Some(mut rest) = next.strip_prefix(";\n") else { return false };
    for _ in 0..blocks {
        let Some(next) = rest.strip_prefix("}\n") else { return false };
        rest = next;
    }
    rest.is_empty()
}

#[cfg(test)]
mod tests;
