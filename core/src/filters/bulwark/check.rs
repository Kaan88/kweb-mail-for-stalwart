//! What a rule must be before it is written: every refusal that needs no server, each naming
//! the rule. The server's own check of the script comes after.

use std::collections::HashSet;

use super::{
    generate::{attachment_types, is_valid_sieve_header_name, js_trim, EXTERNAL_HEADER},
    model::{is_valid_email, s, values_of, Rule},
    period::utc_parts,
};

/// The most rules the app writes.
pub const MAX_RULES: usize = 500;
const MAX_NAME: usize = 200;

fn label(rule: &Rule, index: usize) -> String {
    match js_trim(&rule.name) {
        "" => format!("Rule {}", index + 1),
        name => format!("The rule \"{name}\""),
    }
}

fn comparators(field: &str) -> &'static [&'static str] {
    match field {
        "from" | "to" | "cc" => &[
            "contains",
            "not_contains",
            "is",
            "not_is",
            "starts_with",
            "ends_with",
            "matches",
            "regex",
            "address_is",
            "address_contains",
            "domain_is",
        ],
        "subject" | "header" | "body" => {
            &["contains", "not_contains", "is", "not_is", "starts_with", "ends_with", "matches", "regex"]
        }
        // The envelope recipient (Bulwark 01fa979).
        "delivered_to" => &["address_is", "domain_is", "contains"],
        "size" => &["greater_than", "less_than"],
        "attachment" => &["has_any", "has_type"],
        _ => &[],
    }
}

fn has_line_break(v: &str) -> bool {
    v.contains(['\n', '\r', '\u{2028}', '\u{2029}'])
}

fn is_size(v: &str) -> bool {
    let digits = v.trim_end_matches(['K', 'M', 'G', 'k', 'm', 'g']);
    v.len() - digits.len() <= 1 && !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
}

/// What in a regular expression needs backtracking, which Stalwart refuses in a user's script
/// from 1.3.1 (`crates/sieve/src/regex.rs`, the "Linear" dialect: "look-around, back-references
/// and atomic groups are not allowed"). The syntax is fancy-regex's, which the server parses with.
/// This is a scan for those few constructs, not a parser: escapes and character classes are
/// stepped over so that a literal `(?=` inside them is not taken for one. A pattern the server
/// finds too complex, or wrong in another way, is still refused by the server's own check.
pub(crate) fn backtracking_construct(pattern: &str) -> Option<&'static str> {
    const LOOK_AROUND: &str = "a look-ahead or look-behind";
    const BACKREF: &str = "a back-reference";
    const ATOMIC: &str = "an atomic group";
    let chars: Vec<char> = pattern.chars().collect();
    let at = |i: usize| chars.get(i).copied();
    let mut i = 0;
    // The last thing read was a quantifier: a `+` right after it makes it possessive (atomic).
    let mut after_quantifier = false;
    while i < chars.len() {
        let c = chars[i];
        let quantifier = match c {
            '\\' => {
                match at(i + 1) {
                    Some('1'..='9') | Some('k') | Some('g') => return Some(BACKREF),
                    Some('K') => return Some("\\K"),
                    Some('G') => return Some("\\G"),
                    _ => {}
                }
                i += 2;
                false
            }
            '[' => {
                i = class_end(&chars, i);
                false
            }
            '(' if at(i + 1) == Some('?') => {
                match (at(i + 2), at(i + 3)) {
                    (Some('=' | '!'), _) | (Some('<'), Some('=' | '!')) => return Some(LOOK_AROUND),
                    (Some('>'), _) => return Some(ATOMIC),
                    (Some('('), _) => return Some("a condition"),
                    (Some('P'), Some('=' | '>')) => return Some(BACKREF),
                    _ => {}
                }
                i += 2;
                false
            }
            '+' if after_quantifier => return Some(ATOMIC),
            '*' | '+' => {
                i += 1;
                true
            }
            '?' => {
                i += 1;
                // `??`, `*?`, `+?`: lazy, not a new quantifier.
                !after_quantifier
            }
            '{' => match counted_repeat_end(&chars, i) {
                Some(end) => {
                    i = end + 1;
                    true
                }
                None => {
                    i += 1;
                    false
                }
            },
            _ => {
                i += 1;
                false
            }
        };
        after_quantifier = quantifier;
    }
    None
}

