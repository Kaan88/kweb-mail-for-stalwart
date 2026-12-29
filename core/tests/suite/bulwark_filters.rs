//! M12 stage 2a against the mock server: the filters in Bulwark's model, through the `Core` object
//! the way the app uses them (`filters_state`, `filters_save`, ...).

use std::sync::Arc;

use crate::support::MockServer;
use kweb_core::{
    ffi::{Core, FiltersState, RuleMove},
    model::{FilterCondition, FilterField, FilterMatch, FilterRule},
    secrets::MemorySecrets,
    Error,
};
use serde_json::{json, Value};
use tokio::runtime::Runtime;

const EXTENSIONS: [&str; 13] = [
    "body",
    "copy",
    "date",
    "fileinto",
    "imap4flags",
    "include",
    "mailbox",
    "mailboxid",
    "regex",
    "relational",
    "spamtestplus",
    "comparator-i;ascii-numeric",
    "reject",
];

struct Rig {
    core: Arc<Core>,
    server: MockServer,
    _rt: Runtime,
    _dir: tempfile::TempDir,
}

impl Rig {
    fn new() -> Rig {
        let rig = Rig::bare();
        // The editor reads before it writes.
        let _ = rig.core.filters_state();
        rig
    }

    /// A signed-in rig whose core has not read anything yet.
    fn bare() -> Rig {
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
        let server = rt.block_on(MockServer::start());
        server.set_sieve_extensions(&EXTENSIONS);
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("cache.db").to_string_lossy().into_owned();
        let core = Core::new(db_path, Arc::new(MemorySecrets::default())).unwrap();
        let url = core.begin_sign_in_with_redirect(server.url(), "ovh.kweb.mail:/oauth/callback".into()).unwrap();
        core.complete_sign_in(server.authorize(&url).unwrap()).unwrap();
        Rig { core, server, _rt: rt, _dir: dir }
    }

    fn state(&self) -> FiltersState {
        self.core.filters_state().unwrap()
    }

    fn refusal(&self, result: Result<FiltersState, Error>) -> String {
        match result {
            Err(Error::Invalid { msg }) => msg,
            other => panic!("expected a refusal, got {other:?}"),
        }
    }
}

fn rules(state: &FiltersState) -> Vec<Value> {
    serde_json::from_str::<Value>(&state.rules_json).unwrap().as_array().unwrap().clone()
}

fn rule(id: &str, name: &str, extra: &str) -> String {
    format!(
        "{{\"id\":\"{id}\",\"name\":\"{name}\",\"enabled\":true,\"matchType\":\"all\",\"conditions\":[{{\"field\":\"from\",\"comparator\":\"contains\",\"value\":\"news@example.org\"}}],\"actions\":[{{\"type\":\"move\",\"value\":\"Archive\",\"mailboxId\":\"mb2\"}}],\"stopProcessing\":false{extra}}}"
    )
}

fn list(items: &[String]) -> String {
    format!("[{}]", items.join(","))
}

const FIXTURE: &str = include_str!("../fixtures/bulwark/mixed-origins.sieve");

#[test]
fn a_new_account_has_no_script_and_the_server_says_what_it_can() {
    let rig = Rig::bare();
    let s = rig.state();
    assert!(s.supported && s.script_name.is_empty() && !s.active && !s.opaque && !s.foreign);
    assert_eq!(s.rules_json, "[]");
    assert!(s.capabilities.regex && s.capabilities.period && s.capabilities.mailboxid && s.capabilities.spamguard);
    assert_eq!(s.capabilities.redirect_limit, Some(1));
    assert!(!s.vacation_included && !s.old_script_present && !s.migration_pending);
    let none = Rig::bare();
    none.server.set_sieve_enabled(false);
    assert!(!none.core.filters_state().unwrap().supported);
}

#[test]
fn a_script_made_by_bulwark_is_read_and_saved_back_byte_for_byte() {
    let rig = Rig::new();
    rig.server.set_sieve_extensions(&["body", "copy", "fileinto", "imap4flags", "include", "relational"]);
    // Bulwark writes the external section straight under its header; the hand-made fixture has a
    // blank line there.
    let text = FIXTURE.replace("\r\n", "\n").replace("Bulwark) ---\n\n", "Bulwark) ---\n");
    rig.server.put_sieve_script("bulwark-made", &text, true);
    let s = rig.state();
    assert_eq!((s.script_name.as_str(), s.active, s.opaque, s.foreign), ("bulwark-made", true, false, false));
    assert_eq!(rules(&s).len(), 2);
    assert_eq!(rules(&s)[0]["name"], "Archive newsletters");
    assert_eq!(s.external_blocks.len(), 1);
    assert_eq!(s.external_blocks[0].origin_label, "Roundcube");
    assert!(
        s.external_blocks[0].raw.contains("Nextcloud Mail - begin") && s.external_blocks[0].raw.contains("LowPriority")
    );
    // Saving the rules as they are changes nothing, the external section included, but for the mark
    // that it was looked through; the save after that changes nothing at all.
    let marked = text.replacen("{\"version\":1,", "{\"version\":1,\"externalRulesChecked\":true,", 1);
    assert_ne!(marked, text);
    let saved = rig.core.filters_save(s.rules_json.clone()).unwrap();
    assert_eq!(rig.server.sieve_text("bulwark-made").unwrap(), marked);
    let saved = rig.core.filters_save(saved.rules_json).unwrap();
    assert_eq!(rig.server.sieve_text("bulwark-made").unwrap(), marked);
    assert_eq!(saved.external_blocks, s.external_blocks);
    assert!(saved.active && rig.server.sieve_active().as_deref() == Some("bulwark-made"));
}

