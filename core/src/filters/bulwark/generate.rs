//! The script Bulwark writes (`lib/sieve/generator.ts`), byte for byte. Every string, the order
//! of the sections, the `require` list, the spam guard, the period tests and the vacation
//! include come from there; where this differs from it, a client that reads the script back
//! would see another script than the one it wrote.
//!
//! Nothing a user types can add a statement: every string is escaped as Bulwark escapes it
//! (`"` and `\`), a value that names one line is written on one line, a rule name is one line,
//! numbers and header names are checked, and the JSON in the metadata comment cannot contain
//! `*/`.

use std::collections::BTreeSet;

use super::{
    json::J,
    model::{s, single_line, uses_regex, values_of, Audience, Forward, Metadata, Rule, METADATA_BEGIN, METADATA_END},
    period::{period_tests, supports_periods, PERIOD_REQUIRES},
};

/// The reserved script the server keeps for the away message (Stalwart up to 1.1).
pub const VACATION_SCRIPT_NAME: &str = "vacation";
/// Stalwart 1.2 keeps the away message, with its own mail rules and sender lists, in one
/// read-only script of this name, compared without case (Bulwark a1cec99).
pub const MANAGED_SCRIPT_NAME: &str = "managed";
/// The first line of the server rules region (Bulwark 1.22, `lib/sieve/server-rules.ts`).
pub const SERVER_RULES_BEGIN: &str = "# --- Server rules (managed outside Bulwark) ---";
/// Its last line.
pub const SERVER_RULES_END: &str = "# --- End of server rules ---";

/// Stalwart 1.2's "managed" script.
pub fn is_managed_script_name(name: &str) -> bool {
    name.eq_ignore_ascii_case(MANAGED_SCRIPT_NAME)
}

/// A script the server writes for the away message ("vacation", or "managed" on 1.2): never
/// written, never the filters.
pub fn is_server_vacation_script(name: &str) -> bool {
    name.eq_ignore_ascii_case(VACATION_SCRIPT_NAME) || is_managed_script_name(name)
}
/// The comment that marks the forwarding block as Bulwark's.
pub const VACATION_FORWARD_MARKER: &str = "# Vacation forwarding";
/// The comment above the external section.
pub const EXTERNAL_HEADER: &str = "# --- External rules (managed outside Bulwark) ---";

const SPAM_GUARD: &str = "not spamtest :percent :value \"ge\" :comparator \"i;ascii-numeric\" \"50\"";
const SPAM_GUARD_REQUIRES: [&str; 3] = ["spamtestplus", "relational", "comparator-i;ascii-numeric"];

/// What the server offers, and what else the script carries.
#[derive(Debug, Clone, Default)]
pub struct Options<'a> {
    /// `require` tokens of the external section (and of whatever was in the script before).
    pub external_requires: &'a [String],
    /// Run the server's away message script from this one.
    pub include_vacation: bool,
    /// The script that include names: "vacation" when empty, "managed" on Stalwart 1.2.
    pub vacation_script_name: &'a str,
    /// The away message is off: an include that stays (the one of "managed") is written for every
    /// sender and the audience waits in the metadata.
    pub vacation_audience_idle: bool,
    /// The server rules region as read (trimmed), written first after `require`.
    pub server_rules: &'a str,
    /// The server's `sieveExtensions`.
    pub extensions: &'a [String],
}

impl Options<'_> {
    fn script_name(&self) -> &str {
        match self.vacation_script_name {
            "" => VACATION_SCRIPT_NAME,
            name => name,
        }
    }
}

/// Whether `text` has the word `include`, in any case (JavaScript's `/\binclude\b/i`).
pub fn mentions_include(text: &str) -> bool {
    let text = text.to_ascii_lowercase();
    let bytes = text.as_bytes();
    text.match_indices("include").any(|(i, w)| {
        let word = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
        (i == 0 || !word(bytes[i - 1])) && bytes.get(i + w.len()).is_none_or(|b| !word(*b))
    })
}