/// Where a character class that opens at `start` ends (just past its `]`), with nested classes,
/// POSIX classes (`[:alpha:]`), escapes, and a `]` first in the class taken as a character.
fn class_end(chars: &[char], start: usize) -> usize {
    let mut i = start + 1;
    if chars.get(i) == Some(&'^') {
        i += 1;
    }
    if chars.get(i) == Some(&']') {
        i += 1;
    }
    let mut depth = 1;
    while i < chars.len() {
        match chars[i] {
            '\\' => i += 2,
            '[' if chars.get(i + 1) == Some(&':') => {
                let close = (i + 2..chars.len().saturating_sub(1)).find(|&j| chars[j] == ':' && chars[j + 1] == ']');
                i = close.map_or(i + 1, |j| j + 2);
            }
            '[' => {
                depth += 1;
                i += 1;
                if chars.get(i) == Some(&'^') {
                    i += 1;
                }
                if chars.get(i) == Some(&']') {
                    i += 1;
                }
            }
            ']' => {
                depth -= 1;
                i += 1;
                if depth == 0 {
                    return i;
                }
            }
            _ => i += 1,
        }
    }
    i
}

/// The index of the `}` of a counted repeat (`{3}`, `{2,}`, `{2,5}`) opening at `start`.
fn counted_repeat_end(chars: &[char], start: usize) -> Option<usize> {
    let close = (start + 1..chars.len()).find(|&j| chars[j] == '}')?;
    let inside: String = chars[start + 1..close].iter().collect();
    let (low, high) = inside.split_once(',').unwrap_or((&inside, "0"));
    let digits = |s: &str| s.trim().chars().all(|c| c.is_ascii_digit());
    (!low.trim().is_empty() && digits(low) && digits(high)).then_some(close)
}