#[test]
fn editing_one_rule_leaves_a_rule_with_regex_period_and_unknown_keys_intact() {
    let rig = Rig::new();
    let special = "{\"id\":\"sp\",\"name\":\"Special\",\"enabled\":true,\"matchType\":\"any\",\"conditions\":[{\"field\":\"subject\",\"comparator\":\"regex\",\"value\":\"^inv\\\\d+\"},{\"field\":\"size\",\"comparator\":\"greater_than\",\"value\":\"2M\"}],\"actions\":[{\"type\":\"forward\",\"value\":\"a@example.org\",\"keepCopy\":true}],\"stopProcessing\":false,\"activeFrom\":\"2026-10-05T08:00:00+02:00\",\"activeUntil\":\"2026-10-16T16:00:00.000Z\",\"future\":{\"a\":[1,2]}}";
    let first = rule("r1", "Plain", "");
    let saved = rig.core.filters_save(list(&[first.clone(), special.to_string()])).unwrap();
    assert!(saved.active, "a first script is switched on");
    assert_eq!(rig.server.sieve_active().as_deref(), Some("filters"));
    let text = rig.server.sieve_text("filters").unwrap();
    assert!(text.starts_with("/* @metadata:begin\n{\"version\":2,"), "{text}");
    assert!(text.contains("header :regex \"Subject\" \"^inv\\\\d+\""), "{text}");
    assert!(text.contains("currentdate :zone \"+0000\" :value \"ge\" \"time\" \"06:00:00\""), "{text}");
    assert!(text.contains("redirect :copy \"a@example.org\";"));
    let before = rules(&saved)[1].clone();
    assert_eq!(before["future"], json!({"a": [1, 2]}));
    let after = rig.core.filters_rule_toggle("r1".into(), false).unwrap();
    assert_eq!(rules(&after)[1], before);
    assert_eq!(rules(&after)[0]["enabled"], false);
    assert!(!rig.server.sieve_text("filters").unwrap().contains("# Rule: Plain"));
    // The host sends a rule without the key it does not know: the core puts it back.
    let mut sent = rules(&after);
    sent[1].as_object_mut().unwrap().remove("future");
    let kept = rig.core.filters_save(Value::Array(sent).to_string()).unwrap();
    assert_eq!(rules(&kept)[1]["future"], json!({"a": [1, 2]}));
}

#[test]
fn rules_move_and_are_deleted_and_the_switch_stops_and_starts_the_script() {
    let rig = Rig::new();
    rig.core.filters_save(list(&[rule("a", "A", ""), rule("b", "B", ""), rule("c", "C", "")])).unwrap();
    let s = rig.core.filters_rule_move("c".into(), RuleMove::Up).unwrap();
    let ids: Vec<String> = rules(&s).iter().map(|r| r["id"].as_str().unwrap().to_string()).collect();
    assert_eq!(ids, ["a", "c", "b"]);
    let s = rig.core.filters_rule_delete("a".into()).unwrap();
    assert_eq!(rules(&s).len(), 2);
    let off = rig.core.filters_set_enabled(false).unwrap();
    assert!(!off.active);
    assert_eq!(rig.server.sieve_active(), None);
    let writes = rig.server.request_count("SieveScript/set");
    let on = rig.core.filters_set_enabled(true).unwrap();
    assert!(on.active && rig.server.sieve_active().as_deref() == Some("filters"));
    assert_eq!(rig.server.request_count("SieveScript/set"), writes + 1, "only the activation");
    let gone = rig.core.filters_rule_delete("zz".into());
    assert!(rig.refusal(gone).contains("not there"));
}

#[test]
fn a_foreign_or_opaque_script_is_shown_and_never_rewritten() {
    let rig = Rig::new();
    rig.server.put_sieve_script("theirs", "require \"fileinto\";\nfileinto \"A\";\n", true);
    let s = rig.state();
    assert!(s.foreign && !s.opaque && s.raw_text.contains("fileinto \"A\""));
    let writes = rig.server.request_count("SieveScript/set");
    let refused = rig.core.filters_save(list(&[rule("a", "A", "")]));
    assert!(rig.refusal(refused).contains("cannot be read"));
    assert_eq!(rig.server.request_count("SieveScript/set"), writes);
    assert_eq!(rig.server.sieve_text("theirs").unwrap(), "require \"fileinto\";\nfileinto \"A\";\n");
    // A broken metadata comment is opaque.
    rig.server.put_sieve_script("theirs", "/* @metadata:begin\n{oops\n@metadata:end */\nkeep;\n", true);
    let s = rig.state();
    assert!(s.opaque && !s.foreign);
    // The raw editor writes text as it is; the server's refusal is shown.
    rig.server.refuse_sieve_validation(Some("Expected token at line 1"));
    let refused = rig.core.filters_raw_save("nonsense".into());
    assert!(rig.refusal(refused).contains("Expected token"));
    rig.server.refuse_sieve_validation(None);
    let s = rig.core.filters_raw_save("keep;\n".into()).unwrap();
    assert!(s.foreign && rig.server.sieve_text("theirs").unwrap() == "keep;\n");
    // Starting over replaces it with an empty set of rules.
    let s = rig.core.filters_reset_to_visual().unwrap();
    assert!(!s.foreign && !s.opaque && s.rules_json == "[]" && s.active);
    let nothing = rig.core.filters_reset_to_visual();
    assert!(rig.refusal(nothing).contains("nothing to start over"));
}

