//! The chat's changes beyond mail and new calendar entries (owner, 2026-12-06): a filter rule
//! added, changed or switched on or off, the away message set or ended, a new label and a new
//! folder. Each is a card that shows exactly the change and is done only by `ai_apply` on the
//! user's tap: none is named in [`super::changes::automatic`], and a sparkle batch refuses them.
//!
//! A rule the chat suggests never forwards, redirects, rejects, discards or deletes mail (and
//! never moves it into Trash, Junk or Drafts), and a rule that does is never changed or switched
//! by the chat. The filters are written through the editor's own path (`filters::bulwark`), which
//! reads in the same run and never writes a script it cannot read as rules.
//!
//! No network code, no `Store` and no `Core` in this file.

use chrono::{NaiveDate, NaiveDateTime, NaiveTime};
use serde_json::Value;

use super::{
    changes::{Applied, Undo, Writer},
    prompts,
    tools::{bool_arg, id_arg, optional_id, text_arg, zone_of, Env, Look, NO_FOLDER},
};
use crate::{
    filters::bulwark::{
        check::{check_rules, MAX_RULES},
        json::J,
        model::{s, Rule},
        store::{rules_from_json, rules_to_json, Kind, View},
    },
    folders,
    jmap::local_unix,
    labels,
    model::{AiApplied, AiChange, AwayMessage, Mailbox},
    Error, Result,
};

/// The filters as the chat sees them.
#[derive(Debug, Clone, PartialEq)]
pub struct FilterRules {
    pub rules: Vec<Rule>,
    /// Why the chat cannot change them now (a sentence for the model), when it cannot.
    pub blocked: Option<&'static str>,
}

/// What a filter write did: the rules before, and after as read back (None: written, but the
/// read after it failed, so nothing can be taken back safely).
pub struct FiltersDone {
    pub before: Vec<Rule>,
    pub after: Option<Vec<Rule>>,
}

/// The only actions a rule of the chat may have: none of them sends, forwards or deletes.
const SAFE_ACTIONS: [&str; 7] = ["move", "copy", "mark_read", "star", "add_label", "keep", "stop"];
const MOST_CONDITIONS: usize = 20;
const MOST_ACTIONS: usize = 10;
const VALUE_CHARS: usize = 500;
const SUBJECT_CHARS: usize = 200;
const AWAY_TEXT_CHARS: usize = 4_000;
const LOCAL_FORMAT: &str = "%Y-%m-%dT%H:%M:%S";

const NOT_SAFE: &str = "the assistant cannot make a filter rule that forwards, redirects, rejects, discards or \
     deletes mail; only move, copy, mark_read, star, add_label, keep and stop";
const NOT_SAFE_NOW: &str = "that rule forwards, rejects, discards or deletes mail (or moves it to Trash or Junk), so \
     the assistant cannot change it or switch it; the user can, in Settings > Filters";
const NO_RULE: &str = "there is no such filter rule; use an id from list_filters";
const CHANGED: &str = "the filters changed since this was suggested";
const CHANGED_SINCE: &str = "the filters changed since; change them in Settings > Filters";
const BLOCKED_OPAQUE: &str = "the filters were written by another program in a way the app cannot read as rules, so \
     the assistant cannot change them";
const BLOCKED_MIGRATION: &str = "the filters still have to be brought over from the app's old filters in Settings > \
     Filters first";
const BLOCKED_VACATION: &str = "the away message is on and cannot run beside the filters on this server, so the \
     assistant does not change the filters now";
const NO_FILTERS: &str = "this server has no mail filters";
const BAD_DATE: &str = "a date must be a local date such as 2026-12-20 or a date and time such as 2026-12-20T09:00:00";
const ALREADY_OFF: &str = "the away message is already off";
const LABEL_TAKEN: &str = "there is a label with that name already; use list_labels";
const MOVE_KEPT_OUT: &str = "a filter rule of the assistant cannot put mail into Trash, Junk or Drafts";

fn refuse<T>(sentence: &str) -> Result<T> {
    Err(Error::invalid(sentence))
}

/// The filters of a view as the chat may change them, with why not when it may not.
pub fn filter_rules(view: &View) -> FilterRules {
    let blocked = if view.kind == Kind::Opaque || view.kind == Kind::Foreign {
        Some(BLOCKED_OPAQUE)
    } else if view.migration_pending {
        Some(BLOCKED_MIGRATION)
    } else if view.vacation_conflict {
        Some(BLOCKED_VACATION)
    } else {
        None
    };
    FilterRules { rules: view.rules.clone(), blocked }
}

/// The sentence for a server that has no filters.
pub fn no_filters() -> Error {
    Error::invalid(NO_FILTERS)
}