/// Refuses the first rule that cannot be written. `extensions` is what the server lists (empty:
/// not known, nothing is gated on it).
pub fn check_rules(rules: &[Rule], extensions: &[String]) -> Result<(), String> {
    if rules.len() > MAX_RULES {
        return Err(format!("There are more than {MAX_RULES} rules; remove some."));
    }
    let has = |e: &str| extensions.is_empty() || extensions.iter().any(|x| x == e);
    let mut ids = HashSet::new();
    for (index, rule) in rules.iter().enumerate() {
        let who = label(rule, index);
        if rule.id.is_empty() || !ids.insert(rule.id.as_str()) {
            return Err(format!("{who} has no id of its own."));
        }
        if js_trim(&rule.name).is_empty() {
            return Err(format!("{who} needs a name."));
        }
        if rule.name.chars().count() > MAX_NAME {
            return Err(format!("{who} has a name longer than {MAX_NAME} characters."));
        }
        if rule.conditions.is_empty() {
            return Err(format!("{who} has no condition."));
        }
        if rule.actions.is_empty() {
            return Err(format!("{who} has no action."));
        }
        for c in &rule.conditions {
            let field = s(c, "field").unwrap_or("");
            let comparator = s(c, "comparator").unwrap_or("");
            if field == "all" {
                continue;
            }
            let allowed = comparators(field);
            if allowed.is_empty() {
                return Err(format!("{who} has a condition on \"{field}\", which this app does not know."));
            }
            if !allowed.contains(&comparator) {
                return Err(format!("{who} cannot test {field} with \"{comparator}\"."));
            }
            if comparator == "regex" && !has("regex") {
                return Err(format!("{who} uses a regular expression, which this server does not support."));
            }
            if field == "body" && !has("body") {
                return Err(format!("{who} looks into the message text, which this server does not support."));
            }
            if field == "delivered_to" && !has("envelope") {
                return Err(format!(
                    "{who} tests the address mail was delivered to, which this server does not support."
                ));
            }
            if field == "attachment" && !has("mime") {
                return Err(format!("{who} tests attachments, which this server does not support."));
            }
            if field == "header" && !is_valid_sieve_header_name(js_trim(s(c, "headerName").unwrap_or(""))) {
                return Err(format!("{who} names a header with something other than letters, digits, - and _ in it."));
            }
            if comparator == "has_any" {
                continue;
            }
            let values = values_of(c);
            if values.iter().any(|v| has_line_break(v)) {
                return Err(format!("{who} has a condition value with a line break in it."));
            }
            if values.iter().all(|v| js_trim(v).is_empty()) {
                return Err(format!("{who} has a condition without a value."));
            }
            // "*.*" names no type: the rule would be left out of the script while it shows as on.
            if field == "attachment" && attachment_types(&values).is_empty() {
                return Err(format!(
                    "{who} looks for a type of attachment without naming one. For any file, use \"has an attachment\"."
                ));
            }
            if comparator == "regex" {
                if let Some(kind) = values.iter().find_map(|v| backtracking_construct(js_trim(v))) {
                    return Err(format!(
                        "{who} uses {kind} in a regular expression, which the server does not allow in filters."
                    ));
                }
            }
            if field == "size" && !values.first().is_some_and(|v| is_size(js_trim(v))) {
                return Err(format!("{who} has a size that is not a number (with K, M or G)."));
            }
        }
        for a in &rule.actions {
            let raw = s(a, "value").unwrap_or("");
            let value = js_trim(raw);
            let kind = s(a, "type").unwrap_or("");
            if kind == "reject" {
                // A line of its own like the external header would be taken for it on reading.
                if raw.contains(['\r', '\u{2028}', '\u{2029}']) {
                    return Err(format!("{who} has a rejection text with a line break other than a new line."));
                }
                if raw.lines().any(|l| l.trim() == EXTERNAL_HEADER) {
                    return Err(format!("{who} has a rejection text with a line this app keeps for itself."));
                }
            } else if has_line_break(raw) || s(a, "mailboxId").is_some_and(has_line_break) {
                return Err(format!("{who} has an action value with a line break in it."));
            }
            // addflag splits its argument on spaces: one label must stay one flag.
            if kind == "add_label" && raw.chars().any(|c| c.is_whitespace() || c.is_control()) {
                return Err(format!("{who} has a label with a space or a control character in it."));
            }
            match kind {
                "move" | "copy" if value.is_empty() => return Err(format!("{who} has no folder to put mail in.")),
                "forward" if !is_valid_email(value) => {
                    return Err(format!("{who} forwards to \"{value}\", which is not an address."))
                }
                "reject" if value.is_empty() => return Err(format!("{who} has no text for rejecting.")),
                "add_label" if value.is_empty() => return Err(format!("{who} has no label.")),
                "move" | "copy" | "forward" | "reject" | "add_label" | "mark_read" | "star" | "discard" | "keep"
                | "stop" => {}
                other => return Err(format!("{who} has an action \"{other}\", which this app does not know.")),
            }
        }
        if let (Some(from), Some(until)) = (&rule.active_from, &rule.active_until) {
            if utc_parts(from) > utc_parts(until) {
                return Err(format!("{who} ends before it starts."));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::filters::bulwark::json::J;

    fn rule(text: &str) -> Rule {
        Rule::from_j(&J::parse(text).unwrap()).unwrap()
    }

    const OK: &str = r#"{"id":"1","name":"N","enabled":true,"matchType":"all","conditions":[{"field":"from","comparator":"contains","value":"a"}],"actions":[{"type":"move","value":"A"}],"stopProcessing":false}"#;

    #[test]
    fn a_good_rule_passes_and_each_fault_is_named() {
        assert!(check_rules(&[rule(OK)], &[]).is_ok());
        let cases = [
            (OK.replace("\"name\":\"N\"", "\"name\":\" \""), "needs a name"),
            (OK.replace("\"value\":\"a\"", "\"value\":\"\""), "without a value"),
            (OK.replace("\"value\":\"A\"", "\"value\":\"\""), "no folder"),
            (OK.replace("contains", "has_type"), "cannot test"),
            (OK.replace("\"move\",\"value\":\"A\"", "\"forward\",\"value\":\"nope\""), "not an address"),
            (OK.replace("\"conditions\":[{\"field\":\"from\",\"comparator\":\"contains\",\"value\":\"a\"}]", "\"conditions\":[]"), "no condition"),
            (OK.replace("\"field\":\"from\"", "\"field\":\"header\",\"headerName\":\"X Y\""), "header"),
            (OK.replace("\"stopProcessing\":false", "\"stopProcessing\":false,\"activeFrom\":\"2026-10-06T00:00:00Z\",\"activeUntil\":\"2026-10-05T00:00:00Z\""), "ends before"),
        ];
        for (text, word) in cases {
            let err = check_rules(&[rule(&text)], &[]).unwrap_err();
            assert!(err.contains(word), "{err}");
        }
        let any_file = |v: &str| {
            let c = OK.replace("\"from\"", "\"attachment\"").replace("contains", "has_type");
            check_rules(&[rule(&c.replace("\"value\":\"a\"", &format!("\"value\":\"{v}\"")))], &[])
        };
        for v in ["*.*", "*", ".", "*. "] {
            assert!(any_file(v).unwrap_err().contains("without naming one"), "{v}");
        }
        assert!(any_file("*.pdf").is_ok());
        let regex = OK.replace("contains", "regex");
        assert!(check_rules(&[rule(&regex)], &["fileinto".to_string()]).unwrap_err().contains("regular expression"));
        assert!(check_rules(&[rule(OK), rule(OK)], &[]).unwrap_err().contains("own"));
    }

    #[test]
    fn regular_expressions_that_need_backtracking_are_refused() {
        let refused = [
            ("foo(?=bar)", "look-ahead"),
            ("foo(?!bar)", "look-ahead"),
            ("(?<=a)b", "look-ahead"),
            ("(?<!a)b", "look-ahead"),
            ("(?>ab|a)c", "atomic group"),
            ("a++b", "atomic group"),
            ("a*+", "atomic group"),
            ("a?+", "atomic group"),
            ("a{2,3}+", "atomic group"),
            ("(a)\\1", "back-reference"),
            ("(?<x>a)\\k<x>", "back-reference"),
            ("(?P<x>a)(?P=x)", "back-reference"),
            ("(a)?(?(1)b|c)", "a condition"),
            ("ab\\Kc", "\\K"),
            ("\\Gab", "\\G"),
        ];
        for (pattern, word) in refused {
            assert!(backtracking_construct(pattern).is_some_and(|k| k.contains(word)), "{pattern}");
        }
        let allowed = [
            "^(foo|bar)+$",
            "a+?b*?c??",
            "[(?=]x",
            "[]\\\\(?=]",
            "[[:alpha:](?!]+",
            "\\(?=x\\)",
            "\\\\1",
            "(?i)invoice\\s+#?\\d{3,}",
            "(?<year>\\d{4})-(?:\\d{2})",
            "(?P<n>a)",
            "x{a}+",
            "\\p{Greek}+\\x{41}",
            "a{2}b",
        ];
        for pattern in allowed {
            assert_eq!(backtracking_construct(pattern), None, "{pattern}");
        }
        let with = |v: &str| {
            let value = serde_json::to_string(v).unwrap();
            OK.replace(
                "\"comparator\":\"contains\",\"value\":\"a\"",
                &format!("\"comparator\":\"regex\",\"value\":{value}"),
            )
        };
        let err = check_rules(&[rule(&with("invoice(?!s)"))], &[]).unwrap_err();
        assert!(err.contains("The rule \"N\"") && err.contains("look-ahead"), "{err}");
        assert!(check_rules(&[rule(&with("invoices?"))], &[]).is_ok());
    }

    #[test]
    fn labels_stay_one_flag_and_values_stay_one_line() {
        let label = |v: &str| OK.replace("\"move\",\"value\":\"A\"", &format!("\"add_label\",\"value\":\"{v}\""));
        assert!(check_rules(&[rule(&label("work"))], &[]).is_ok());
        for bad in ["a b", "a\\tb", "a\\u0001b", " work "] {
            assert!(check_rules(&[rule(&label(bad))], &[]).unwrap_err().contains("label"), "{bad}");
        }
        let broken = OK.replace("\"value\":\"a\"", "\"value\":\"a\\nb\"");
        assert!(check_rules(&[rule(&broken)], &[]).unwrap_err().contains("line break"));
        let moved = OK.replace("\"value\":\"A\"", "\"value\":\"A\\nB\"");
        assert!(check_rules(&[rule(&moved)], &[]).unwrap_err().contains("line break"));
        let reject = |t: &str| OK.replace("\"move\",\"value\":\"A\"", &format!("\"reject\",\"value\":\"{t}\""));
        assert!(check_rules(&[rule(&reject("No.\\nThanks."))], &[]).is_ok());
        assert!(check_rules(&[rule(&reject("No.\\r\\nThanks."))], &[]).unwrap_err().contains("line break"));
        let header = reject(&format!("No.\\n{}\\nx", EXTERNAL_HEADER));
        assert!(check_rules(&[rule(&header)], &[]).unwrap_err().contains("keeps for itself"));
    }
}