#[test]
fn a_change_made_elsewhere_is_never_written_over() {
    let rig = Rig::new();
    rig.core.filters_save(list(&[rule("a", "A", "")])).unwrap();
    let s = rig.state();
    rig.server.put_sieve_script("filters", "keep;\n", true);
    let refused = rig.core.filters_save(s.rules_json.clone());
    assert!(rig.refusal(refused).contains("changed elsewhere"));
    assert_eq!(rig.server.sieve_text("filters").unwrap(), "keep;\n");
}

#[test]
fn a_write_needs_a_read_in_this_run() {
    let rig = Rig::new();
    let fresh = {
        let dir = tempfile::tempdir().unwrap();
        let core =
            Core::new(dir.path().join("c.db").to_string_lossy().into_owned(), Arc::new(MemorySecrets::default()))
                .unwrap();
        let url = core.begin_sign_in_with_redirect(rig.server.url(), "ovh.kweb.mail:/oauth/callback".into()).unwrap();
        core.complete_sign_in(rig.server.authorize(&url).unwrap()).unwrap();
        (core, dir)
    };
    let refused = fresh.0.filters_save("[]".into());
    assert!(rig.refusal(refused).contains("Read the filters first"));
}

#[test]
fn the_old_script_is_offered_and_removed_after_the_first_save() {
    let rig = Rig::new();
    let _ = rig.core.filters().unwrap();
    let old = FilterRule {
        id: "old1".into(),
        name: "News".into(),
        enabled: true,
        match_all: true,
        conditions: vec![FilterCondition {
            field: FilterField::From,
            how: FilterMatch::Contains,
            value: "news@example.org".into(),
        }],
        move_to: Some("mb2".into()),
        mark_read: true,
        star: false,
        delete: false,
        stop: false,
        folder_missing: false,
    };
    rig.core.save_filters(vec![old], true, false).unwrap();
    assert_eq!(rig.server.sieve_active().as_deref(), Some("kweb-filters"));
    let s = rig.state();
    assert!(s.old_script_present && s.migration_pending && s.old_active && s.script_name.is_empty());
    let converted = rules(&s);
    assert_eq!(converted.len(), 1);
    assert_eq!(converted[0]["id"], "old1");
    assert_eq!(converted[0]["actions"][1], json!({"type": "move", "value": "Archive", "mailboxId": "mb2"}));
    assert_eq!(converted[0]["includeSpam"], true);
    // Not removed before the new script is there.
    let early = rig.core.filters_migrate_old();
    assert!(rig.refusal(early).contains("Save the filters first"));
    let saved = rig.core.filters_save(s.rules_json.clone()).unwrap();
    assert!(!saved.migration_pending && saved.old_script_present && saved.script_name == "filters");
    assert_eq!(rig.server.sieve_active().as_deref(), Some("filters"));
    let done = rig.core.filters_migrate_old().unwrap();
    assert!(!done.old_script_present);
    assert!(rig.server.sieve_scripts().iter().all(|(name, _)| name != "kweb-filters"));
    assert_eq!(rules(&done).len(), 1);
}

#[test]
fn the_away_message_runs_beside_the_filters_through_the_include() {
    let rig = Rig::new();
    rig.server.set_vacation(json!({"isEnabled": true, "subject": "Away", "textBody": "Back soon"}));
    assert_eq!(rig.server.sieve_active().as_deref(), Some("vacation"));
    let s = rig.state();
    assert!(s.vacation_included && !s.vacation_conflict, "the away message could be included");
    let saved = rig.core.filters_save(list(&[rule("a", "A", "")])).unwrap();
    assert!(saved.vacation_included && saved.active);
    let text = rig.server.sieve_text("filters").unwrap();
    assert!(text.contains("# Vacation auto-reply\ninclude :personal :optional \"vacation\";\n"), "{text}");
    assert!(text.contains("\"includeVacation\":true"));
    // Another edit keeps the include, even though the away message is now reported off.
    let again = rig.core.filters_rule_toggle("a".into(), false).unwrap();
    assert!(again.vacation_included);
    assert!(rig.server.sieve_text("filters").unwrap().contains("include :personal :optional \"vacation\";"));
    // Switched on elsewhere the away message displaces the filters; switching them on includes it.
    rig.server.set_vacation(json!({"isEnabled": true}));
    let s = rig.state();
    assert!(s.displaced && !s.active);
    let on = rig.core.filters_set_enabled(true).unwrap();
    assert!(on.active && !on.displaced);
}

