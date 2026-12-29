//! Whole scripts from Bulwark 1.26.3 (`bulwarkmail/webmail`, `lib/sieve/__tests__/__snapshots__/
//! script-corpus.test.ts.snap`, "Sieve generator output"): every condition, every action and the
//! vacation parts. Each must be read as ours and written back byte for byte.

use super::*;
use crate::filters::bulwark::read::{read, Parsed, Reading};

/// The extensions Bulwark's own test names.
fn extensions() -> Vec<String> {
    "fileinto mailbox mailboxid copy imap4flags body mime envelope regex reject vacation include date relational \
     spamtestplus comparator-i;ascii-numeric"
        .split(' ')
        .map(str::to_string)
        .collect()
}

fn parsed(text: &str) -> Parsed {
    match read(text, &extensions()) {
        Reading::Rules(p) => *p,
        other => panic!("{other:?}"),
    }
}

/// What a save writes for `p`.
fn again(p: &Parsed) -> String {
    let e = extensions();
    let opts = Options {
        external_requires: &p.external_requires,
        include_vacation: p.meta.include_vacation,
        vacation_script_name: p.vacation_script_name.as_deref().unwrap_or(""),
        vacation_audience_idle: p.vacation_audience_idle,
        server_rules: &p.server_rules,
        extensions: &e,
    };
    generate(&p.meta, &p.external, &opts)
}

fn script(json: &str, test: &str) -> String {
    format!(
        "/* @metadata:begin\n{json}\n@metadata:end */\n\nrequire [\"imap4flags\"];\n\n# Rule: R\nif {test} {{\n    addflag \"\\\\Seen\";\n}}\n"
    )
}

fn json(checked: &str, comparator: &str, value: &str) -> String {
    format!(
        r#"{{"version":1,{checked}"rules":[{{"id":"r","name":"R","enabled":true,"matchType":"all","conditions":[{{"field":"from","comparator":"{comparator}","value":"{value}"}}],"actions":[{{"type":"mark_read"}}],"stopProcessing":false}}]}}"#
    )
}

const CHECKED: &str = r#""externalRulesChecked":true,"#;

#[test]
fn bulwarks_own_scripts_are_read_and_written_back_byte_for_byte() {
    for (name, text) in [
        ("actions", include_str!("../../../../tests/fixtures/bulwark/actions-1.26.3.sieve")),
        ("conditions", include_str!("../../../../tests/fixtures/bulwark/conditions-1.26.3.sieve")),
        ("vacation", include_str!("../../../../tests/fixtures/bulwark/vacation-1.26.3.sieve")),
        ("away", include_str!("../../../../tests/fixtures/bulwark/away-1.26.3.sieve")),
    ] {
        let p = parsed(text);
        assert!(!p.differs, "{name}");
        assert_eq!(p.external, "", "{name}");
        assert_eq!(again(&p), text, "{name}");
    }
}

#[test]
fn the_mark_of_1_26_2_stays_where_it_was_and_is_not_added_without_need() {
    let with = script(&json(CHECKED, "contains", "news"), "header :contains \"From\" \"news\"");
    let p = parsed(&with);
    assert!(!p.differs);
    assert_eq!(again(&p), with);

    let without = script(&json("", "contains", "news"), "header :contains \"From\" \"news\"");
    let p = parsed(&without);
    assert!(!p.differs);
    assert_eq!(again(&p), without);
}

#[test]
fn rules_of_other_tools_stay_under_a_script_of_1_26() {
    let text = format!(
        "{}\n{EXTERNAL_HEADER}\nif header :is \"X-Mine\" \"1\" {{\n    keep;\n}}\n",
        script(&json(CHECKED, "address_contains", "news"), "address :contains \"From\" \"news\"")
    );
    let p = parsed(&text);
    assert!(!p.differs && p.external.starts_with("if header :is \"X-Mine\""));
    assert_eq!(again(&p), text);
}