/// `JSON.stringify` writes a string; this is for the Sieve one: `\` and `"` escaped.
pub fn escape_string(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}

fn quoted(value: &str) -> String {
    format!("\"{}\"", escape_string(value))
}

/// The Bulwark version whose form is written, where the forms differ, newest first. A version wrote
/// every form that ended after it (Bulwark 1.26, `lib/sieve/old-forms.ts`).
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd)]
enum Form {
    Present,
    /// `*`, `?` and `\` in "starts with" and "ends with" were wildcards.
    Before1_26,
    /// The line breaks of a value that names one line were kept.
    Before1_24,
    /// Every comparison of the body but "is" was "contains".
    Before1_21_3,
    /// A regular expression was "contains".
    Before1_20,
    /// No stop after a last discard or reject.
    Before1_13,
    /// "Address is" and "domain is" were "contains".
    Before1_12,
    /// Actions as listed, a forward without its copy, no folder ids and no spam test.
    Before1_11,
    /// "Keep" was the command of that name.
    Before1_10,
    /// The name of an attachment was looked for in one header (test builds).
    Before1_7_3,
    /// A label without its prefix.
    Before1_4_14,
}

thread_local! {
    /// Other than the present form only inside [`generate_as`].
    static FORM: std::cell::Cell<Form> = const { std::cell::Cell::new(Form::Present) };
}

fn form() -> Form {
    FORM.with(std::cell::Cell::get)
}

/// A value that names one line, as it is written: on one line ([`single_line`]), or as it was
/// when [`generate_before_1_24`] is writing.
fn one_line(value: &str) -> String {
    if form() >= Form::Before1_24 {
        value.to_string()
    } else {
        single_line(value)
    }
}

/// `value` as a part of a `:matches` pattern: its `*`, `?` and `\` stand for themselves (Bulwark
/// 1.26); before, they were wildcards.
fn pattern(value: &str) -> String {
    match form() {
        Form::Present => value.replace('\\', "\\\\").replace('*', "\\*").replace('?', "\\?"),
        _ => value.to_string(),
    }
}

/// [`quoted`] after [`one_line`].
fn quoted_line(value: &str) -> String {
    quoted(&one_line(value))
}

/// The script as Bulwark 1.22 and 1.23 (and this app before) wrote it: a value that names one
/// line kept its line breaks. Only for recognising such a script when it is read; a save writes
/// with [`generate`].
pub fn generate_before_1_24(meta: &Metadata, external: &str, opts: &Options) -> String {
    generate_as(Form::Before1_24, meta, external, opts)
}

/// The script as Bulwark 1.24 and 1.25 (and this app up to 0.3.8) wrote it: `*`, `?` and `\` in
/// "starts with" and "ends with" were wildcards, and "address contains" was written as "contains".
/// Only for recognising such a script, as [`generate_before_1_24`].
pub fn generate_before_1_26(meta: &Metadata, external: &str, opts: &Options) -> String {
    generate_as(Form::Before1_26, meta, external, opts)
}

fn generate_as(form: Form, meta: &Metadata, external: &str, opts: &Options) -> String {
    in_form(form, || generate(meta, external, opts))
}

fn in_form<T>(form: Form, write: impl FnOnce() -> T) -> T {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            FORM.with(|f| f.set(Form::Present));
        }
    }
    FORM.with(|f| f.set(form));
    let _reset = Reset;
    write()
}

/// The comparator that is written today as `comparator` was then.
fn comparator_then<'a>(field: &str, comparator: &'a str) -> &'a str {
    let form = form();
    let as_contains = (form >= Form::Before1_21_3 && field == "body" && !matches!(comparator, "is" | "regex"))
        || (form >= Form::Before1_20 && comparator == "regex")
        || (form >= Form::Before1_12 && matches!(comparator, "address_is" | "domain_is"));
    if as_contains {
        "contains"
    } else {
        comparator
    }
}