fn role(folder: &Mailbox) -> Option<String> {
    folder.role.as_deref().map(|r| r.trim().to_ascii_lowercase())
}

fn kept_out(folder: &Mailbox) -> bool {
    matches!(role(folder).as_deref(), Some("trash" | "junk" | "drafts"))
}

/// The names from the top joined by "/", as the script names a folder.
fn path_of(folders: &[Mailbox], id: &str) -> Option<String> {
    let mut names = Vec::new();
    let mut at = folders.iter().find(|f| f.id == id)?;
    for _ in 0..32 {
        names.push(at.name.clone());
        match at.parent_id.as_deref().and_then(|p| folders.iter().find(|f| f.id == p)) {
            Some(parent) => at = parent,
            None => break,
        }
    }
    names.reverse();
    Some(names.join("/"))
}

/// Whether a rule only does what a rule of the chat may do: no forward, reject, discard or an
/// action the app does not know, and no move or copy into Trash, Junk or Drafts.
pub fn is_safe(rule: &Rule, folders: &[Mailbox]) -> bool {
    rule.actions.iter().all(|a| {
        let kind = s(a, "type").unwrap_or("");
        if !SAFE_ACTIONS.contains(&kind) {
            return false;
        }
        if kind != "move" && kind != "copy" {
            return true;
        }
        let by_id = s(a, "mailboxId").and_then(|id| folders.iter().find(|f| f.id == id));
        let path = s(a, "value").unwrap_or("").trim();
        let by_path = folders.iter().find(|f| path_of(folders, &f.id).is_some_and(|p| p.eq_ignore_ascii_case(path)));
        let inbox_named = path.eq_ignore_ascii_case("inbox");
        !by_id.is_some_and(kept_out)
            && !by_path.is_some_and(kept_out)
            && (inbox_named || !["trash", "junk", "spam", "drafts"].iter().any(|n| path.eq_ignore_ascii_case(n)))
    })
}

fn one_line(args: &Value, key: &str, most: usize) -> Result<String> {
    let text = prompts::flatten(text_arg(args, key)?.unwrap_or("")).trim().to_string();
    if text.chars().count() > most {
        return refuse(&format!("the argument '{key}' is too long"));
    }
    Ok(text)
}

fn pairs(items: &[(&str, J)]) -> J {
    J::Obj(items.iter().map(|(k, v)| (k.to_string(), v.clone())).collect())
}

/// One condition as the editor writes it, keys in its order.
fn condition(item: &Value) -> Result<J> {
    let Some(obj) = item.as_object() else {
        return refuse("each condition is an object with 'field', 'comparator' and 'value'");
    };
    let text = |key: &str| obj.get(key).and_then(Value::as_str).map(|t| t.trim().to_string());
    let field = text("field").unwrap_or_default();
    let comparator =
        text("comparator").unwrap_or_else(|| if field == "all" { "contains".into() } else { String::new() });
    let values: Vec<String> = match obj.get("value") {
        None | Some(Value::Null) => vec![String::new()],
        Some(Value::String(v)) => vec![v.clone()],
        Some(Value::Array(items)) if items.iter().all(Value::is_string) => {
            items.iter().filter_map(Value::as_str).map(str::to_string).collect()
        }
        Some(_) => return refuse("a condition's 'value' is text or a list of texts"),
    };
    if values.iter().any(|v| v.chars().count() > VALUE_CHARS) {
        return refuse("a condition's value is too long");
    }
    let value = match obj.get("value") {
        Some(Value::Array(_)) => J::Arr(values.iter().map(J::str).collect()),
        _ => J::str(&values[0]),
    };
    let mut out = vec![("field", J::str(&field)), ("comparator", J::str(&comparator)), ("value", value)];
    if field == "header" {
        out.push(("headerName", J::str(text("header_name").unwrap_or_default())));
    }
    Ok(pairs(&out))
}

/// One action as the editor writes it; only the kinds of [`SAFE_ACTIONS`].
fn action(item: &Value, folders: &[Mailbox]) -> Result<J> {
    let Some(obj) = item.as_object() else {
        return refuse("each action is an object with 'type'");
    };
    let kind = obj.get("type").and_then(Value::as_str).unwrap_or("").trim();
    if !SAFE_ACTIONS.contains(&kind) {
        return refuse(NOT_SAFE);
    }
    Ok(match kind {
        "move" | "copy" => {
            let id = id_arg(item, "folder_id")?;
            let folder = folders.iter().find(|f| f.id == id).ok_or_else(|| Error::invalid(NO_FOLDER))?;
            if kept_out(folder) {
                return refuse(MOVE_KEPT_OUT);
            }
            let path = path_of(folders, &id).ok_or_else(|| Error::invalid(NO_FOLDER))?;
            pairs(&[("type", J::str(kind)), ("value", J::str(&path)), ("mailboxId", J::str(&id))])
        }
        "add_label" => {
            let label = text_arg(item, "label")?.unwrap_or("");
            if label.chars().count() > VALUE_CHARS {
                return refuse("the label is too long");
            }
            pairs(&[("type", J::str(kind)), ("value", J::str(label))])
        }
        _ => pairs(&[("type", J::str(kind))]),
    })
}

