//! Expected outputs from Bulwark 1.22 (`bulwarkmail/webmail` 1.22.2): the body comparisons of
//! 53d0905, "Delivered to" of 01fa979, the server rules region of #1276 and Stalwart 1.2's
//! "managed" include with its audience of a1cec99 and fb36e2c. Taken from Bulwark's own tests
//! (`lib/sieve/__tests__/generator.test.ts`, `delivered-to.test.ts`, `server-rules.test.ts`,
//! `vacation-audience.test.ts`) and written out as whole scripts where they only test parts.

use super::*;
use crate::filters::bulwark::read::{read, server_rules_region, Parsed, Reading};

fn ext(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

fn meta_of(json: &str) -> Metadata {
    Metadata::from_json(json).unwrap()
}

fn head(json: &str) -> String {
    format!("/* @metadata:begin\n{json}\n@metadata:end */\n")
}

fn parsed(text: &str, extensions: &[String]) -> Parsed {
    match read(text, extensions) {
        Reading::Rules(p) => *p,
        other => panic!("{other:?}"),
    }
}

/// Writes what `p` read back, as a save does.
fn again(p: &Parsed, extensions: &[String]) -> String {
    generate(
        &p.meta,
        &p.external,
        &Options {
            external_requires: &p.external_requires,
            include_vacation: p.meta.include_vacation,
            vacation_script_name: p.vacation_script_name.as_deref().unwrap_or(""),
            vacation_audience_idle: p.vacation_audience_idle,
            server_rules: &p.server_rules,
            extensions,
        },
    )
}

// ---- body (53d0905) -------------------------------------------------------------------------

fn body_rule(comparator: &str) -> String {
    format!(
        "{{\"id\":\"rule-1\",\"name\":\"Test Rule\",\"enabled\":true,\"matchType\":\"all\",\"conditions\":[{{\"field\":\"body\",\"comparator\":\"{comparator}\",\"value\":\"x\"}}],\"actions\":[{{\"type\":\"mark_read\"}}],\"stopProcessing\":false}}"
    )
}

#[test]
fn each_body_comparison_is_the_test_it_names() {
    let r = body_rule("not_contains").replace("\"x\"", "\"unsubscribe\"");
    let json = format!("{{\"version\":1,\"rules\":[{r}]}}");
    let want = format!(
        "{}\nrequire [\"body\", \"imap4flags\"];\n\n# Rule: Test Rule\nif not body :contains \"unsubscribe\" {{\n    addflag \"\\\\Seen\";\n}}\n",
        head(&json)
    );
    assert_eq!(generate(&meta_of(&json), "", &Options::default()), want);
    for (comparator, test) in [
        ("contains", "body :contains \"x\""),
        ("is", "body :is \"x\""),
        ("not_is", "not body :is \"x\""),
        ("starts_with", "body :matches \"x*\""),
        ("ends_with", "body :matches \"*x\""),
        ("matches", "body :matches \"x\""),
        ("regex", "body :regex \"x\""),
    ] {
        let json = format!("{{\"version\":1,\"rules\":[{}]}}", body_rule(comparator));
        let out = generate(&meta_of(&json), "", &Options::default());
        assert!(out.contains(&format!("\nif {test} {{\n")), "{comparator}: {out}");
        // Read back as ours and written the same again.
        let p = parsed(&out, &[]);
        assert!(!p.differs);
        assert_eq!(again(&p, &[]), out);
    }
}

// ---- delivered to (01fa979) -----------------------------------------------------------------

fn alias_rule(id: &str, name: &str, conditions: &str, tail: &str) -> String {
    format!(
        "{{\"id\":\"{id}\",\"name\":\"{name}\",\"enabled\":true,\"matchType\":\"all\",\"conditions\":[{conditions}],\"actions\":[{{\"type\":\"add_label\",\"value\":\"shop\"}}],\"stopProcessing\":false{tail}}}"
    )
}

#[test]
fn delivered_to_is_an_envelope_test_and_version_two() {
    let c = "{\"field\":\"delivered_to\",\"comparator\":\"address_is\",\"value\":\"shop@example.com\"}";
    let r = alias_rule("rule-1", "Alias", c, "");
    let json = format!("{{\"version\":1,\"rules\":[{r}]}}");
    let want = format!(
        "{}\nrequire [\"envelope\", \"imap4flags\"];\n\n# Rule: Alias\nif envelope :is \"to\" \"shop@example.com\" {{\n    addflag \"$label:shop\";\n}}\n",
        head(&format!("{{\"version\":2,\"rules\":[{r}]}}"))
    );
    assert_eq!(generate(&meta_of(&json), "", &Options::default()), want);

    let domains =
        "{\"field\":\"delivered_to\",\"comparator\":\"domain_is\",\"value\":[\"example.com\",\"example.org\"]}";
    let out = generate(
        &meta_of(&format!("{{\"version\":1,\"rules\":[{}]}}", alias_rule("r", "A", domains, ""))),
        "",
        &Options::default(),
    );
    assert!(out.contains("if envelope :domain :is \"to\" [\"example.com\", \"example.org\"] {"));
    let quote = "{\"field\":\"delivered_to\",\"comparator\":\"contains\",\"value\":\"a\\\"b\\\\c\"}";
    let out = generate(
        &meta_of(&format!("{{\"version\":1,\"rules\":[{}]}}", alias_rule("r", "A", quote, ""))),
        "",
        &Options::default(),
    );
    assert!(out.contains("if envelope :contains \"to\" \"a\\\"b\\\\c\" {"), "{out}");
    // A rule that is off needs no envelope, but the metadata is version 2 all the same.
    let off = alias_rule("r", "A", c, "").replace("\"enabled\":true", "\"enabled\":false");
    let out = generate(&meta_of(&format!("{{\"version\":1,\"rules\":[{off}]}}")), "", &Options::default());
    assert!(!out.contains("\"envelope\"") && out.contains("{\"version\":2,"));
}

#[test]
fn delivered_to_reads_back_and_writes_the_same_script() {
    let rules = [
        alias_rule(
            "rule-1",
            "Alias",
            "{\"field\":\"delivered_to\",\"comparator\":\"address_is\",\"value\":[\"shop@example.com\",\"news@example.com\"]}",
            "",
        ),
        alias_rule("rule-2", "Domain", "{\"field\":\"delivered_to\",\"comparator\":\"domain_is\",\"value\":\"example.org\"}", ""),
        alias_rule(
            "rule-3",
            "Mixed",
            "{\"field\":\"delivered_to\",\"comparator\":\"contains\",\"value\":\"+lists\"},{\"field\":\"subject\",\"comparator\":\"contains\",\"value\":\"x\"}",
            "",
        )
        .replace("\"matchType\":\"all\"", "\"matchType\":\"any\""),
    ];
    let json = format!("{{\"version\":2,\"rules\":[{}]}}", rules.join(","));
    let script = generate(&meta_of(&json), "", &Options::default());
    let p = parsed(&script, &[]);
    assert!(!p.differs && p.meta.rules.len() == 3);
    assert_eq!(again(&p, &[]), script);
    assert!(script.contains("if anyof(envelope :contains \"to\" \"+lists\", header :contains \"Subject\" \"x\") {"));
}

// ---- server rules region (#1276) -------------------------------------------------------------

const EXTENSIONS: [&str; 7] = ["fileinto", "mailbox", "include", "envelope", "copy", "relational", "spamtestplus"];
const SERVER: &str = "include :personal :optional \"host-rules\";";
const BEGIN: &str = "# --- Server rules (managed outside Bulwark) ---";
const END: &str = "# --- End of server rules ---";

fn archive_rule(id: &str) -> String {
    format!(
        "{{\"id\":\"{id}\",\"name\":\"Rule {id}\",\"enabled\":true,\"matchType\":\"all\",\"conditions\":[{{\"field\":\"from\",\"comparator\":\"contains\",\"value\":\"{id}@example.net\"}}],\"actions\":[{{\"type\":\"move\",\"value\":\"Archive\"}}],\"stopProcessing\":false}}"
    )
}

#[test]
fn the_server_rules_come_first_after_require() {
    let e = ext(&EXTENSIONS);
    let mut m = meta_of(&format!("{{\"version\":1,\"rules\":[{}]}}", archive_rule("a")));
    m.include_vacation = true;
    let opts = Options { include_vacation: true, server_rules: SERVER, extensions: &e, ..Default::default() };
    let guard = "not spamtest :percent :value \"ge\" :comparator \"i;ascii-numeric\" \"50\"";
    let want = format!(
        "{}\nrequire [\"comparator-i;ascii-numeric\", \"fileinto\", \"include\", \"relational\", \"spamtestplus\"];\n\n{BEGIN}\n{SERVER}\n{END}\n\n# Vacation auto-reply\ninclude :personal :optional \"vacation\";\n\n# Rule: Rule a\nif allof(header :contains \"From\" \"a@example.net\", {guard}) {{\n    fileinto \"Archive\";\n}}\n",
        head(&format!("{{\"version\":1,\"rules\":[{}],\"includeVacation\":true}}", archive_rule("a")))
    );
    let script = generate(&m, "", &opts);
    assert_eq!(script, want);
    // Read back as the region, not as a rule, and written the same again.
    let p = parsed(&script, &e);
    assert_eq!(p.server_rules, SERVER);
    assert!(!p.differs && p.external.is_empty() && p.meta.include_vacation);
    assert_eq!(again(&p, &e), script);
    // It needs include with the away message off as well.
    let alone =
        generate(&meta_of("{\"version\":1,\"rules\":[]}"), "", &Options { server_rules: SERVER, ..Default::default() });
    assert_eq!(
        alone,
        format!("{}\nrequire [\"include\"];\n\n{BEGIN}\n{SERVER}\n{END}\n", head("{\"version\":1,\"rules\":[]}"))
    );
}

#[test]
fn a_region_found_after_the_rules_moves_up_once() {
    let e = ext(&EXTENSIONS);
    let base = generate(
        &meta_of(&format!("{{\"version\":1,\"rules\":[{}]}}", archive_rule("a"))),
        "",
        &Options { extensions: &e, ..Default::default() },
    );
    let script =
        format!("{}\n\n{BEGIN}\n{SERVER}\n{END}\n", base.trim_end().replacen("require [", "require [\"include\", ", 1));
    let p = parsed(&script, &e);
    assert_eq!(p.server_rules, SERVER);
    assert!(p.external.is_empty() && p.differs);
    let written = again(&p, &e);
    assert!(written.find(BEGIN).unwrap() < written.find("# Rule: Rule a").unwrap());
    assert_eq!(written.matches(SERVER).count(), 1);
    // The second read is exact.
    assert!(!parsed(&written, &e).differs);
}

#[test]
fn external_rules_stay_after_the_rules_and_the_region_first() {
    let e = ext(&EXTENSIONS);
    let external = "if header :contains \"subject\" \"x\" {\n    fileinto \"X\";\n}";
    let base = generate(
        &meta_of("{\"version\":1,\"rules\":[]}"),
        external,
        &Options { server_rules: SERVER, extensions: &e, external_requires: &ext(&["fileinto"]), ..Default::default() },
    );
    let p = parsed(&base, &e);
    assert_eq!((p.server_rules.as_str(), p.external.as_str()), (SERVER, external));
    // The first save says that the external section was looked through, the next one changes nothing.
    let written = again(&p, &e);
    assert_eq!(written, base.replacen("{\"version\":1,", "{\"version\":1,\"externalRulesChecked\":true,", 1));
    assert_eq!(again(&parsed(&written, &e), &e), written);
    assert!(written.find(BEGIN).unwrap() < written.find("External rules").unwrap());
}

#[test]
fn a_script_of_only_the_region_is_no_rules_not_foreign() {
    let p = parsed(&format!("require [\"include\"];\n\n{BEGIN}\n{SERVER}\n{END}\n"), &[]);
    assert!(p.meta.rules.is_empty() && p.external.is_empty());
    assert_eq!(p.server_rules, SERVER);
    let written = again(&p, &[]);
    assert_eq!(
        written,
        format!("{}\nrequire [\"include\"];\n\n{BEGIN}\n{SERVER}\n{END}\n", head("{\"version\":1,\"rules\":[]}"))
    );
    // Anything else besides it keeps the script another program's.
    let more = format!("require [\"include\"];\n\n{BEGIN}\n{SERVER}\n{END}\nif true {{ keep; }}\n");
    assert_eq!(read(&more, &[]), Reading::Foreign);
}

#[test]
fn a_region_needs_its_end_and_lines_of_its_own() {
    assert!(server_rules_region(&format!("{BEGIN}\n{SERVER}\n")).is_none());
    assert!(server_rules_region(&format!("# note: {BEGIN}\n{SERVER}\n{END}\n")).is_none());
    let (cleaned, inside) = server_rules_region(&format!("a\n  {BEGIN}  \n{SERVER}\n{END}\nb\n")).unwrap();
    assert_eq!((cleaned.as_str(), inside.as_str()), ("a\nb\n", SERVER));
}

// ---- "managed" and the audience (a1cec99, fb36e2c) ----------------------------------------

const AUDIENCE_EXT: [&str; 4] = ["fileinto", "imap4flags", "include", "envelope"];

fn boersen() -> String {
    "{\"id\":\"r1\",\"name\":\"Boersen\",\"enabled\":true,\"matchType\":\"all\",\"conditions\":[{\"field\":\"from\",\"comparator\":\"contains\",\"value\":\"autoscout24\"}],\"actions\":[{\"type\":\"mark_read\"}],\"stopProcessing\":false}".into()
}

fn with_audience(audience: &str) -> Metadata {
    meta_of(&format!(
        "{{\"version\":2,\"rules\":[{}],\"includeVacation\":true,\"vacationAudience\":{audience}}}",
        boersen()
    ))
}

fn reply_block(script: &str) -> &str {
    let start = script.find("# Vacation auto-reply").unwrap();
    let end = script[start..].find("\n\n").map_or(script.len(), |n| start + n);
    &script[start..end]
}

#[test]
fn an_include_that_stays_while_off_runs_for_every_sender() {
    let e = ext(&AUDIENCE_EXT);
    let m = with_audience("{\"only\":\"external\",\"domains\":[\"example.com\",\"example.org\"]}");
    let opts = Options {
        include_vacation: true,
        vacation_script_name: "managed",
        vacation_audience_idle: true,
        extensions: &e,
        ..Default::default()
    };
    let script = generate(&m, "", &opts);
    assert_eq!(reply_block(&script), "# Vacation auto-reply\ninclude :personal :optional \"managed\";");
    assert!(script.contains("\nrequire [\"imap4flags\", \"include\"];\n"));
    let p = parsed(&script, &e);
    assert_eq!(p.vacation_script_name.as_deref(), Some("managed"));
    assert!(p.vacation_audience_idle && !p.differs);
    assert_eq!(again(&p, &e), script);

    // Narrowed again, and read back as narrowed.
    let narrowed = generate(&m, "", &Options { vacation_audience_idle: false, ..opts.clone() });
    assert_eq!(
        reply_block(&narrowed),
        "# Vacation auto-reply\nif not envelope :domain :is \"from\" [\"example.com\", \"example.org\"] {\n    include :personal :optional \"managed\";\n}"
    );
    let p = parsed(&narrowed, &e);
    assert!(!p.vacation_audience_idle && !p.differs);
    assert_eq!(again(&p, &e), narrowed);
    // The old "vacation" include with an idle audience reads back too.
    let idle = generate(&m, "", &Options { vacation_script_name: "", ..opts });
    assert_eq!(reply_block(&idle), "# Vacation auto-reply\ninclude :personal :optional \"vacation\";");
    let p = parsed(&idle, &e);
    assert!(p.vacation_audience_idle && p.vacation_script_name.as_deref() == Some("vacation"));
}

#[test]
fn around_managed_the_audience_keeps_to_its_period() {
    let now = "currentdate :zone \"+0000\"";
    let from = format!("anyof({now} :value \"gt\" \"date\" \"2026-12-24\", allof({now} :is \"date\" \"2026-12-24\", {now} :value \"ge\" \"time\" \"08:00:00\"))");
    let until = format!("anyof({now} :value \"lt\" \"date\" \"2027-01-06\", allof({now} :is \"date\" \"2027-01-06\", {now} :value \"le\" \"time\" \"17:30:00\"))");
    let senders = "envelope :domain :is \"from\" [\"example.com\", \"example.org\"]";
    let block =
        |test: &str| format!("# Vacation auto-reply\nif {test} {{\n    include :personal :optional \"managed\";\n}}");
    let with_dates = ext(&["fileinto", "imap4flags", "include", "envelope", "date", "relational"]);
    let write = |period: &str, extensions: &[String]| {
        let m =
            with_audience(&format!("{{\"only\":\"internal\",\"domains\":[\"example.com\",\"example.org\"]{period}}}"));
        generate(
            &m,
            "",
            &Options { include_vacation: true, vacation_script_name: "managed", extensions, ..Default::default() },
        )
    };
    let both = ",\"activeFrom\":\"2026-12-24T09:00:00+01:00\",\"activeUntil\":\"2027-01-06T17:30:00Z\"";
    let script = write(both, &with_dates);
    assert_eq!(reply_block(&script), block(&format!("anyof({senders}, not allof({from}, {until}))")));
    assert!(script.contains("\nrequire [\"date\", \"envelope\", \"imap4flags\", \"include\", \"relational\"];\n"));
    let p = parsed(&script, &with_dates);
    assert!(!p.differs && !p.vacation_audience_idle);
    assert_eq!(p.meta.vacation_audience.as_ref().unwrap().active_from.as_deref(), Some("2026-12-24T09:00:00+01:00"));
    assert_eq!(again(&p, &with_dates), script);
    // One end left open.
    let one = write(",\"activeFrom\":\"2026-12-24T09:00:00+01:00\"", &with_dates);
    assert_eq!(reply_block(&one), block(&format!("anyof({senders}, not {from})")));
    let other = write(",\"activeUntil\":\"2027-01-06T17:30:00Z\"", &with_dates);
    assert_eq!(reply_block(&other), block(&format!("anyof({senders}, not {until})")));
    // A server that cannot test the date: narrowed throughout, the period kept.
    let untested = write(both, &ext(&AUDIENCE_EXT));
    assert_eq!(reply_block(&untested), block(senders));
    assert!(untested.contains("\"activeUntil\":\"2027-01-06T17:30:00Z\"}"));
}

#[test]
fn an_audience_period_that_cannot_be_read_makes_the_script_opaque() {
    let e = ext(&AUDIENCE_EXT);
    let m = with_audience(
        "{\"only\":\"internal\",\"domains\":[\"example.com\",\"example.org\"],\"activeUntil\":\"2027-01-06T17:30:00Z\"}",
    );
    let script = generate(&m, "", &Options { include_vacation: true, extensions: &e, ..Default::default() });
    let broken = script.replace("\"activeUntil\":\"2027-01-06T17:30:00Z\"", "\"activeUntil\":\"2027-01-06\"");
    assert_eq!(read(&broken, &e), Reading::Opaque);
}