/// The blocks earlier versions wrote for `rule`, on every kind of server, that are not what is
/// written today. Bulwark 1.26.1 took such a block for someone else's, wrote the rule again and
/// left the old block in the external section, where it kept running.
pub fn earlier_blocks(rule: &Rule) -> Vec<String> {
    const SERVERS: [&[&str]; 4] =
        [&[], &["mailboxid"], &["spamtestplus", "relational"], &["mailboxid", "spamtestplus", "relational"]];
    let written = |form: Form| -> Vec<String> {
        let kinds = if form >= Form::Before1_11 { 1 } else { SERVERS.len() };
        let blocks = SERVERS[..kinds].iter().filter_map(|server| {
            let extensions: Vec<String> = server.iter().map(|e| e.to_string()).collect();
            in_form(form, || rule_lines(rule, &extensions)).map(|lines| lines.join("\n"))
        });
        blocks.collect()
    };
    let present = written(Form::Present);
    let earlier = [
        Form::Before1_26,
        Form::Before1_24,
        Form::Before1_21_3,
        Form::Before1_20,
        Form::Before1_13,
        Form::Before1_12,
        Form::Before1_11,
        Form::Before1_10,
        Form::Before1_7_3,
        Form::Before1_4_14,
    ];
    let mut out: Vec<String> = Vec::new();
    for block in earlier.into_iter().flat_map(written) {
        if !present.contains(&block) && !out.contains(&block) {
            out.push(block);
        }
    }
    out
}

/// JavaScript's `\s`.
fn js_space(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n'
            | '\u{b}'
            | '\u{c}'
            | '\r'
            | ' '
            | '\u{a0}'
            | '\u{1680}'
            | '\u{2028}'
            | '\u{2029}'
            | '\u{202f}'
            | '\u{205f}'
            | '\u{3000}'
            | '\u{feff}'
    ) || ('\u{2000}'..='\u{200a}').contains(&c)
}

/// JavaScript's `String.prototype.trim`.
pub fn js_trim(text: &str) -> &str {
    text.trim_matches(js_space)
}

/// `name.replace(/\s+/g, ' ')`.
fn collapse_spaces(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut in_run = false;
    for c in name.chars() {
        if js_space(c) {
            if !in_run {
                out.push(' ');
            }
            in_run = true;
        } else {
            in_run = false;
            out.push(c);
        }
    }
    out
}