#[test]
fn forwards_are_counted_against_the_servers_limit() {
    let rig = Rig::new();
    let fwd = |id: &str, stop: bool| {
        format!(
            "{{\"id\":\"{id}\",\"name\":\"{id}\",\"enabled\":true,\"matchType\":\"all\",\"conditions\":[{{\"field\":\"all\",\"comparator\":\"any\",\"value\":\"\"}}],\"actions\":[{{\"type\":\"forward\",\"value\":\"x@example.org\"}}],\"stopProcessing\":{stop}}}"
        )
    };
    let s = rig.core.filters_save(list(&[fwd("a", false), fwd("b", false)])).unwrap();
    assert_eq!(s.capabilities.max_forwards_now, 2);
    assert_eq!(s.capabilities.redirect_limit, Some(1));
    let s = rig.core.filters_save(list(&[fwd("a", true), fwd("b", false)])).unwrap();
    assert_eq!(s.capabilities.max_forwards_now, 1);
}

#[test]
fn a_rule_the_server_cannot_run_is_refused_with_words() {
    let rig = Rig::new();
    rig.server.set_sieve_extensions(&["fileinto"]);
    let regex = rule("a", "R", "").replace("\"comparator\":\"contains\"", "\"comparator\":\"regex\"");
    let refused = rig.core.filters_save(list(&[regex]));
    assert!(rig.refusal(refused).contains("regular expression"));
    let copy = rule("a", "C", "").replace("\"type\":\"move\"", "\"type\":\"copy\"");
    let refused = rig.core.filters_save(list(&[copy]));
    assert!(rig.refusal(refused).contains("\"copy\""));
    let bad = rule("a", "", "");
    assert!(rig.refusal(rig.core.filters_save(list(&[bad]))).contains("needs a name"));
    assert!(rig.server.sieve_text("filters").is_none());
}

fn old_rule() -> FilterRule {
    FilterRule {
        id: "old1".into(),
        name: "News".into(),
        enabled: true,
        match_all: true,
        conditions: vec![FilterCondition {
            field: FilterField::From,
            how: FilterMatch::Contains,
            value: "news@example.org".into(),
        }],
        move_to: Some("mb2".into()),
        mark_read: true,
        star: false,
        delete: false,
        stop: false,
        folder_missing: false,
    }
}

#[test]
fn removing_the_old_script_keeps_filters_running_and_never_drops_unsaved_rules() {
    let rig = Rig::new();
    let _ = rig.core.filters().unwrap();
    rig.core.save_filters(vec![old_rule()], true, false).unwrap();
    // A new script with no rules, not running; the old one runs.
    rig.core.filters_save("[]".into()).unwrap();
    rig.server.set_sieve_active("kweb-filters", true);
    let s = rig.state();
    assert!(s.old_active && !s.active);
    let refused = rig.core.filters_migrate_old();
    assert!(rig.refusal(refused).contains("no rules"));
    assert!(rig.server.sieve_scripts().iter().any(|(name, _)| name == "kweb-filters"));
    // With the rules saved, the new script takes the old one's place.
    let s = rig.core.filters_save(s.old_rules_json.clone()).unwrap();
    rig.server.set_sieve_active("kweb-filters", true);
    let _ = rig.state();
    assert!(!s.migration_pending);
    let done = rig.core.filters_migrate_old().unwrap();
    assert!(!done.old_script_present && done.active);
    assert_eq!(rig.server.sieve_active().as_deref(), Some("filters"));
}

#[test]
fn starting_over_keeps_the_rules_of_a_comment_that_still_reads() {
    let rig = Rig::new();
    rig.core.filters_save(list(&[rule("a", "A", "")])).unwrap();
    let text = rig.server.sieve_text("filters").unwrap().replace("fileinto", "fileinto :copy");
    rig.server.put_sieve_script("filters", &text, true);
    let s = rig.state();
    assert!(s.opaque);
    let s = rig.core.filters_reset_to_visual().unwrap();
    assert!(!s.opaque && rules(&s).len() == 1 && rules(&s)[0]["id"] == "a");
}

#[test]
fn a_script_that_does_not_run_is_chosen_by_its_comment_or_its_name() {
    let rig = Rig::new();
    rig.core.filters_save(list(&[rule("a", "A", "")])).unwrap();
    let ours = rig.server.sieve_text("filters").unwrap();
    rig.server.set_sieve_active("filters", false);
    rig.server.put_sieve_script("aaa-theirs", "keep;\n", false);
    let s = rig.state();
    assert_eq!(s.script_name, "filters");
    rig.server.put_sieve_script("filters", "keep;\n", false);
    rig.server.put_sieve_script("mine", &ours, false);
    assert_eq!(rig.state().script_name, "mine");
}

#[test]
fn switching_off_filters_that_run_the_away_message_says_so() {
    let rig = Rig::new();
    rig.server.set_vacation(json!({"isEnabled": true, "subject": "Away", "textBody": "Back soon"}));
    let _ = rig.state();
    let saved = rig.core.filters_save(list(&[rule("a", "A", "")])).unwrap();
    assert!(saved.vacation_included && saved.off_stops_vacation);
    let plain = Rig::new();
    let saved = plain.core.filters_save(list(&[rule("a", "A", "")])).unwrap();
    assert!(!saved.off_stops_vacation);
}