/// A rule from the arguments of add_filter or change_filter. `old` is the rule a change replaces:
/// its id, switch, period, spam choice and the keys the app does not know stay.
fn rule_from_args(args: &Value, folders: &[Mailbox], old: Option<&Rule>) -> Result<Rule> {
    let name = one_line(args, "name", 200)?;
    if name.is_empty() {
        return refuse("the argument 'name' is missing");
    }
    let match_all = match text_arg(args, "match")?.map(str::trim) {
        None | Some("" | "all") => true,
        Some("any") => false,
        Some(_) => return refuse("the argument 'match' is 'all' or 'any'"),
    };
    let list = |key: &str, most: usize| -> Result<Vec<Value>> {
        match args.get(key) {
            Some(Value::Array(items)) if !items.is_empty() && items.len() <= most => Ok(items.clone()),
            Some(Value::Array(items)) if !items.is_empty() => refuse(&format!("at most {most} items in '{key}'")),
            _ => refuse(&format!("the argument '{key}' must be a list with at least one item")),
        }
    };
    let conditions = list("conditions", MOST_CONDITIONS)?.iter().map(condition).collect::<Result<Vec<_>>>()?;
    let actions = list("actions", MOST_ACTIONS)?.iter().map(|a| action(a, folders)).collect::<Result<Vec<_>>>()?;
    let mut rule = Rule {
        id: old.map_or(String::new(), |o| o.id.clone()),
        name,
        enabled: old.is_none_or(|o| o.enabled),
        match_all,
        conditions,
        actions,
        stop_processing: bool_arg(args, "stop")?.unwrap_or(false),
        include_spam: false,
        active_from: None,
        active_until: None,
        extra: Vec::new(),
    };
    if let Some(old) = old {
        rule.include_spam = old.include_spam;
        rule.active_from = old.active_from.clone();
        rule.active_until = old.active_until.clone();
        rule.extra = old.extra.clone();
    }
    // What the editor would read back from it.
    let rule = Rule::from_j(&rule.to_j()).map_err(|e| Error::invalid(&e))?;
    check_one(&rule, folders)?;
    Ok(rule)
}

/// The checks of the editor (an id is lent for a new rule) and the chat's own.
fn check_one(rule: &Rule, folders: &[Mailbox]) -> Result<()> {
    let mut checked = rule.clone();
    if checked.id.is_empty() {
        checked.id = "new".into();
    }
    check_rules(std::slice::from_ref(&checked), &[]).map_err(|e| Error::invalid(&e))?;
    match is_safe(rule, folders) {
        true => Ok(()),
        false => refuse(NOT_SAFE),
    }
}

fn rule_json(rule: &Rule) -> String {
    rule.to_j().to_json()
}

fn rule_of_json(text: &str) -> Result<Rule> {
    let j = J::parse(text).ok_or_else(|| Error::invalid(CHANGED))?;
    Rule::from_j(&j).map_err(|_| Error::invalid(CHANGED))
}

fn usable(look: &Look<'_>) -> Result<FilterRules> {
    let rules = look.filters()?;
    match rules.blocked {
        Some(why) => refuse(why),
        None => Ok(rules),
    }
}

fn find<'a>(rules: &'a FilterRules, id: &str) -> Result<&'a Rule> {
    rules.rules.iter().find(|r| r.id == id).ok_or_else(|| Error::invalid(NO_RULE))
}

/// `2026-12-20T09:00:00`, `2026-12-20T09:00` or the bare date (its midnight).
fn local_time(text: &str) -> Option<NaiveDateTime> {
    match text.len() {
        19 => NaiveDateTime::parse_from_str(text, LOCAL_FORMAT).ok(),
        16 => NaiveDateTime::parse_from_str(text, "%Y-%m-%dT%H:%M").ok(),
        10 => NaiveDate::parse_from_str(text, "%Y-%m-%d").ok().map(|d| d.and_time(NaiveTime::MIN)),
        _ => None,
    }
}

fn moment(env: &Env<'_>, args: &Value, key: &str, end_of_day: bool) -> Result<Option<i64>> {
    let Some(text) = text_arg(args, key)?.map(str::trim).filter(|t| !t.is_empty()) else { return Ok(None) };
    let at = local_time(text).ok_or_else(|| Error::invalid(BAD_DATE))?;
    // A bare end date means to the end of that day.
    let at = match (end_of_day, text.len()) {
        (true, 10) => at.date().and_hms_opt(23, 59, 59).unwrap_or(at),
        _ => at,
    };
    Ok(Some(local_unix(at, zone_of(env.zone)?)))
}