/// Header names Stalwart's Sieve compiler accepts.
pub fn is_valid_sieve_header_name(name: &str) -> bool {
    !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// The header a condition tests; a header condition without a name tests X-Unknown.
pub fn condition_header_name(c: &J) -> Option<String> {
    Some(match s(c, "field")? {
        "header" => match js_trim(s(c, "headerName").unwrap_or("")) {
            "" => "X-Unknown".to_string(),
            name => name.to_string(),
        },
        "from" => "From".into(),
        "to" => "To".into(),
        "cc" => "Cc".into(),
        "subject" => "Subject".into(),
        _ => return None,
    })
}

fn string_arg(values: &[String], transform: impl Fn(&str) -> String) -> String {
    match values {
        [one] => quoted_line(&transform(one)),
        _ => format!("[{}]", values.iter().map(|v| quoted_line(&transform(v))).collect::<Vec<_>>().join(", ")),
    }
}

/// Whether `value` is `\d+[KMG]?` (case-insensitive).
fn is_size(value: &str) -> bool {
    let digits = value.trim_end_matches(['K', 'M', 'G', 'k', 'm', 'g']);
    let suffix = value.len() - digits.len();
    suffix <= 1 && !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
}

fn size_value(c: &J) -> String {
    let raw = match c.get("value") {
        Some(J::Str(v)) => v.as_str(),
        Some(J::Arr(items)) => items.first().and_then(J::as_str).unwrap_or(""),
        _ => "",
    };
    let raw = js_trim(raw);
    if is_size(raw) {
        raw.to_string()
    } else {
        "0".to_string()
    }
}

/// File extensions as they are matched: ".pdf" and "*.pdf" are "pdf".
pub(super) fn attachment_types(values: &[String]) -> Vec<String> {
    let bare = values.iter().map(|v| js_trim(v.trim_start_matches(['.', '*'])).to_string());
    bare.filter(|v| !v.is_empty()).collect()
}

/// Whether a condition compares with a text and has none: its list of values would be empty,
/// which Sieve does not allow (Bulwark 1.26).
fn lacks_value(c: &J) -> bool {
    let values: Vec<String> = values_of(c).into_iter().filter(|v| !v.is_empty()).collect();
    match s(c, "field") {
        Some("all" | "size") => false,
        Some("attachment") => s(c, "comparator") != Some("has_any") && attachment_types(&values).is_empty(),
        _ => values.is_empty(),
    }
}

/// The Sieve test of one condition; `None` when the field is one this code does not know.
fn condition(c: &J) -> Option<String> {
    let field = s(c, "field")?;
    let comparator = comparator_then(field, s(c, "comparator").unwrap_or(""));
    if field == "all" {
        return Some("true".into());
    }
    if field == "size" {
        let op = if comparator == "greater_than" { ":over" } else { ":under" };
        return Some(format!("size {op} {}", size_value(c)));
    }
    let values: Vec<String> = values_of(c).into_iter().filter(|v| !v.is_empty()).collect();
    let plain = |v: &str| v.to_string();
    if field == "body" {
        // Bulwark 53d0905: each comparison as the test it names.
        return Some(match comparator {
            "not_contains" => format!("not body :contains {}", string_arg(&values, plain)),
            "is" => format!("body :is {}", string_arg(&values, plain)),
            "not_is" => format!("not body :is {}", string_arg(&values, plain)),
            "starts_with" => format!("body :matches {}", string_arg(&values, |v| format!("{}*", pattern(v)))),
            "ends_with" => format!("body :matches {}", string_arg(&values, |v| format!("*{}", pattern(v)))),
            "matches" => format!("body :matches {}", string_arg(&values, plain)),
            "regex" => format!("body :regex {}", string_arg(&values, plain)),
            _ => format!("body :contains {}", string_arg(&values, plain)),
        });
    }
    if field == "delivered_to" {
        // The envelope recipient (RFC 5228 5.4), which a To or Cc header need not name.
        return Some(match comparator {
            "address_is" => format!("envelope :is \"to\" {}", string_arg(&values, plain)),
            "domain_is" => format!("envelope :domain :is \"to\" {}", string_arg(&values, plain)),
            _ => format!("envelope :contains \"to\" {}", string_arg(&values, plain)),
        });
    }
    if field == "attachment" {
        if comparator == "has_any" {
            return Some("header :mime :anychild :contains \"Content-Disposition\" \"attachment\"".into());
        }
        let normalised = attachment_types(&values);
        let headers = match form() >= Form::Before1_7_3 {
            true => "\"Content-Disposition\"",
            false => "[\"Content-Disposition\", \"Content-Type\"]",
        };
        return Some(format!(
            "header :mime :anychild :matches {headers} {}",
            string_arg(&normalised, |ext| format!("*.{ext}*"))
        ));
    }
    let name = escape_string(&condition_header_name(c)?);
    if matches!(comparator, "address_is" | "domain_is") && matches!(field, "from" | "to" | "cc") {
        let part = if comparator == "domain_is" { ":domain " } else { "" };
        return Some(format!("address {part}:is \"{name}\" {}", string_arg(&values, plain)));
    }
    // Bulwark 1.26: a part of the address, never of the display name.
    if comparator == "address_contains" && matches!(field, "from" | "to" | "cc") && form() == Form::Present {
        return Some(format!("address :contains \"{name}\" {}", string_arg(&values, plain)));
    }
    Some(match comparator {
        "not_contains" => format!("not header :contains \"{name}\" {}", string_arg(&values, plain)),
        "is" => format!("header :is \"{name}\" {}", string_arg(&values, plain)),
        "not_is" => format!("not header :is \"{name}\" {}", string_arg(&values, plain)),
        "starts_with" => format!("header :matches \"{name}\" {}", string_arg(&values, |v| format!("{}*", pattern(v)))),
        "ends_with" => format!("header :matches \"{name}\" {}", string_arg(&values, |v| format!("*{}", pattern(v)))),
        "matches" => format!("header :matches \"{name}\" {}", string_arg(&values, plain)),
        "regex" => format!("header :regex \"{name}\" {}", string_arg(&values, plain)),
        _ => format!("header :contains \"{name}\" {}", string_arg(&values, plain)),
    })
}

fn is_flag_action(a: &J) -> bool {
    matches!(s(a, "type"), Some("mark_read" | "star" | "add_label"))
}

fn fileinto_target(a: &J, use_mailbox_id: bool) -> String {
    let path = quoted_line(s(a, "value").unwrap_or(""));
    match s(a, "mailboxId").filter(|id| !id.is_empty()) {
        Some(id) if use_mailbox_id => format!(":mailboxid {} {path}", quoted_line(id)),
        _ => path,
    }
}

fn is_known_action(a: &J) -> bool {
    matches!(
        s(a, "type"),
        Some("move" | "copy" | "forward" | "mark_read" | "star" | "add_label" | "discard" | "reject" | "keep" | "stop")
    )
}

fn action_lines(actions: &[J], use_mailbox_id: bool) -> Vec<String> {
    // fileinto (and the implicit keep) store the flags set at that moment: flags first.
    let ordered = actions.iter().filter(|a| is_flag_action(a)).chain(actions.iter().filter(|a| !is_flag_action(a)));
    let form = form();
    let ordered: Vec<&J> = if form >= Form::Before1_11 { actions.iter().collect() } else { ordered.collect() };
    ordered
        .into_iter()
        .filter_map(|a| {
            Some(match s(a, "type")? {
                "move" => format!("fileinto {};", fileinto_target(a, use_mailbox_id)),
                "copy" => format!("fileinto :copy {};", fileinto_target(a, use_mailbox_id)),
                "forward" => {
                    let keeps = form < Form::Before1_11 && a.get("keepCopy").is_some_and(J::truthy);
                    let copy = if keeps { ":copy " } else { "" };
                    format!("redirect {copy}{};", quoted_line(s(a, "value").unwrap_or("")))
                }
                "mark_read" => "addflag \"\\\\Seen\";".to_string(),
                "star" => "addflag \"\\\\Flagged\";".to_string(),
                "add_label" => {
                    let prefix = if form >= Form::Before1_4_14 { "$" } else { "$label:" };
                    format!("addflag \"{prefix}{}\";", escape_string(&one_line(s(a, "value").unwrap_or(""))))
                }
                "discard" => "discard;".to_string(),
                "reject" => format!("reject {};", quoted(s(a, "value").unwrap_or(""))),
                "keep" if form >= Form::Before1_10 => "keep;".to_string(),
                "keep" => "fileinto \"INBOX\";".to_string(),
                "stop" => "stop;".to_string(),
                _ => return None,
            })
        })
        .collect()
}

pub fn supports_spam_guard(extensions: &[String]) -> bool {
    ["spamtestplus", "relational"].iter().all(|e| extensions.iter().any(|x| x == e))
}

fn needs_spam_guard(rule: &Rule, extensions: &[String]) -> bool {
    !rule.include_spam
        && rule.actions.iter().any(|a| matches!(s(a, "type"), Some("move" | "copy")))
        && supports_spam_guard(extensions)
}

fn compute_requires(
    rules: &[&Rule],
    vacation_on: bool,
    use_mailbox_id: bool,
    extensions: &[String],
) -> BTreeSet<String> {
    let mut out: BTreeSet<String> = BTreeSet::new();
    let mut add = |e: &str| {
        out.insert(e.to_string());
    };
    if vacation_on {
        add("vacation");
    }
    for rule in rules.iter().filter(|r| r.enabled) {
        if needs_spam_guard(rule, extensions) {
            SPAM_GUARD_REQUIRES.iter().for_each(|e| add(e));
        }
        if period_tests(rule.active_from.as_deref(), rule.active_until.as_deref()).is_some_and(|t| !t.is_empty()) {
            PERIOD_REQUIRES.iter().for_each(|e| add(e));
        }
        for c in &rule.conditions {
            match s(c, "field") {
                Some("body") => add("body"),
                Some("attachment") => add("mime"),
                Some("delivered_to") => add("envelope"),
                _ => {}
            }
            if uses_regex(c) {
                add("regex");
            }
        }
        for a in &rule.actions {
            match s(a, "type") {
                Some(kind @ ("move" | "copy")) => {
                    add("fileinto");
                    if kind == "copy" {
                        add("copy");
                    }
                    if use_mailbox_id && s(a, "mailboxId").is_some_and(|id| !id.is_empty()) {
                        add("mailbox");
                        add("mailboxid");
                    }
                }
                Some("keep") => add("fileinto"),
                Some("forward") => {
                    if a.get("keepCopy").is_some_and(J::truthy) {
                        add("copy");
                    }
                }
                Some("mark_read" | "star" | "add_label") => add("imap4flags"),
                Some("reject") => add("reject"),
                _ => {}
            }
        }
    }
    out
}

/// The audience that narrows the include, and its period tests: only while the away message is on,
/// and the period only where the server can test it.
fn narrowing<'m>(meta: &'m Metadata, opts: &Options) -> Option<(&'m Audience, Vec<String>)> {
    let audience = meta.vacation_audience.as_ref().filter(|_| opts.include_vacation && !opts.vacation_audience_idle)?;
    let period = match supports_periods(opts.extensions) {
        true => period_tests(audience.active_from.as_deref(), audience.active_until.as_deref()).unwrap_or_default(),
        false => Vec::new(),
    };
    Some((audience, period))
}