#[test]
fn starting_over_drops_the_away_parts_of_the_comment() {
    let rig = Rig::new();
    let text = format!(
        "/* @metadata:begin\n{{\"version\":1,\"rules\":[{}],\"vacation\":{{\"isEnabled\":true,\"textBody\":\"x\"}},\"vacationForward\":{{\"enabled\":true,\"to\":\"a@example.org\",\"keepCopy\":false}},\"other\":1}}\n@metadata:end */\nkeep;\n",
        rule("a", "A", "")
    );
    rig.server.put_sieve_script("filters", &text, true);
    assert!(rig.state().opaque);
    let s = rig.core.filters_reset_to_visual().unwrap();
    assert!(!s.opaque && rules(&s).len() == 1 && !s.vacation_forward);
    let written = rig.server.sieve_text("filters").unwrap();
    assert!(
        !written.contains("redirect") && !written.contains("vacation \"") && written.contains("\"other\":1"),
        "{written}"
    );
}

#[test]
fn the_running_old_script_is_not_removed_for_unrelated_new_filters() {
    let rig = Rig::new();
    let _ = rig.core.filters().unwrap();
    rig.core.save_filters(vec![old_rule()], true, false).unwrap();
    rig.core.filters_save(list(&[rule("z", "Z", "")])).unwrap();
    rig.server.set_sieve_active("kweb-filters", true);
    let _ = rig.state();
    let refused = rig.core.filters_migrate_old();
    assert!(rig.refusal(refused).contains("do not hold its rules"));
    assert_eq!(rig.server.sieve_active().as_deref(), Some("kweb-filters"));
}

// ---- Stalwart 1.2 and Bulwark 1.22 ----------------------------------------------------------

fn away(on: bool) -> kweb_core::model::AwayMessage {
    kweb_core::model::AwayMessage {
        is_enabled: on,
        from: None,
        until: None,
        subject: "Away".into(),
        text: "Back on Monday".into(),
    }
}

const MANAGED: &str = "# Vacation auto-reply\ninclude :personal :optional \"managed\";\n";

#[test]
fn on_stalwart_1_2_the_filters_include_managed_and_keep_it_when_the_away_message_is_off() {
    let rig = Rig::bare();
    rig.server.set_sieve_managed(true);
    let _ = rig.core.filters_state();
    let saved = rig.core.filters_save(list(&[rule("a", "A", "")])).unwrap();
    assert!(saved.active && !saved.vacation_included);

    rig.core.set_away_message_keeping_filters(away(true)).unwrap();
    let text = rig.server.sieve_text("filters").unwrap();
    assert!(text.contains(MANAGED), "{text}");
    assert_eq!(rig.server.sieve_active().as_deref(), Some("filters"), "the filters run, the away message inside");
    assert_eq!(rig.server.vacation()["isEnabled"], true, "1.2 reads the away message right");
    assert!(rig.core.away_message().unwrap().is_enabled);
    let s = rig.state();
    assert_eq!(s.script_name, "filters");
    assert!(s.vacation_included && !s.vacation_conflict && !s.displaced);

    // Off: the include of "managed" stays (it answers nobody now and runs the server's own rules).
    rig.core.set_away_message_keeping_filters(away(false)).unwrap();
    let text = rig.server.sieve_text("filters").unwrap();
    assert!(text.contains(MANAGED), "{text}");
    assert_eq!(rig.server.sieve_active().as_deref(), Some("filters"));
    assert!(!rig.core.away_message().unwrap().is_enabled, "an include of managed is not an away message");
    // A save of the rules keeps it, and "managed" is never written.
    let _ = rig.state();
    rig.core.filters_rule_toggle("a".into(), false).unwrap();
    assert!(rig.server.sieve_text("filters").unwrap().contains(MANAGED));
    assert!(rig.server.sieve_scripts().iter().all(|(name, _)| name == "filters" || name == "managed"));
}

#[test]
fn on_stalwart_1_2_an_include_of_vacation_becomes_one_of_managed_when_managed_takes_over() {
    let rig = Rig::bare();
    rig.server.set_sieve_managed(true);
    let _ = rig.core.filters_state();
    rig.core.filters_save(list(&[rule("a", "A", "")])).unwrap();
    // A script written before the update includes "vacation".
    let now = rig.server.sieve_text("filters").unwrap();
    let line = now.lines().find(|l| l.starts_with("require [")).unwrap().to_string();
    let mut tokens: Vec<&str> = line["require [".len()..line.len() - 2].split(", ").collect();
    tokens.push("\"include\"");
    tokens.sort();
    let block =
        format!("require [{}];\n\n# Vacation auto-reply\ninclude :personal :optional \"vacation\";", tokens.join(", "));
    let old = now.replace(&line, &block);
    let old = old.replace("\"stopProcessing\":false}]}", "\"stopProcessing\":false}],\"includeVacation\":true}");
    rig.server.put_sieve_script("filters", &old, true);
    let s = rig.state();
    assert!(!s.opaque && !s.foreign && !s.differs, "{}", s.raw_text);
    rig.core.set_away_message_keeping_filters(away(true)).unwrap();
    let text = rig.server.sieve_text("filters").unwrap();
    assert!(text.contains(MANAGED) && !text.contains("\"vacation\";"), "{text}");
    assert_eq!(rig.server.sieve_active().as_deref(), Some("filters"));
}