/// Validates a call of one of the tools of this file and builds its card.
pub(super) fn propose(
    look: &Look<'_>,
    env: &Env<'_>,
    kind: crate::model::AiToolKind,
    args: &Value,
) -> Result<AiChange> {
    use crate::model::AiToolKind as K;
    match kind {
        K::AddFilter => {
            let rules = usable(look)?;
            if rules.rules.len() >= MAX_RULES {
                return refuse("there are too many filter rules already");
            }
            let rule = rule_from_args(args, &look.folders()?, None)?;
            Ok(AiChange::AddFilter { rule_json: rule_json(&rule) })
        }
        K::ChangeFilter => {
            let rules = usable(look)?;
            let old = find(&rules, &id_arg(args, "rule_id")?)?;
            let folders = look.folders()?;
            if !is_safe(old, &folders) {
                return refuse(NOT_SAFE_NOW);
            }
            let rule = rule_from_args(args, &folders, Some(old))?;
            Ok(AiChange::ChangeFilter {
                rule_id: old.id.clone(),
                before_json: rule_json(old),
                rule_json: rule_json(&rule),
            })
        }
        K::ToggleFilter => {
            let rules = usable(look)?;
            let old = find(&rules, &id_arg(args, "rule_id")?)?;
            if !is_safe(old, &look.folders()?) {
                return refuse(NOT_SAFE_NOW);
            }
            let Some(on) = bool_arg(args, "on")? else { return refuse("the argument 'on' is missing") };
            if old.enabled == on {
                return refuse(if on { "that rule is already on" } else { "that rule is already off" });
            }
            Ok(AiChange::ToggleFilter { rule_id: old.id.clone(), rule_json: rule_json(old), on })
        }
        K::SetAway => {
            zone_of(env.zone)?;
            let subject = one_line(args, "subject", SUBJECT_CHARS)?;
            let text = text_arg(args, "text")?.unwrap_or("").trim().to_string();
            if text.is_empty() {
                return refuse("the argument 'text' is missing");
            }
            if text.chars().count() > AWAY_TEXT_CHARS {
                return refuse("the text is too long; write at most 4,000 characters");
            }
            let from = moment(env, args, "from", false)?;
            let until = moment(env, args, "until", true)?;
            if let (Some(from), Some(until)) = (from, until) {
                if until <= from {
                    return refuse("'until' must be after 'from'");
                }
            }
            if until.is_some_and(|u| u <= env.now) {
                return refuse("'until' is in the past");
            }
            Ok(AiChange::SetAway { away: AwayMessage { is_enabled: true, from, until, subject, text } })
        }
        K::EndAway => match look.away()?.is_enabled {
            true => Ok(AiChange::EndAway),
            false => refuse(ALREADY_OFF),
        },
        K::CreateLabel => {
            let name = labels::check_name(text_arg(args, "name")?.unwrap_or(""))?;
            let id = labels::keyword_for(&name);
            let lower = name.to_lowercase();
            if look.labels()?.iter().any(|l| l.id == id || l.name.to_lowercase() == lower) {
                return refuse(LABEL_TAKEN);
            }
            Ok(AiChange::CreateLabel { name })
        }
        K::CreateFolder => {
            let folders = look.folders()?;
            let parent = optional_id(args, "parent_id")?;
            let parent_name = match &parent {
                Some(id) => {
                    let folder = folders.iter().find(|f| &f.id == id).ok_or_else(|| Error::invalid(NO_FOLDER))?;
                    folder.name.clone()
                }
                None => String::new(),
            };
            let name = folders::check_create(&folders, text_arg(args, "name")?.unwrap_or(""), parent.as_deref())?;
            Ok(AiChange::CreateFolder { name, parent_id: parent, parent_name })
        }
        _ => refuse("that tool suggests no change"),
    }
}

/// Whether a change is one of this file's: never automatic, one tap per card.
pub fn is_own(change: &AiChange) -> bool {
    matches!(
        change,
        AiChange::AddFilter { .. }
            | AiChange::ChangeFilter { .. }
            | AiChange::ToggleFilter { .. }
            | AiChange::SetAway { .. }
            | AiChange::EndAway
            | AiChange::CreateLabel { .. }
            | AiChange::CreateFolder { .. }
    )
}