#[test]
fn a_wildcard_in_starts_with_is_text_and_an_old_rule_keeps_what_it_matched() {
    let meta = json("", "starts_with", "a*b?");
    let now = script(&meta, r#"header :matches "From" "a\\*b\\?*""#);
    let p = parsed(&now);
    assert!(!p.differs);
    assert_eq!(again(&p), now);

    // Saved before 1.26 the characters were wildcards: the rule says so now, and the test the server
    // runs is the same one after a save.
    for (comparator, pattern) in [("starts_with", "a*b?*"), ("ends_with", "*a*b?")] {
        let test = format!(r#"header :matches "From" "{pattern}""#);
        let p = parsed(&script(&json("", comparator, "a*b?"), &test));
        assert!(p.differs && p.external.is_empty());
        let next = again(&p);
        assert_eq!(next, script(&json("", "matches", pattern), &test));
        assert!(!parsed(&next).differs);
    }
}

#[test]
fn an_old_form_is_known_on_a_server_with_other_extensions_and_with_the_region_elsewhere() {
    let meta = json("", "starts_with", "a?")
        .replace(r#"{"type":"mark_read"}"#, r#"{"type":"move","value":"N","mailboxId":"m"}"#);
    let meta = Metadata::from_json(&meta).unwrap();
    // Written without mailbox ids and the spam guard.
    let few: Vec<String> = vec!["fileinto".into()];
    let old = generate_before_1_26(&meta, "", &Options { extensions: &few, ..Default::default() });
    let p = parsed(&old);
    assert!(p.differs && again(&p).contains(r#""a?*""#), "{}", again(&p));

    let moved = format!("{old}\n{SERVER_RULES_BEGIN}\nkeep;\n{SERVER_RULES_END}\n");
    let p = parsed(&moved);
    assert!(p.differs && p.server_rules == "keep;" && p.external.is_empty());
    assert!(again(&p).contains(r#""a?*""#));
}

#[test]
fn a_block_bulwark_1_26_1_left_under_the_external_header_goes_and_the_rest_stays() {
    let meta = json("", "starts_with", "a*");
    let now = script(&meta, r#"header :matches "From" "a\\**""#);
    let left = "# Rule: R\nif header :matches \"From\" \"a**\" {\n    addflag \"\\\\Seen\";\n}";
    let (one, two) = ("if header :is \"X-A\" \"1\" {\n    keep;\n}", "if header :is \"X-B\" \"1\" {\n    keep;\n}");
    let with = |external: &str| format!("{now}\n{EXTERNAL_HEADER}\n{external}\n");

    let p = parsed(&with(&format!("{one}\n\n{left}\n\n{two}")));
    assert!(p.differs);
    assert_eq!(p.external, format!("{one}\n\n{two}"));
    // The script says from then on that this was done, so a copy put there later is the user's.
    let marked = |text: String| text.replace("{\"version\":1,", &format!("{{\"version\":1,{CHECKED}"));
    let mut text = again(&p);
    assert_eq!(text, marked(with(&format!("{one}\n\n{two}"))));
    for _ in 0..3 {
        text = again(&parsed(&text));
    }
    assert_eq!(text, marked(with(&format!("{one}\n\n{two}"))));
    let later = marked(with(&format!("{one}\n\n{left}")));
    assert_eq!(again(&parsed(&later)), later);
    assert_eq!(parsed(&with(left)).external, "");

    // With a comment of the user's own above it, however far, or after a comment on the line before.
    for mine in ["# mine\n", "# mine;\n\n", "/* mine */\n", "keep; # mine\n"] {
        let kept = format!("{mine}{left}");
        assert_eq!(parsed(&with(&kept)).external, kept);
    }

    // Half of a chain: without it the `else` would go with another `if`, or with none.
    for rest in ["\nelse {\n    stop;\n}", "\n\n# note\n/* and */ ELSIF true {\n    stop;\n}"] {
        let chain = format!("{left}{rest}");
        assert_eq!(parsed(&with(&format!("{one}\n\n{chain}"))).external, format!("{one}\n\n{chain}"));
    }

    // Written by hand under the rules without a header, or under rules still in the old form: 1.26.1
    // left neither. They stay, also over the saves that write the header and the present form.
    let old = script(&meta, "header :matches \"From\" \"a**\"");
    for source in [format!("{now}\n{left}\n"), format!("{old}\n{EXTERNAL_HEADER}\n{left}\n")] {
        let mut text = source;
        for _ in 0..3 {
            let p = parsed(&text);
            assert_eq!(p.external, left);
            text = again(&p);
        }
    }

    // Not letter for letter, inside a string, or after Bulwark has looked: someone else's.
    let other = left.replace("Seen", "Flagged");
    assert_eq!(parsed(&with(&other)).external, other);
    let quoted = format!("vacation text:\n{left}\n.\n;");
    assert_eq!(parsed(&with(&quoted)).external, quoted);
    let checked = with(left).replace("{\"version\":1,", &format!("{{\"version\":1,{CHECKED}"));
    assert_eq!(parsed(&checked).external, left);
    // What is written today is no leftover either.
    let same = &now[now.find("# Rule: R").unwrap()..];
    assert_eq!(parsed(&with(same)).external, same.trim());
}

#[test]
fn a_rule_made_later_does_not_take_a_like_external_rule_away() {
    // The user's own, for the keyword "$work"; Bulwark up to 1.4.13 wrote a label like that.
    let mine = "# Rule: R\nif header :contains \"From\" \"news\" {\n    addflag \"$work\";\n}";
    let first = script(&json("", "is", "other"), "header :is \"From\" \"other\"");
    let mut p = parsed(&format!("{first}\n{EXTERNAL_HEADER}\n{mine}\n"));
    assert!(!p.differs && p.external == mine);
    let label =
        json("", "contains", "news").replace(r#"{"type":"mark_read"}"#, r#"{"type":"add_label","value":"work"}"#);
    p.meta.rules = Metadata::from_json(&label).unwrap().rules;
    assert!(earlier_blocks(&p.meta.rules[0]).contains(&mine.to_string()));
    for _ in 0..3 {
        p = parsed(&again(&p));
        assert_eq!(p.external, mine);
    }
}

#[test]
fn a_block_of_a_much_older_version_is_known_as_left_behind() {
    let old_ways = [
        (r#"{"field":"body","comparator":"not_contains","value":"x"}"#, "body :contains \"x\""),
        (r#"{"field":"subject","comparator":"regex","value":"^x"}"#, "header :contains \"Subject\" \"^x\""),
        (r#"{"field":"from","comparator":"address_is","value":"a@b.c"}"#, "header :contains \"From\" \"a@b.c\""),
        (
            r#"{"field":"attachment","comparator":"has_type","value":["pdf","xml"]}"#,
            "header :mime :anychild :matches \"Content-Disposition\" [\"*.pdf*\", \"*.xml*\"]",
        ),
    ];
    for (condition, test) in old_ways {
        let rule = J::parse(&format!(
            r#"{{"id":"r","name":"R","enabled":true,"matchType":"all","conditions":[{condition}],"actions":[{{"type":"discard"}}],"stopProcessing":false}}"#
        ));
        let blocks = earlier_blocks(&Rule::from_j(&rule.unwrap()).unwrap());
        assert!(blocks.contains(&format!("# Rule: R\nif {test} {{\n    discard;\n}}")), "{blocks:?}");
    }
}

#[test]
fn address_contains_that_an_older_version_wrote_as_contains_is_written_anew() {
    let meta = json("", "address_contains", "news");
    let p = parsed(&script(&meta, "header :contains \"From\" \"news\""));
    assert!(p.differs);
    assert_eq!(again(&p), script(&meta, "address :contains \"From\" \"news\""));
}

#[test]
fn a_rule_without_a_value_is_left_out_of_the_script() {
    let meta = Metadata::from_json(&json("", "contains", "")).unwrap();
    assert_eq!(skip_reason(&meta.rules[0]), Some("it has a condition without a value"));
    let text = generate(&meta, "", &Options::default());
    assert!(!text.contains("# Rule:") && text.contains("\"id\":\"r\""));
}

#[test]
fn include_is_found_in_any_case() {
    assert!(mentions_include("INCLUDE :personal \"x\";") && mentions_include("include \"x\";"));
    assert!(!mentions_include("included"));
}

#[test]
fn the_actions_of_much_older_versions_are_known_too() {
    let blocks = |actions: &str, stop: bool| {
        let rule = J::parse(&format!(
            r#"{{"id":"r","name":"R","enabled":true,"matchType":"all","conditions":[{{"field":"subject","comparator":"contains","value":"x"}}],"actions":[{actions}],"stopProcessing":{stop}}}"#
        ));
        earlier_blocks(&Rule::from_j(&rule.unwrap()).unwrap())
    };
    let block = |lines: &str| format!("# Rule: R\nif header :contains \"Subject\" \"x\" {{\n    {lines}\n}}");
    let cases = [
        (r#"{"type":"discard"}"#, true, "discard;"),
        (r#"{"type":"move","value":"A"},{"type":"mark_read"}"#, false, "fileinto \"A\";\n    addflag \"\\\\Seen\";"),
        (r#"{"type":"forward","value":"a@x.org","keepCopy":true}"#, false, "redirect \"a@x.org\";"),
        (r#"{"type":"keep"}"#, false, "keep;"),
        (r#"{"type":"add_label","value":"work"}"#, false, "addflag \"$work\";"),
    ];
    for (actions, stop, lines) in cases {
        let found = blocks(actions, stop);
        assert!(found.contains(&block(lines)), "{lines}: {found:?}");
    }
}