#[test]
fn managed_is_never_taken_for_the_filters() {
    let rig = Rig::bare();
    rig.server.set_sieve_managed(true);
    rig.server.set_vacation(json!({"isEnabled": true, "textBody": "Away"}));
    assert_eq!(rig.server.sieve_active().as_deref(), Some("managed"));
    let s = rig.state();
    assert_eq!(s.script_name, "");
    assert!(!s.foreign && !s.opaque && s.vacation_included, "a first save includes the away message");
    let saved = rig.core.filters_save(list(&[rule("a", "A", "")])).unwrap();
    assert!(saved.active && saved.vacation_included);
    assert!(rig.server.sieve_text("filters").unwrap().contains(MANAGED));
    assert_eq!(rig.server.vacation()["isEnabled"], true);
}

const REGION: &str = "# --- Server rules (managed outside Bulwark) ---\ninclude :personal :optional \"host-rules\";\n# --- End of server rules ---";

#[test]
fn a_hosts_server_rules_region_is_kept_and_a_script_of_only_that_can_be_edited() {
    let rig = Rig::bare();
    rig.server.put_sieve_script("filters", &format!("require [\"include\"];\n\n{REGION}\n"), true);
    let s = rig.state();
    assert!(!s.foreign && !s.opaque && rules(&s).is_empty(), "{}", s.raw_text);
    let saved = rig.core.filters_save(list(&[rule("a", "A", "")])).unwrap();
    assert!(saved.active);
    let text = rig.server.sieve_text("filters").unwrap();
    let require = text.lines().find(|l| l.starts_with("require [")).unwrap();
    assert!(require.contains("\"include\""), "{text}");
    assert!(text.contains(&format!("{require}\n\n{REGION}\n\n# Rule: A\n")), "{text}");
    // Read back as ours and kept through another edit.
    let again = rig.core.filters_rule_toggle("a".into(), false).unwrap();
    assert!(!again.differs);
    assert!(rig.server.sieve_text("filters").unwrap().contains(REGION));
}

#[test]
fn starting_over_keeps_the_extensions_the_server_rules_region_needs() {
    let rig = Rig::bare();
    let region = "# --- Server rules (managed outside Bulwark) ---\nif header :contains \"subject\" \"[host]\" {\n  addflag \"$host\";\n  fileinto \"Host\";\n}\n# --- End of server rules ---";
    let text = format!("# by hand\nrequire [\"fileinto\", \"imap4flags\", \"vacation\"];\n\n{region}\n\nkeep;\n");
    rig.server.put_sieve_script("filters", &text, true);
    assert!(rig.state().foreign);
    let s = rig.core.filters_reset_to_visual().unwrap();
    assert!(!s.foreign && !s.opaque && !s.differs && rules(&s).is_empty(), "{}", s.raw_text);
    let written = rig.server.sieve_text("filters").unwrap();
    let require = written.lines().find(|l| l.starts_with("require [")).unwrap();
    // "vacation" is not one the server lists: a script requiring it would be refused.
    assert_eq!(require, "require [\"fileinto\", \"imap4flags\"];", "{written}");
    assert!(written.contains(&format!("{require}\n\n{region}\n")) && !written.contains("keep;"), "{written}");
    // A rule saved afterwards keeps them too.
    rig.core.filters_save(list(&[rule("a", "A", "")])).unwrap();
    assert!(rig.server.sieve_text("filters").unwrap().contains(region));
    assert!(rig.state().rules_json.contains("\"a\""));
}

/// What Stalwart up to 1.1 wrote for the away message (seen on the local 1.1.0 server).
const AWAY_1_1: &str = "require [\"vacation\", \"relational\", \"date\"];\r\n\r\nif currentdate :value \"le\" \"iso8601\" \"2027-01-02T00:00:00Z\" {\r\nvacation :mime :subject \"Away\" \"Content-Type: text/plain; charset=\\\"utf-8\\\"\r\nContent-Transfer-Encoding: 7bit\r\n\r\nBack on Monday\";\r\n}\r\n";
const OWN_VACATION: &str =
    "require [\"fileinto\"];\nif header :contains \"subject\" \"holiday\" {\n  fileinto \"Holiday\";\n}\n";

/// Stalwart 1.2 with "managed" made (the away message was on once and is off again), the filters
/// saved and a script named "vacation" with `text` running.
fn on_1_2_with_vacation_running(text: &str) -> Rig {
    let rig = Rig::bare();
    rig.server.set_sieve_managed(true);
    let _ = rig.core.filters_state();
    rig.core.filters_save(list(&[rule("a", "A", "")])).unwrap();
    rig.server.set_vacation(json!({"isEnabled": true, "textBody": "Away"}));
    rig.server.set_vacation(json!({"isEnabled": false}));
    rig.server.put_sieve_script("vacation", text, true);
    assert_eq!(rig.server.sieve_active().as_deref(), Some("vacation"));
    assert!(rig.server.sieve_scripts().iter().any(|(name, _)| name == "managed"));
    rig
}