/// The `require` tokens the rules, the vacation parts, the include and the server rules need (not
/// the external section's).
pub fn bulwark_requires(meta: &Metadata, opts: &Options) -> BTreeSet<String> {
    let extensions = opts.extensions;
    let rules: Vec<&Rule> = meta.rules.iter().collect();
    let vacation_on = meta.vacation.as_ref().is_some_and(|v| v.get("isEnabled").is_some_and(J::truthy));
    let use_mailbox_id = extensions.iter().any(|e| e == "mailboxid");
    let mut requires = compute_requires(&rules, vacation_on, use_mailbox_id, extensions);
    if opts.include_vacation {
        requires.insert("include".into());
    }
    if let Some((_, period)) = narrowing(meta, opts) {
        requires.insert("envelope".into());
        if !period.is_empty() {
            PERIOD_REQUIRES.iter().for_each(|e| {
                requires.insert((*e).into());
            });
        }
    }
    if mentions_include(js_trim(opts.server_rules)) {
        requires.insert("include".into());
    }
    let forward = meta.vacation_forward.as_ref().filter(|f| f.enabled);
    if let Some((f, period)) =
        forward.and_then(|f| period_tests(f.active_from.as_deref(), f.active_until.as_deref()).map(|p| (f, p)))
    {
        if f.keep_copy {
            requires.insert("copy".into());
        }
        if !period.is_empty() {
            PERIOD_REQUIRES.iter().for_each(|e| {
                requires.insert((*e).into());
            });
        }
        if supports_spam_guard(extensions) {
            SPAM_GUARD_REQUIRES.iter().for_each(|e| {
                requires.insert((*e).into());
            });
        }
    }
    requires
}

