use super::*;
use crate::filters::bulwark::generate::{generate, generate_before_1_24, Options};

fn ext(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

const RULE: &str = "{\"id\":\"r1\",\"name\":\"A\",\"enabled\":true,\"matchType\":\"all\",\"conditions\":[{\"field\":\"subject\",\"comparator\":\"regex\",\"value\":\"^x\"}],\"actions\":[{\"type\":\"move\",\"value\":\"Archive\",\"mailboxId\":\"m1\"}],\"stopProcessing\":false,\"activeFrom\":\"2026-10-05T06:00:00.000Z\",\"future\":1}";

fn meta() -> Metadata {
    Metadata::from_json(&format!("{{\"version\":2,\"rules\":[{RULE}],\"x\":true}}")).unwrap()
}

fn written(external: &str, reqs: &[String]) -> String {
    let e = ext(&["fileinto", "mailbox", "mailboxid", "regex", "date", "relational"]);
    generate(
        &meta(),
        external,
        &Options { external_requires: reqs, include_vacation: false, extensions: &e, ..Default::default() },
    )
}

fn parsed(text: &str) -> Parsed {
    match read(text, &ext(&["fileinto", "mailbox", "mailboxid", "regex", "date", "relational"])) {
        Reading::Rules(p) => *p,
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_script_made_by_the_generator_reads_and_writes_back_identically() {
    let text = written("", &[]);
    let p = parsed(&text);
    assert!(!p.differs && p.external.is_empty() && p.meta.rules.len() == 1);
    let again = generate(
        &p.meta,
        &p.external,
        &Options {
            external_requires: &p.external_requires,
            include_vacation: p.meta.include_vacation,
            extensions: &ext(&["fileinto", "mailbox", "mailboxid", "regex", "date", "relational"]),
            ..Default::default()
        },
    );
    assert_eq!(again, text);
}

#[test]
fn the_external_section_and_its_requires_survive() {
    let external = "# rule:[X]\nif header :contains \"Subject\" \"y\" {\n    fileinto :copy \"Z\";\n    keep;\n}";
    let reqs = ext(&["copy", "fileinto"]);
    let text = written(external, &reqs);
    let p = parsed(&text);
    assert_eq!(p.external, external);
    assert_eq!(p.external_requires, ext(&["copy", "date", "fileinto", "mailbox", "mailboxid", "regex", "relational"]));
    let e = ext(&["fileinto", "mailbox", "mailboxid", "regex", "date", "relational"]);
    let opts = Options {
        external_requires: &p.external_requires,
        include_vacation: false,
        extensions: &e,
        ..Default::default()
    };
    assert_eq!(generate(&p.meta, &p.external, &opts), text);
}

#[test]
fn the_bulwark_fixture_is_read_with_its_external_rules() {
    let text = include_str!("../../../../tests/fixtures/bulwark/mixed-origins.sieve").replace("\r\n", "\n");
    let e = ext(&["body", "copy", "fileinto", "imap4flags", "relational"]);
    match read(&text, &e) {
        Reading::Rules(p) => {
            assert_eq!(p.meta.rules.len(), 2);
            assert!(!p.differs);
            assert!(p.external.starts_with("# rule:[Finance - auto-file invoices]"));
            assert!(p.external.ends_with("stop;\n}"));
            assert_eq!(p.external_requires, ext(&["body", "copy", "fileinto", "imap4flags", "relational"]));
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn foreign_opaque_and_empty_scripts() {
    let e = ext(&[]);
    assert_eq!(read("  \n", &e), Reading::Empty);
    assert_eq!(read("require \"fileinto\";\nfileinto \"A\";\n", &e), Reading::Foreign);
    assert_eq!(read("/* @metadata:begin\n{not json\n@metadata:end */\n", &e), Reading::Opaque);
    assert_eq!(read("/* @metadata:begin\n{\"version\":3,\"rules\":[]}\n@metadata:end */\n", &e), Reading::Opaque);
    assert_eq!(read("/* @metadata:begin\n{\"version\":1,\"rules\":[]}\n", &e), Reading::Opaque);
    // A rule it cannot read.
    assert_eq!(
        read("/* @metadata:begin\n{\"version\":1,\"rules\":[{\"id\":1}]}\n@metadata:end */\n", &e),
        Reading::Opaque
    );
    // Text where the rule part should be, and no external header: not touched.
    let text = written("", &[]).replace("\"m1\" \"Archive\";", "\"m1\" \"Elsewhere\";");
    assert_eq!(
        read(&text, &ext(&["fileinto", "mailbox", "mailboxid", "regex", "date", "relational"])),
        Reading::Opaque
    );
}

#[test]
fn another_versions_rule_part_is_replaced_but_the_external_part_kept() {
    let text =
        written("if true { keep; }", &[]).replace("fileinto :mailboxid \"m1\" \"Archive\"", "fileinto \"Archive\"");
    let p = parsed(&text);
    assert!(p.differs);
    assert_eq!(p.external, "if true { keep; }");
}

#[test]
fn include_is_the_apps_unless_the_external_part_uses_it() {
    let m = "/* @metadata:begin\n{\"version\":1,\"rules\":[]}\n@metadata:end */\n\nrequire [\"include\"];\n";
    match read(m, &ext(&[])) {
        Reading::Rules(p) => assert!(p.external_requires.is_empty()),
        other => panic!("{other:?}"),
    }
    let m = format!("{m}\n# --- External rules (managed outside Bulwark) ---\ninclude :personal \"x\";\n");
    match read(&m, &ext(&[])) {
        Reading::Rules(p) => assert_eq!(p.external_requires, ext(&["include"])),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_script_written_before_the_server_changed_its_extensions_is_still_ours() {
    // Written without the spam guard and mailbox ids; the server now offers both.
    let before = ext(&["fileinto", "regex", "date", "relational"]);
    let after = ext(&["fileinto", "mailbox", "mailboxid", "regex", "date", "relational", "spamtestplus"]);
    let made = |e: &[String]| {
        generate(
            &meta(),
            "if true { keep; }",
            &Options { external_requires: &[], include_vacation: false, extensions: e, ..Default::default() },
        )
    };
    match read(&made(&before), &after) {
        Reading::Rules(p) => {
            assert!(p.differs && p.meta.rules.len() == 1);
            assert_eq!(p.external, "if true { keep; }");
        }
        other => panic!("{other:?}"),
    }
    // And the other way: written with both, the server lost them. Their tokens are not kept.
    match read(&made(&after), &before) {
        Reading::Rules(p) => {
            assert!(p.differs && p.meta.rules.len() == 1);
            assert!(
                !p.external_requires.iter().any(|t| t == "spamtestplus" || t == "mailboxid"),
                "{:?}",
                p.external_requires
            );
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_metadata_of_an_unreadable_script_is_still_found() {
    let text = written("", &[]).replace("\"m1\" \"Archive\";", "\"m1\" \"Elsewhere\";");
    assert_eq!(metadata_of(&text).unwrap().rules.len(), 1);
    assert!(metadata_of("keep;\n").is_none());
}

#[test]
fn a_spam_guard_removed_by_hand_stays_opaque() {
    let e = ext(&[
        "fileinto",
        "mailbox",
        "mailboxid",
        "regex",
        "date",
        "relational",
        "spamtestplus",
        "comparator-i;ascii-numeric",
    ]);
    let text = generate(
        &meta(),
        "",
        &Options { external_requires: &[], include_vacation: false, extensions: &e, ..Default::default() },
    );
    assert!(text.contains("spamtest"));
    let edited = text.replace(", not spamtest :percent :value \"ge\" :comparator \"i;ascii-numeric\" \"50\"", "");
    assert_ne!(edited, text);
    assert_eq!(read(&edited, &e), Reading::Opaque);
}

// What Stalwart 1.1.0 wrote for the away message on the local test server (2026-12-10).
const AWAY_PLAIN: &str = "require [\"vacation\", \"relational\", \"date\"];\r\n\r\nvacation :mime \"Content-Type: text/plain; charset=\\\"utf-8\\\"\r\nContent-Transfer-Encoding: 7bit\r\n\r\nAway on 1.1 (probe)\";\r\n";
const AWAY_DATED: &str = "require [\"vacation\", \"relational\", \"date\"];\r\n\r\nif currentdate :value \"ge\" \"iso8601\" \"2026-12-01T00:00:00Z\" {\r\nif currentdate :value \"le\" \"iso8601\" \"2027-01-02T00:00:00Z\" {\r\nvacation :mime :subject \"Out \\\"quoted\\\" \\\\ back\" \"Content-Type: text/plain; charset=\\\"utf-8\\\"\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\nPlain =C3=BCn=C3=AF \\\"q\\\" \\\\ text\r\nline2\";\r\n}\r\n}\r\n";
const AWAY_UNTIL: &str = "require [\"vacation\", \"relational\", \"date\"];\r\n\r\nif currentdate :value \"le\" \"iso8601\" \"2027-01-02T00:00:00Z\" {\r\nvacation :mime :subject \"Sub only\" \"Content-Type: multipart/alternative;\r\n boundary=\\\"18efbed17b4a8800\\\"\r\n\r\n--18efbed17b4a8800\r\nContent-Type: text/plain; charset=\\\"utf-8\\\"\r\n\r\nHtml only\r\n--18efbed17b4a8800--\r\n\";\r\n}\r\n";

#[test]
fn the_away_script_stalwart_1_1_writes_is_recognised() {
    for text in [AWAY_PLAIN, AWAY_DATED, AWAY_UNTIL] {
        assert!(is_stalwart_away_script(text), "{text}");
        assert!(is_stalwart_away_script(&text.replace("\r\n", "\n")), "{text}");
    }
}

#[test]
fn a_hand_written_script_named_vacation_is_not_the_away_message() {
    let not = [
        "require [\"vacation\"];\nvacation \"I am away.\";\n",
        "require [\"fileinto\"];\nfileinto \"Archive\";\n",
        "",
        // One more statement, a comment, or an unclosed block.
        &format!("{AWAY_PLAIN}keep;\r\n"),
        &format!("# mine\r\n{AWAY_PLAIN}"),
        &AWAY_DATED.replacen("}\r\n", "", 1),
        // Dates in the wrong order, a date that is not one, an escape the builder never writes.
        &AWAY_DATED.replace("\"ge\"", "\"xx\"").replace("\"le\"", "\"ge\"").replace("\"xx\"", "\"le\""),
        &AWAY_UNTIL.replace("2027-01-02T00:00:00Z", "${until}"),
        &AWAY_PLAIN.replace("(probe)", "\\n"),
        // A subject over two lines, and a statement smuggled after the body.
        &AWAY_DATED.replace("Out ", "Out\r\n"),
        &AWAY_PLAIN.replace("(probe)\";", "(probe)\"; discard;"),
    ];
    for text in not {
        assert!(!is_stalwart_away_script(text), "{text}");
    }
}

#[test]
fn the_leading_require_is_read_after_comments_and_without_the_region() {
    let region = "# --- Server rules (managed outside Bulwark) ---\nrequire [\"x\"];\n# --- End of server rules ---\n";
    let text = format!(
        "/* @metadata:begin\n{{}}\n@metadata:end */\n# a note\r\nrequire [\"fileinto\", \"imap4flags\"];\n{region}"
    );
    assert_eq!(leading_requires(&text), ext(&["fileinto", "imap4flags"]));
    assert_eq!(leading_requires(&format!("{region}require \"body\";\nkeep;\n")), ext(&["body"]));
    assert!(leading_requires("keep;\n").is_empty());
    assert!(leading_requires("/* never closed\nrequire [\"a\"];").is_empty());
}

// ---- Marker lines inside a value (Bulwark 1.24, GHSA-r8v3-4qf2-r9vw) --------------------------
// Cases from Bulwark's `lib/sieve/__tests__/injection.test.ts` ("region markers in rule data").

const FAKE_SERVER_RULES: &str =
    "receipt\n# --- Server rules (managed outside Bulwark) ---\ndiscard;\n# --- End of server rules ---\nend";
/// The same, with the external header after it and a block left open, so the tail of the rule
/// reads as Sieve: the form that came back as a live `discard;` before the fix.
const FAKE_WITH_HEADER: &str = "Hi\n# --- Server rules (managed outside Bulwark) ---\ndiscard;\n# --- End of server rules ---\n# --- External rules (managed outside Bulwark) ---\nif true {\n#";

fn rule_with(value: &str, action: &str) -> Metadata {
    let rule = format!(
        "{{\"id\":\"r1\",\"name\":\"Receipts\",\"enabled\":true,\"matchType\":\"all\",\"conditions\":[{{\"field\":\"subject\",\"comparator\":\"contains\",\"value\":{}}}],\"actions\":[{action}],\"stopProcessing\":false}}",
        serde_json::to_string(value).unwrap()
    );
    Metadata::from_json(&format!("{{\"version\":1,\"rules\":[{rule}]}}")).unwrap()
}

const MARK_READ: &str = "{\"type\":\"mark_read\"}";
const MOVE_NEWS: &str = "{\"type\":\"move\",\"value\":\"News\"}";

fn bulwark_ext() -> Vec<String> {
    ext(&["fileinto", "imap4flags", "reject"])
}

/// What Bulwark 1.22 and 1.23 saved for such a rule: the value went into the string as it was.
fn saved_before_1_24(m: &Metadata) -> String {
    let e = bulwark_ext();
    generate_before_1_24(m, "", &Options { extensions: &e, ..Default::default() })
}

/// Read and save again, as the filter screen does.
fn resave(text: &str) -> String {
    let e = bulwark_ext();
    let p = match read(text, &e) {
        Reading::Rules(p) => p,
        other => panic!("{other:?}\n{text}"),
    };
    generate(
        &p.meta,
        &p.external,
        &Options {
            external_requires: &p.external_requires,
            include_vacation: p.meta.include_vacation,
            server_rules: &p.server_rules,
            extensions: &e,
            ..Default::default()
        },
    )
}

/// What Sieve runs: the script without its comments, quoted strings and `text:` blocks.
fn commands(script: &str) -> String {
    let b = script.as_bytes();
    let mut out = String::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'"' {
            i += 1;
            while i < b.len() && b[i] != b'"' {
                i += if b[i] == b'\\' { 2 } else { 1 };
            }
            i += 1;
            out.push_str("\"\"");
        } else if script[i..].starts_with("/*") {
            i = script[i + 2..].find("*/").map_or(b.len(), |n| i + 2 + n + 2);
        } else if b[i] == b'#' {
            i = script[i..].find('\n').map_or(b.len(), |n| i + n);
        } else if script[i..].starts_with("text:") {
            i = script[i..].find("\n.\n").map_or(b.len(), |n| i + n + 3);
            out.push_str("\"\"");
        } else {
            let c = script[i..].chars().next().unwrap();
            out.push(c);
            i += c.len_utf8();
        }
    }
    out
}

#[test]
fn a_marker_in_a_value_bulwark_1_23_saved_never_runs_after_the_next_save() {
    for (value, action) in [(FAKE_SERVER_RULES, MARK_READ), (FAKE_WITH_HEADER, MOVE_NEWS)] {
        let old = saved_before_1_24(&rule_with(value, action));
        assert!(old.contains("\"Subject\" \"") && old.contains("\n# --- Server rules"), "{old}");
        assert!(!commands(&old).contains("discard;"), "{old}");

        let p = parsed_with(&old, &bulwark_ext());
        assert_eq!(p.server_rules, "", "{old}");
        assert_eq!(p.external, "");
        assert!(p.differs, "written anew on save, on one line");

        let next = resave(&old);
        assert!(!commands(&next).contains("discard;"), "{next}");
        assert!(!next.contains("\n# --- Server rules"), "{next}");
        assert!(next.contains("\"Subject\" \"receipt # --- Server rules") || next.contains("\"Subject\" \"Hi # ---"));
        // And on the save after.
        let again = resave(&next);
        assert_eq!(again, next);
        assert!(!parsed_with(&next, &bulwark_ext()).differs);
    }
}

#[test]
fn a_rejection_text_with_marker_lines_stays_a_text() {
    let reject = format!("{{\"type\":\"reject\",\"value\":{}}}", serde_json::to_string(FAKE_WITH_HEADER).unwrap());
    let m = rule_with("x", &reject);
    let e = bulwark_ext();
    let text = generate(&m, "", &Options { extensions: &e, ..Default::default() });
    // Bulwark keeps the line breaks of a rejection text.
    assert!(text.contains("reject \"Hi\n# --- Server rules"), "{text}");
    let p = parsed_with(&text, &e);
    assert!(!p.differs && p.server_rules.is_empty() && p.external.is_empty());
    assert_eq!(resave(&text), text);
    assert!(!commands(&text).contains("discard;"));
}

#[test]
fn a_marker_in_a_text_block_a_comment_or_a_block_is_no_region() {
    let region = |inner: &str| {
        inner
            .replace("BEGIN", "# --- Server rules (managed outside Bulwark) ---")
            .replace("END", "# --- End of server rules ---")
    };
    let in_text =
        region("require [\"vacation\"];\nvacation :subject \"Away\" text:\nI am away.\nBEGIN\ndiscard;\nEND\n.\n;\n");
    let in_comment = region("/*\nBEGIN\ndiscard;\nEND\n*/\nkeep;\n");
    let in_block = region("if true {\nBEGIN\ndiscard;\nEND\n}\n");
    for text in [in_text, in_comment, in_block] {
        assert_eq!(server_rules_region(&text), None, "{text}");
        assert_eq!(read(&text, &[]), Reading::Foreign);
    }
}

#[test]
fn a_region_at_the_top_level_after_such_a_string_is_still_found() {
    let text = format!(
        "if header :contains \"Subject\" \"{FAKE_SERVER_RULES}\" {{ keep; }}\n# --- Server rules (managed outside Bulwark) ---\nfileinto \"x\";\n# --- End of server rules ---\n"
    );
    let (cleaned, region) = server_rules_region(&text).unwrap();
    assert_eq!(region, "fileinto \"x\";");
    assert!(cleaned.contains(FAKE_SERVER_RULES));
}

#[test]
fn the_external_header_counts_only_at_the_top_level() {
    // Another version wrote the rule part (here: a name the generator writes otherwise), so the
    // header marks the external part; the same line inside the value does not.
    let m = rule_with(FAKE_WITH_HEADER, MOVE_NEWS);
    let e = bulwark_ext();
    // Saved by Bulwark 1.23, so the value's lines are in the script.
    let ours = generate_before_1_24(&m, "keep;", &Options { extensions: &e, ..Default::default() });
    assert!(ours.contains("\"Hi\n# --- Server rules"));
    let other = ours.replace("# Rule: Receipts", "# Rule: Receipts (older)");
    let p = parsed_with(&other, &e);
    assert!(p.differs);
    assert_eq!(p.external, "keep;");
    assert_eq!(p.server_rules, "");
}

fn parsed_with(text: &str, e: &[String]) -> Parsed {
    match read(text, e) {
        Reading::Rules(p) => *p,
        other => panic!("{other:?}\n{text}"),
    }
}