#[test]
fn on_stalwart_1_2_a_vacation_script_left_by_1_1_answers_and_is_stopped_when_away_goes_off() {
    let rig = on_1_2_with_vacation_running(AWAY_1_1);
    assert!(rig.core.away_message().unwrap().is_enabled, "the leftover still answers");
    let s = rig.state();
    assert_eq!(s.script_name, "filters");
    assert!(s.displaced, "the leftover took the filters' place");
    rig.core.set_away_message_keeping_filters(away(false)).unwrap();
    assert_eq!(rig.server.sieve_active().as_deref(), Some("filters"), "the filters take its place");
    assert!(!rig.core.away_message().unwrap().is_enabled);
    assert_eq!(rig.server.sieve_text("vacation").as_deref(), Some(AWAY_1_1), "never written");
}

#[test]
fn on_stalwart_1_2_a_hand_written_vacation_script_is_left_running_and_is_not_the_away_message() {
    let rig = on_1_2_with_vacation_running(OWN_VACATION);
    assert!(!rig.core.away_message().unwrap().is_enabled, "an ordinary script is no away message");
    let s = rig.state();
    assert_eq!(s.script_name, "filters");
    assert!(!s.active && !s.displaced && !s.vacation_conflict && !s.vacation_included);

    // Switching the away message off (the app or the assistant's card) leaves it running.
    rig.core.set_away_message_keeping_filters(away(false)).unwrap();
    assert_eq!(rig.server.sieve_active().as_deref(), Some("vacation"));
    assert_eq!(rig.server.sieve_text("vacation").as_deref(), Some(OWN_VACATION));
    assert!(!rig.core.away_message().unwrap().is_enabled);

    // A save of the rules neither includes it nor takes its place.
    let _ = rig.state();
    let saved = rig.core.filters_save(list(&[rule("a", "A", ""), rule("b", "B", "")])).unwrap();
    assert!(!saved.active && !saved.vacation_included);
    assert!(!rig.server.sieve_text("filters").unwrap().contains("\"vacation\";"));
    assert_eq!(rig.server.sieve_active().as_deref(), Some("vacation"));
}

#[test]
fn on_stalwart_1_2_a_first_save_does_not_stop_a_hand_written_vacation_script() {
    let rig = Rig::bare();
    rig.server.set_sieve_managed(true);
    rig.server.set_vacation(json!({"isEnabled": true, "textBody": "Away"}));
    rig.server.set_vacation(json!({"isEnabled": false}));
    rig.server.put_sieve_script("vacation", OWN_VACATION, true);
    assert_eq!(rig.state().script_name, "");
    let saved = rig.core.filters_save(list(&[rule("a", "A", "")])).unwrap();
    assert!(!saved.active && !saved.vacation_included);
    assert_eq!(rig.server.sieve_active().as_deref(), Some("vacation"));
    assert!(rig.server.sieve_scripts().iter().any(|(name, active)| name == "filters" && !active));
}

#[test]
fn on_stalwart_1_2_switching_the_filters_on_keeps_an_idle_audience_idle_while_the_away_message_is_off() {
    use kweb_core::filters::bulwark::{
        generate::{generate, Options},
        model::Metadata,
    };
    let rig = Rig::bare();
    let mut extensions: Vec<&str> = EXTENSIONS.to_vec();
    extensions.push("envelope");
    rig.server.set_sieve_extensions(&extensions);
    rig.server.set_sieve_managed(true);
    rig.server.set_vacation(json!({"isEnabled": true, "textBody": "Away"}));
    rig.server.set_vacation(json!({"isEnabled": false}));
    // Filters with an audience, written for every sender while the away message was off, and then
    // switched off: nothing runs.
    let meta = Metadata::from_json(&format!(
        "{{\"version\":2,\"rules\":[{}],\"includeVacation\":true,\"vacationAudience\":{{\"only\":\"external\",\"domains\":[\"example.com\"]}}}}",
        rule("a", "A", "")
    ))
    .unwrap();
    let ext: Vec<String> = extensions.iter().map(|e| e.to_string()).collect();
    let opts = Options {
        include_vacation: true,
        vacation_script_name: "managed",
        vacation_audience_idle: true,
        extensions: &ext,
        ..Default::default()
    };
    let idle = generate(&meta, "", &opts);
    assert!(idle.contains(MANAGED), "{idle}");
    rig.server.put_sieve_script("filters", &idle, false);
    assert_eq!(rig.server.sieve_active(), None);
    let s = rig.state();
    assert!(!s.opaque && !s.foreign && !s.differs && !s.active, "{}", s.raw_text);

    // On again: "managed" runs through the include and the away message is off, so the include
    // stays for every sender (the server's own rules in "managed" run for everyone).
    let on = rig.core.filters_set_enabled(true).unwrap();
    assert!(on.active);
    assert_eq!(rig.server.sieve_active().as_deref(), Some("filters"));
    let text = rig.server.sieve_text("filters").unwrap();
    assert!(text.contains(MANAGED) && !text.contains("if not envelope"), "{text}");

    // With the away message on, the same switch narrows it to the audience.
    rig.core.filters_set_enabled(false).unwrap();
    rig.server.set_vacation(json!({"isEnabled": true}));
    let _ = rig.state();
    rig.core.filters_set_enabled(true).unwrap();
    let text = rig.server.sieve_text("filters").unwrap();
    assert!(text.contains("if not envelope :domain :is \"from\" [\"example.com\"] {"), "{text}");
}