/// The `require` tokens one rule needs.
pub fn rule_requires(rule: &Rule, use_mailbox_id: bool, extensions: &[String]) -> BTreeSet<String> {
    compute_requires(&[rule], false, use_mailbox_id, extensions)
}

/// Why a rule is left out of the Sieve (it stays in the metadata so it can be corrected), or
/// `None` when it is written.
pub fn skip_reason(rule: &Rule) -> Option<&'static str> {
    if rule.conditions.is_empty() || rule.actions.is_empty() {
        return Some("it has no condition or no action");
    }
    for c in &rule.conditions {
        match s(c, "field") {
            Some("all" | "size" | "body" | "attachment" | "from" | "to" | "cc" | "subject" | "delivered_to") => {}
            Some("header") => {
                if !condition_header_name(c).is_some_and(|n| is_valid_sieve_header_name(&n)) {
                    return Some("its header name is not one the server accepts");
                }
            }
            _ => return Some("it has a condition this app does not know"),
        }
        if lacks_value(c) {
            return Some("it has a condition without a value");
        }
    }
    if !rule.actions.iter().all(is_known_action) {
        return Some("it has an action this app does not know");
    }
    if period_tests(rule.active_from.as_deref(), rule.active_until.as_deref()).is_none() {
        return Some("its period cannot be read");
    }
    None
}