/// The rules as a change of a filter card wants them, from the rules now; None: already so.
fn edited(change: &AiChange, now: &FilterRules, folders: &[Mailbox]) -> Result<Option<Vec<Rule>>> {
    if let Some(why) = now.blocked {
        return refuse(why);
    }
    let mut rules = now.rules.clone();
    match change {
        AiChange::AddFilter { rule_json } => {
            let mut rule = rule_of_json(rule_json)?;
            rule.id = String::new();
            check_one(&rule, folders)?;
            if rules.len() >= MAX_RULES {
                return refuse("there are too many filter rules already");
            }
            rules.push(rule);
        }
        AiChange::ChangeFilter { rule_id, before_json, rule_json: wanted } => {
            let at = rules.iter().position(|r| &r.id == rule_id).ok_or_else(|| Error::invalid(NO_RULE))?;
            if rule_json(&rules[at]) == *wanted {
                return Ok(None);
            }
            if rule_json(&rules[at]) != *before_json || !is_safe(&rules[at], folders) {
                return refuse(CHANGED);
            }
            let rule = rule_of_json(wanted)?;
            if &rule.id != rule_id {
                return refuse(CHANGED);
            }
            check_one(&rule, folders)?;
            rules[at] = rule;
        }
        AiChange::ToggleFilter { rule_id, on, .. } => {
            let at = rules.iter().position(|r| &r.id == rule_id).ok_or_else(|| Error::invalid(NO_RULE))?;
            if rules[at].enabled == *on {
                return Ok(None);
            }
            if !is_safe(&rules[at], folders) {
                return refuse(NOT_SAFE_NOW);
            }
            rules[at].enabled = *on;
        }
        _ => return refuse("that is no change of the filters"),
    }
    Ok(Some(rules))
}

/// Applies a change of this file: reads the state now, checks again, acts once, and keeps what
/// takes it back.
pub(super) fn apply(look: &Look<'_>, writer: &dyn Writer, change: &AiChange) -> Applied {
    let done =
        |undo: Option<Undo>| Applied { result: Ok(AiApplied { can_undo: undo.is_some(), event_id: None }), undo };
    let failed = |e: Error| Applied { result: Err(e), undo: None };
    match change {
        AiChange::AddFilter { .. } | AiChange::ChangeFilter { .. } | AiChange::ToggleFilter { .. } => {
            let folders = match look.folders() {
                Ok(f) => f,
                Err(e) => return failed(e),
            };
            match writer.edit_filters(&|now| edited(change, now, &folders)) {
                Ok(None) => done(None),
                Ok(Some(FiltersDone { before, after: Some(after) })) => {
                    done(Some(Undo::Filters { before: rules_to_json(&before), after: rules_to_json(&after) }))
                }
                Ok(Some(FiltersDone { after: None, .. })) => done(None),
                Err(e) => failed(e),
            }
        }
        AiChange::SetAway { .. } | AiChange::EndAway => {
            let before = match look.away() {
                Ok(a) => a,
                Err(e) => return failed(e),
            };
            let target = match change {
                AiChange::SetAway { away } => away.clone(),
                _ if !before.is_enabled => return done(None),
                _ => AwayMessage { is_enabled: false, ..before.clone() },
            };
            if target == before {
                return done(None);
            }
            match writer.set_away(&target) {
                Ok(()) => done(Some(Undo::Away(before))),
                Err(e) => failed(e),
            }
        }
        AiChange::CreateLabel { name } => match writer.create_label(name) {
            Ok(id) => done(Some(Undo::NewLabel { id })),
            Err(e) => failed(e),
        },
        AiChange::CreateFolder { name, parent_id, .. } => match writer.create_folder(name, parent_id.as_deref()) {
            Ok(id) => done(Some(Undo::NewFolder { id })),
            Err(e) => failed(e),
        },
        _ => failed(Error::invalid("that is no change of this kind")),
    }
}