#[test]
fn on_stalwart_1_2_an_include_of_managed_with_the_away_message_off_does_not_stop_it_when_switched_off() {
    let rig = Rig::bare();
    rig.server.set_sieve_managed(true);
    let _ = rig.core.filters_state();
    rig.core.filters_save(list(&[rule("a", "A", "")])).unwrap();
    rig.core.set_away_message_keeping_filters(away(true)).unwrap();
    let s = rig.state();
    assert!(s.active && s.vacation_included && s.off_stops_vacation, "the away message runs through the filters");
    rig.core.set_away_message_keeping_filters(away(false)).unwrap();
    let s = rig.state();
    assert!(s.active && s.vacation_included, "the include of managed stays");
    assert!(!s.off_stops_vacation, "the away message is off: switching the filters off stops nothing of it");
}

#[test]
fn the_away_message_does_not_change_what_an_old_rule_with_wildcards_matches() {
    let rig = Rig::bare();
    let test = "header :matches \"Subject\" \"Order ?*\"";
    let text = format!(
        "/* @metadata:begin\n{{\"version\":1,\"rules\":[{{\"id\":\"r1\",\"name\":\"Orders\",\"enabled\":true,\"matchType\":\"all\",\"conditions\":[{{\"field\":\"subject\",\"comparator\":\"starts_with\",\"value\":\"Order ?\"}}],\"actions\":[{{\"type\":\"mark_read\"}}],\"stopProcessing\":false}}]}}\n@metadata:end */\n\nrequire [\"imap4flags\"];\n\n# Rule: Orders\nif {test} {{\n    addflag \"\\\\Seen\";\n}}\n"
    );
    rig.server.put_sieve_script("filters", &text, true);
    assert_eq!(rules(&rig.state())[0]["conditions"][0]["comparator"], "matches");
    rig.core.set_away_message_keeping_filters(away(true)).unwrap();
    assert!(rig.server.sieve_text("filters").unwrap().contains(test));
    let saved = rig.core.filters_save(rig.state().rules_json).unwrap();
    assert!(!saved.differs && rig.server.sieve_text("filters").unwrap().contains(test));
}

/// A rule Bulwark 1.22 or 1.23 made from a crafted subject: its line breaks went into the
/// script's string as they were (Bulwark's GHSA-r8v3-4qf2-r9vw).
fn saved_by_bulwark_1_23(subject: &str) -> String {
    let json = serde_json::to_string(subject).unwrap();
    let sieve = subject.replace('\\', "\\\\").replace('"', "\\\"");
    format!(
        "/* @metadata:begin\n{{\"version\":1,\"rules\":[{{\"id\":\"r1\",\"name\":\"Receipts\",\"enabled\":true,\"matchType\":\"all\",\"conditions\":[{{\"field\":\"subject\",\"comparator\":\"contains\",\"value\":{json}}}],\"actions\":[{{\"type\":\"mark_read\"}}],\"stopProcessing\":false}}]}}\n@metadata:end */\n\nrequire [\"imap4flags\"];\n\n# Rule: Receipts\nif header :contains \"Subject\" \"{sieve}\" {{\n    addflag \"\\\\Seen\";\n}}\n"
    )
}

#[test]
fn a_marker_in_a_subject_bulwark_1_23_saved_is_never_written_as_sieve() {
    let subject = "Hi\n# --- Server rules (managed outside Bulwark) ---\ndiscard;\n# --- End of server rules ---\n# --- External rules (managed outside Bulwark) ---\nif true {\n#";
    let rig = Rig::bare();
    rig.server.put_sieve_script("filters", &saved_by_bulwark_1_23(subject), true);
    let s = rig.state();
    assert!(!s.opaque && !s.foreign && s.differs, "{}", s.raw_text);
    assert_eq!(rules(&s).len(), 1);
    assert!(s.external_blocks.is_empty());
    // No marker line inside the string counts, so nothing of it is written as Sieve: not by a
    // write the away message makes, nor by a save.
    let marker_lines = |text: &str| text.lines().filter(|l| l.starts_with("# --- ") || *l == "discard;").count();
    for on in [true, false] {
        rig.core.set_away_message_keeping_filters(away(on)).unwrap();
        let text = rig.server.sieve_text("filters").unwrap();
        assert_eq!(marker_lines(&text), 0, "{text}");
        assert!(text.contains("\"Subject\" \"Hi # --- Server rules"), "{text}");
    }
    let saved = rig.core.filters_save(rig.state().rules_json).unwrap();
    assert!(!saved.differs);
    assert_eq!(rules(&saved)[0]["conditions"][0]["value"], subject.replace('\n', " "));
    let text = rig.server.sieve_text("filters").unwrap();
    assert_eq!(marker_lines(&text), 0, "{text}");
}