/// The lines of one rule's block, its comment first; `None` when the rule is left out.
fn rule_lines(rule: &Rule, extensions: &[String]) -> Option<Vec<String>> {
    if skip_reason(rule).is_some() {
        return None;
    }
    let use_mailbox_id = extensions.iter().any(|e| e == "mailboxid");
    let period = period_tests(rule.active_from.as_deref(), rule.active_until.as_deref()).unwrap_or_default();
    let mut lines = vec![format!("# Rule: {}", collapse_spaces(&rule.name))];

    let conditions: Vec<String> = rule.conditions.iter().filter_map(condition).collect();
    let mut test = match conditions.len() {
        0 => "true".to_string(),
        1 => conditions[0].clone(),
        _ => format!("{}({})", if rule.match_all { "allof" } else { "anyof" }, conditions.join(", ")),
    };
    if needs_spam_guard(rule, extensions) {
        test = if conditions.len() > 1 && rule.match_all {
            format!("allof({}, {SPAM_GUARD})", conditions.join(", "))
        } else {
            format!("allof({test}, {SPAM_GUARD})")
        };
    }
    // The period comes first: outside it, nothing else is evaluated.
    if !period.is_empty() {
        let mut all = period;
        all.push(test);
        test = format!("allof({})", all.join(", "));
    }
    let mut actions = action_lines(&rule.actions, use_mailbox_id);
    // discard and reject only cancel the implicit keep; "stop processing" always writes a
    // stop, unless the block has one already.
    let ends = if form() >= Form::Before1_13 {
        rule.actions.last().is_some_and(|a| matches!(s(a, "type"), Some("stop" | "discard" | "reject")))
    } else {
        actions.iter().any(|a| a == "stop;")
    };
    if rule.stop_processing && !ends {
        actions.push("stop;".into());
    }
    lines.push(format!("if {test} {{"));
    lines.extend(actions.into_iter().map(|a| format!("    {a}")));
    lines.push("}".into());
    Some(lines)
}