/// Takes back a filter change: only while the rules are still as the change left them.
pub fn undo_filters(writer: &dyn Writer, before: &str, after: &str) -> Result<()> {
    let restore = rules_from_json(before)?;
    writer
        .edit_filters(&|now| {
            if let Some(why) = now.blocked {
                return refuse(why);
            }
            match rules_to_json(&now.rules) == after {
                true => Ok(Some(restore.clone())),
                false => refuse(CHANGED_SINCE),
            }
        })
        .map(|_| ())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{
        super::{
            changes::{self, Undo},
            chat::{Chat, Origin},
            tools::fake::{Call, Fake},
        },
        *,
    };
    use crate::model::{AiActionMode, AiProposal, AiRisk, AiToolKind as K, Label, MessageHeader};

    const ENV: Env<'static> = Env { zone: "Europe/Istanbul", now: 1_794_000_000, actions: AiActionMode::AskFirst };

    fn suggest(fake: &Fake, kind: K, args: Value) -> AiChange {
        changes::propose(fake, &ENV, kind, &args).expect("a suggestion")
    }

    fn refused(fake: &Fake, kind: K, args: Value) -> String {
        match changes::propose(fake, &ENV, kind, &args) {
            Err(Error::Invalid { msg }) => msg,
            other => panic!("not refused: {other:?}"),
        }
    }

    fn rule(json: &str) -> Rule {
        Rule::from_j(&J::parse(json).unwrap()).unwrap()
    }

    fn with_rules(fake: &Fake, rules: &[&str]) {
        *fake.filters.borrow_mut() =
            Some(FilterRules { rules: rules.iter().map(|r| rule(r)).collect(), blocked: None });
    }

    const SORT: &str = r#"{"id":"a1","name":"Bills","enabled":true,"matchType":"all","conditions":[{"field":"from","comparator":"contains","value":"bank"}],"actions":[{"type":"move","value":"Work","mailboxId":"work"}],"stopProcessing":false}"#;
    const FORWARDS: &str = r#"{"id":"f1","name":"Boss","enabled":false,"matchType":"all","conditions":[{"field":"from","comparator":"contains","value":"boss"}],"actions":[{"type":"forward","value":"x@example.test"}],"stopProcessing":false}"#;
    const TRASHES: &str = r#"{"id":"t1","name":"Ads","enabled":false,"matchType":"all","conditions":[{"field":"subject","comparator":"contains","value":"sale"}],"actions":[{"type":"move","value":"Trash"}],"stopProcessing":false}"#;

    fn add_args(actions: Value) -> Value {
        json!({
            "name": "Newsletters",
            "match": "any",
            "conditions": [{ "field": "from", "comparator": "contains", "value": "news" }],
            "actions": actions,
            "stop": true,
        })
    }

    fn any_mail_star(id: &str) -> Value {
        json!({
            "rule_id": id,
            "name": "x",
            "conditions": [{ "field": "all", "comparator": "contains", "value": "" }],
            "actions": [{ "type": "star" }],
        })
    }

    fn calls(fake: &Fake) -> Vec<Call> {
        fake.calls.borrow().clone()
    }

    fn written(fake: &Fake) -> Vec<Rule> {
        fake.filters.borrow().clone().unwrap().rules
    }

    fn message_of(result: &Result<AiApplied>) -> String {
        match result {
            Err(e) => e.to_string(),
            Ok(_) => panic!("not refused"),
        }
    }

    #[test]
    fn a_new_rule_is_shown_whole_and_written_only_on_apply() {
        let fake = Fake::new();
        with_rules(&fake, &[SORT]);
        let change = suggest(
            &fake,
            K::AddFilter,
            add_args(json!([{ "type": "move", "folder_id": "work" }, { "type": "add_label", "label": "news" }])),
        );
        let AiChange::AddFilter { rule_json } = &change else { panic!("{change:?}") };
        let shown = rule(rule_json);
        assert_eq!(
            (shown.name.as_str(), shown.match_all, shown.stop_processing, shown.enabled),
            ("Newsletters", false, true, true)
        );
        assert_eq!(shown.actions[0], J::parse(r#"{"type":"move","value":"Work","mailboxId":"work"}"#).unwrap());
        assert!(calls(&fake).is_empty(), "a suggestion writes nothing");

        let applied = changes::apply(&fake, &fake, &change);
        assert!(applied.result.as_ref().unwrap().can_undo);
        let rules = written(&fake);
        assert_eq!(rules.len(), 2);
        assert_eq!(rules[1].name, "Newsletters");
        assert!(!rules[1].id.is_empty());

        changes::undo(&fake, &applied.undo.unwrap()).unwrap();
        assert_eq!(written(&fake), vec![rule(SORT)]);
    }

    #[test]
    fn a_rule_that_sends_or_deletes_is_never_suggested() {
        let fake = Fake::new();
        for kind in ["forward", "redirect", "reject", "discard", "delete", "vacation", ""] {
            let said = refused(&fake, K::AddFilter, add_args(json!([{ "type": kind, "value": "x@example.test" }])));
            assert_eq!(said, NOT_SAFE, "{kind}");
        }
        for folder in ["bin", "junk", "dr"] {
            let said = refused(&fake, K::AddFilter, add_args(json!([{ "type": "move", "folder_id": folder }])));
            assert_eq!(said, MOVE_KEPT_OUT, "{folder}");
        }
        let spaced = refused(&fake, K::AddFilter, add_args(json!([{ "type": "add_label", "label": "two words" }])));
        assert!(spaced.contains("space"), "{spaced}");
        assert_eq!(refused(&fake, K::AddFilter, add_args(json!([{ "type": "copy", "folder_id": "nope" }]))), NO_FOLDER);
        assert!(refused(&fake, K::AddFilter, add_args(json!([]))).contains("'actions'"));
        // A card that was changed on its way back is checked again at the tap.
        let forged = AiChange::AddFilter { rule_json: FORWARDS.to_string() };
        assert!(changes::apply(&fake, &fake, &forged).result.is_err());
        assert!(calls(&fake).is_empty());
    }

    #[test]
    fn rules_that_send_or_delete_are_not_changed_or_switched() {
        let fake = Fake::new();
        with_rules(&fake, &[SORT, FORWARDS, TRASHES]);
        for id in ["f1", "t1"] {
            assert_eq!(refused(&fake, K::ToggleFilter, json!({ "rule_id": id, "on": true })), NOT_SAFE_NOW);
            assert_eq!(refused(&fake, K::ChangeFilter, any_mail_star(id)), NOT_SAFE_NOW);
        }
        assert_eq!(refused(&fake, K::ToggleFilter, json!({ "rule_id": "zz", "on": true })), NO_RULE);
        assert_eq!(refused(&fake, K::ToggleFilter, json!({ "rule_id": "a1", "on": true })), "that rule is already on");
        // A forged card for the forwarding rule is refused at the tap too.
        let forged = AiChange::ToggleFilter { rule_id: "f1".into(), rule_json: FORWARDS.into(), on: true };
        assert_eq!(message_of(&changes::apply(&fake, &fake, &forged).result), NOT_SAFE_NOW);
        assert!(calls(&fake).is_empty());
    }

    #[test]
    fn a_switch_and_a_change_are_undone_only_while_the_rules_are_as_left() {
        let fake = Fake::new();
        with_rules(&fake, &[SORT]);
        let off = suggest(&fake, K::ToggleFilter, json!({ "rule_id": "a1", "on": false }));
        let applied = changes::apply(&fake, &fake, &off);
        assert!(!written(&fake)[0].enabled);
        changes::undo(&fake, applied.undo.as_ref().unwrap()).unwrap();
        assert!(written(&fake)[0].enabled);

        let args = json!({
            "rule_id": "a1",
            "name": "Bills and more",
            "conditions": [{ "field": "subject", "comparator": "contains", "value": "invoice" }],
            "actions": [{ "type": "mark_read" }],
        });
        let change = suggest(&fake, K::ChangeFilter, args);
        let applied = changes::apply(&fake, &fake, &change);
        let now = written(&fake);
        assert_eq!((now[0].id.as_str(), now[0].name.as_str()), ("a1", "Bills and more"));
        // Changed elsewhere since: the undo leaves it alone.
        fake.filters.borrow_mut().as_mut().unwrap().rules[0].enabled = false;
        let undone = changes::undo(&fake, applied.undo.as_ref().unwrap());
        assert!(matches!(undone, Err(Error::Invalid { ref msg }) if msg == CHANGED_SINCE), "{undone:?}");
        // And a card whose rule changed since it was suggested is not applied.
        with_rules(&fake, &[SORT]);
        fake.filters.borrow_mut().as_mut().unwrap().rules[0].name = "Renamed".into();
        assert_eq!(message_of(&changes::apply(&fake, &fake, &change).result), CHANGED);
    }

    #[test]
    fn filters_that_the_app_cannot_write_are_left_alone() {
        let fake = Fake::new();
        with_rules(&fake, &[SORT]);
        fake.filters.borrow_mut().as_mut().unwrap().blocked = Some(BLOCKED_OPAQUE);
        assert_eq!(refused(&fake, K::AddFilter, add_args(json!([{ "type": "star" }]))), BLOCKED_OPAQUE);
        assert_eq!(refused(&fake, K::ToggleFilter, json!({ "rule_id": "a1", "on": false })), BLOCKED_OPAQUE);
        *fake.filters.borrow_mut() = None;
        assert_eq!(
            refused(&fake, K::AddFilter, add_args(json!([{ "type": "star" }]))),
            "the filters could not be read"
        );
        assert!(calls(&fake).is_empty());
    }

    #[test]
    fn the_away_message_is_set_and_ended_and_put_back() {
        let fake = Fake::new();
        let change = suggest(
            &fake,
            K::SetAway,
            json!({ "subject": "Away", "text": "Back on Monday.", "from": "2026-12-20", "until": "2026-12-27" }),
        );
        let AiChange::SetAway { away } = &change else { panic!("{change:?}") };
        assert!(away.is_enabled);
        // Istanbul is three hours ahead of UTC; a bare end date runs to the end of its day.
        assert_eq!(away.from, Some(1_797_714_000));
        assert_eq!(away.until, Some(1_798_405_199));
        let applied = changes::apply(&fake, &fake, &change);
        assert_eq!(fake.away.borrow().text, "Back on Monday.");
        changes::undo(&fake, applied.undo.as_ref().unwrap()).unwrap();
        assert!(!fake.away.borrow().is_enabled);

        assert_eq!(refused(&fake, K::EndAway, json!({})), ALREADY_OFF);
        fake.away.borrow_mut().is_enabled = true;
        let end = suggest(&fake, K::EndAway, json!({}));
        let applied = changes::apply(&fake, &fake, &end);
        assert!(!fake.away.borrow().is_enabled);
        assert!(matches!(applied.undo, Some(Undo::Away(ref a)) if a.is_enabled));

        assert_eq!(refused(&fake, K::SetAway, json!({ "text": " " })), "the argument 'text' is missing");
        assert_eq!(refused(&fake, K::SetAway, json!({ "text": "x", "until": "2020-01-01" })), "'until' is in the past");
        assert_eq!(
            refused(&fake, K::SetAway, json!({ "text": "x", "from": "2026-12-20", "until": "2026-12-19" })),
            "'until' must be after 'from'"
        );
        assert_eq!(refused(&fake, K::SetAway, json!({ "text": "x", "from": "soon" })), BAD_DATE);
    }

    #[test]
    fn a_new_label_and_folder_go_again_only_while_empty() {
        let fake = Fake::with_mail(1);
        let label = suggest(&fake, K::CreateLabel, json!({ "name": "Receipts" }));
        assert_eq!(label, AiChange::CreateLabel { name: "Receipts".into() });
        assert_eq!(refused(&fake, K::CreateLabel, json!({ "name": "to do" })), LABEL_TAKEN);
        let applied = changes::apply(&fake, &fake, &label);
        let Some(Undo::NewLabel { id }) = applied.undo.clone() else { panic!("{:?}", applied.undo) };
        fake.keywords.borrow_mut().insert("m1".into(), vec![id.clone()]);
        assert!(changes::undo(&fake, applied.undo.as_ref().unwrap()).is_err(), "mail carries it");
        fake.keywords.borrow_mut().clear();
        changes::undo(&fake, applied.undo.as_ref().unwrap()).unwrap();
        assert!(!fake.labels.borrow().iter().any(|l: &Label| l.id == id));

        let folder = suggest(&fake, K::CreateFolder, json!({ "name": "Taxes", "parent_id": "work" }));
        assert_eq!(
            folder,
            AiChange::CreateFolder { name: "Taxes".into(), parent_id: Some("work".into()), parent_name: "Work".into() }
        );
        assert!(refused(&fake, K::CreateFolder, json!({ "name": "Work" })).contains("already"));
        assert_eq!(refused(&fake, K::CreateFolder, json!({ "name": "x", "parent_id": "nope" })), NO_FOLDER);
        let applied = changes::apply(&fake, &fake, &folder);
        fake.edit("m1", |m: &mut MessageHeader| m.mailbox_ids = vec!["new".into()]);
        assert!(changes::undo(&fake, applied.undo.as_ref().unwrap()).is_err(), "mail is in it");
        fake.edit("m1", |m: &mut MessageHeader| m.mailbox_ids = vec!["in".into()]);
        changes::undo(&fake, applied.undo.as_ref().unwrap()).unwrap();
        assert_eq!(calls(&fake).last(), Some(&Call::RemoveFolder("new".into())));
    }

    #[test]
    fn none_of_these_kinds_is_ever_automatic() {
        let fake = Fake::new();
        with_rules(&fake, &[SORT]);
        fake.away.borrow_mut().is_enabled = true;
        let kinds = [
            suggest(&fake, K::AddFilter, add_args(json!([{ "type": "star" }]))),
            suggest(&fake, K::ToggleFilter, json!({ "rule_id": "a1", "on": false })),
            suggest(&fake, K::ChangeFilter, any_mail_star("a1")),
            suggest(&fake, K::SetAway, json!({ "text": "Away." })),
            suggest(&fake, K::EndAway, json!({})),
            suggest(&fake, K::CreateLabel, json!({ "name": "Receipts" })),
            suggest(&fake, K::CreateFolder, json!({ "name": "Taxes" })),
        ];
        let origin = Origin { service_id: "s".into(), base_url: "https://ai.example.test".into(), model: "m".into() };
        let mut chat = Chat::new("c", "acc");
        chat.origin = Some(origin.clone());
        chat.auto = Some(origin);
        assert!(chat.automatic());
        for change in kinds {
            assert!(is_own(&change));
            assert_eq!(changes::risk(&change), AiRisk::Change);
            assert!(!changes::automatic(&change, AiRisk::Change), "{change:?}");
            let proposal = AiProposal { id: "1".into(), risk: AiRisk::Change, change };
            assert!(!chat.applies_itself(&proposal), "{proposal:?}");
        }
        assert!(calls(&fake).is_empty());
    }
}