/// The script for `meta` and the external section `external` (kept as it was, trimmed).
pub fn generate(meta: &Metadata, external: &str, opts: &Options) -> String {
    let extensions = opts.extensions;
    let vacation = meta.vacation.as_ref().filter(|v| v.get("isEnabled").is_some_and(J::truthy));
    let narrowed = narrowing(meta, opts);
    let forward: Option<&Forward> = meta.vacation_forward.as_ref().filter(|f| f.enabled);
    let rules: Vec<&Rule> = meta.rules.iter().collect();
    let mut lines: Vec<String> =
        vec![METADATA_BEGIN.to_string(), meta.to_json(), METADATA_END.to_string(), String::new()];

    let forward_period = forward.and_then(|f| period_tests(f.active_from.as_deref(), f.active_until.as_deref()));
    let forward_spam_guard = supports_spam_guard(extensions);
    let mut requires = bulwark_requires(meta, opts);
    requires.extend(opts.external_requires.iter().cloned());
    if !requires.is_empty() {
        lines.push(format!("require [{}];", requires.iter().map(|r| quoted(r)).collect::<Vec<_>>().join(", ")));
    }

    let server_rules = js_trim(opts.server_rules);
    if !server_rules.is_empty() {
        lines.push(String::new());
        lines.extend([SERVER_RULES_BEGIN.to_string(), server_rules.to_string(), SERVER_RULES_END.to_string()]);
    }

    if opts.include_vacation {
        lines.push(String::new());
        lines.push("# Vacation auto-reply".into());
        // Stalwart 1.2 counts "managed" as included only through a literal name without :global.
        let include = format!("include :personal :optional {};", quoted_line(opts.script_name()));
        match narrowed {
            Some((a, period)) => {
                let domains = a.domains.iter().map(|d| quoted_line(d)).collect::<Vec<_>>().join(", ");
                let not = if a.only == "external" { "not " } else { "" };
                let senders = format!("{not}envelope :domain :is \"from\" [{domains}]");
                match period.len() {
                    0 => lines.push(format!("if {senders} {{")),
                    1 => lines.push(format!("if anyof({senders}, not {}) {{", period[0])),
                    _ => lines.push(format!("if anyof({senders}, not allof({})) {{", period.join(", "))),
                }
                lines.push(format!("    {include}"));
                lines.push("}".into());
            }
            None => lines.push(include),
        }
    }

    if let Some(v) = vacation {
        lines.push(String::new());
        lines.push("# Vacation auto-reply".into());
        let mut parts = Vec::new();
        if let Some(subject) = v.get("subject").and_then(J::as_str).filter(|x| !x.is_empty()) {
            parts.push(format!(":subject {}", quoted_line(subject)));
        }
        parts.push(quoted(v.get("textBody").and_then(J::as_str).unwrap_or("")));
        lines.push(format!("vacation {};", parts.join(" ")));
    }

    if let (Some(f), Some(period)) = (forward, &forward_period) {
        // Spam is not passed on: it stays here for the server's own handling.
        let mut tests: Vec<String> = period.clone();
        if forward_spam_guard {
            tests.push(SPAM_GUARD.to_string());
        }
        let test = match tests.len() {
            0 => "true".to_string(),
            1 => tests[0].clone(),
            _ => format!("allof({})", tests.join(", ")),
        };
        lines.push(String::new());
        lines.push(VACATION_FORWARD_MARKER.into());
        lines.push(format!("if {test} {{"));
        let copy = if f.keep_copy { ":copy " } else { "" };
        lines.push(format!("    redirect {copy}{};", quoted_line(&f.to)));
        if !f.keep_copy {
            lines.push("    stop;".into());
        }
        lines.push("}".into());
    }

    for block in rules.iter().filter(|r| r.enabled).filter_map(|rule| rule_lines(rule, extensions)) {
        lines.push(String::new());
        lines.extend(block);
    }

    let external = js_trim(external);
    if !external.is_empty() {
        lines.push(String::new());
        lines.push(EXTERNAL_HEADER.into());
        lines.push(external.to_string());
    }

    lines.push(String::new());
    lines.join("\n")
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod injection;

#[cfg(test)]
mod bulwark122;

#[cfg(test)]
mod bulwark126;
