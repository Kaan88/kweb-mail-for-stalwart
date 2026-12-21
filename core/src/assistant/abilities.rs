//! The chat's changes beyond mail and new calendar entries (owner, 2026-12-06): a filter rule
//! added, changed or switched on or off, the away message set or ended, a new label and a new
//! folder; and (M14) a folder renamed, moved, deleted or its notifications switched, a label
//! taken off the list, a filter rule moved or removed. Each is a card that shows exactly the
//! change and is done only by `ai_apply` on the user's tap: none is named in
//! [`super::changes::automatic`], and a sparkle batch refuses them. Deleting a folder or a label
//! and removing a rule are Confirm cards.
//!
//! A rule the chat suggests never forwards, redirects, rejects, discards or deletes mail (and
//! never moves it into Trash, Junk or Drafts), and a rule that does is never changed, switched,
//! moved or removed by the chat. Nor is a rule moved or removed when that could let such a rule
//! act on more mail. The filters are written through the editor's own path (`filters::bulwark`),
//! which reads in the same run and never writes a script it cannot read as rules.
//!
//! Folders with a role (Inbox, Sent, Drafts, Trash, Junk, Archive and the like) are never renamed,
//! moved or deleted, and no folder is moved into Trash, Junk or Drafts.
//!
//! No network code, no `Store` and no `Core` in this file.

use chrono::{NaiveDate, NaiveDateTime, NaiveTime};
use serde_json::Value;

use super::{
    changes::{Applied, Undo, Writer},
    prompts,
    tools::{bool_arg, id_arg, int_arg, optional_id, text_arg, zone_of, Env, Look, NO_FOLDER},
};
use crate::{
    filters::bulwark::{
        check::{check_rules, MAX_RULES},
        json::J,
        model::{s, Rule},
        store::{rules_from_json, rules_to_json, Kind, View},
        store::{AWAY_NOT_ENDED, FILTERS_NOT_BACK},
    },
    folders,
    jmap::local_unix,
    labels,
    model::{AiApplied, AiChange, AwayMessage, Label, Mailbox},
    Error, Result,
};

/// The filters as the chat sees them.
#[derive(Debug, Clone, PartialEq)]
pub struct FilterRules {
    pub rules: Vec<Rule>,
    /// The script has a part another tool wrote after the rules; what it does is not known.
    pub external: bool,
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
/// The away text the chat may write (it is mailed to everyone who writes).
const AWAY_TEXT_CHARS: usize = 1_000;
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
const OPENS_LATER: &str = "changing or switching off this rule could let a later rule that forwards, rejects or \
     deletes mail act on more mail, so the assistant does not; the user can, in Settings > Filters";
const BLOCKED_OLD: &str = "the app's old filters are on the server and have to be brought over in Settings > Filters \
     first";
const NO_LINKS: &str = "the away message the assistant suggests cannot hold links or addresses to open (http, www, \
     mailto); the user can add them in Settings";
const NOT_A_FILTER_LABEL: &str =
    "a filter can only set a label whose id starts with $label: (list_labels says which); \
     create_label makes such a label when its name is only lower-case letters, digits, - and _";
const AWAY_CHANGED: &str = "the away message changed since; change it in Settings";
const ROLE_FOLDER: &str = "Inbox, Sent, Drafts, Trash, Junk, Archive and the mailbox's other own folders cannot be \
     renamed, moved or deleted by the assistant";
const SAME_NAME: &str = "that folder has that name already";
const ALREADY_THERE: &str = "that folder is there already";
const INTO_KEPT_OUT: &str = "a folder cannot be moved into Trash, Junk or Drafts";
const HAS_FOLDERS: &str = "that folder has folders inside it, so the assistant does not delete it";
const NOT_EMPTY: &str = "that folder still holds mail, so the assistant does not delete it; only an empty folder \
     can be deleted this way";
const FOLDER_IN_FILTER: &str = "a filter rule puts mail into that folder, so the assistant does not delete it; the \
     user can change that rule in Settings > Filters first";
const FOLDER_CHANGED: &str = "the folder changed since this was suggested";
const INBOX_ALWAYS: &str = "the Inbox always notifies; it cannot be switched off";
const NEVER_NOTIFIES: &str = "Drafts, Sent, Trash and Junk never notify; they cannot be switched on";
const NO_SUCH_LABEL: &str = "there is no such label; use an id from list_labels";
const LABEL_IN_FILTER: &str = "a filter rule puts that label on mail, so the assistant does not delete it; the user \
     can change that rule in Settings > Filters first";
const SAME_PLACE: &str = "that rule is in that place already";
const MOVE_OPENS: &str = "moving this rule later could let a rule that forwards, rejects or deletes mail act on more \
     mail, so the assistant does not; the user can, in Settings > Filters";
/// What the user reads when a filter write failed at the tap: nothing of the rule or the server.
const NOT_SAVED: &str = "the filters could not be saved; the server did not accept this change";
const OFFLINE_AT_TAP: &str = "the server cannot be reached right now";
const NOT_ACCEPTED: &str = "the server did not accept this change";
/// The sentences of this file that may reach the user unchanged.
const OWN: [&str; 16] = [
    MOVE_OPENS,
    NOT_SAFE,
    NOT_SAFE_NOW,
    NO_RULE,
    CHANGED,
    CHANGED_SINCE,
    BLOCKED_OPAQUE,
    BLOCKED_MIGRATION,
    BLOCKED_VACATION,
    MOVE_KEPT_OUT,
    OPENS_LATER,
    BLOCKED_OLD,
    AWAY_CHANGED,
    NOT_SAVED,
    OFFLINE_AT_TAP,
    crate::filters::bulwark::store::AWAY_STOPS_FILTERS,
];

fn refuse<T>(sentence: &str) -> Result<T> {
    Err(Error::invalid(sentence))
}

/// The filters of a view as the chat may change them, with why not when it may not.
pub fn filter_rules(view: &View) -> FilterRules {
    let blocked = if view.kind == Kind::Opaque || view.kind == Kind::Foreign {
        Some(BLOCKED_OPAQUE)
    } else if view.migration_pending {
        Some(BLOCKED_MIGRATION)
    } else if view.kind == Kind::None && view.old_script_present {
        Some(BLOCKED_OLD)
    } else if view.vacation_conflict {
        Some(BLOCKED_VACATION)
    } else {
        None
    };
    FilterRules { rules: view.rules.clone(), external: !view.external.trim().is_empty(), blocked }
}

/// The sentence for a server that has no filters.
pub fn no_filters() -> Error {
    Error::invalid(NO_FILTERS)
}

fn role(folder: &Mailbox) -> Option<String> {
    folder.role.as_deref().map(|r| r.trim().to_ascii_lowercase())
}

fn own_role_kept_out(folder: &Mailbox) -> bool {
    matches!(role(folder).as_deref(), Some("trash" | "junk" | "drafts"))
}

/// Trash, Junk or Drafts, or a folder inside one of them.
fn kept_out_in(folders: &[Mailbox], folder: &Mailbox) -> bool {
    let mut at = folder;
    for _ in 0..32 {
        if own_role_kept_out(at) {
            return true;
        }
        match at.parent_id.as_deref().and_then(|p| folders.iter().find(|f| f.id == p)) {
            Some(parent) => at = parent,
            None => return false,
        }
    }
    true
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
        !by_id.is_some_and(|f| kept_out_in(folders, f))
            && !by_path.is_some_and(|f| kept_out_in(folders, f))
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
            if kept_out_in(folders, folder) {
                return refuse(MOVE_KEPT_OUT);
            }
            let path = path_of(folders, &id).ok_or_else(|| Error::invalid(NO_FOLDER))?;
            pairs(&[("type", J::str(kind)), ("value", J::str(&path)), ("mailboxId", J::str(&id))])
        }
        "add_label" => {
            let id = id_arg(item, "label_id")?;
            let Some(value) = id.strip_prefix(labels::FOREIGN_PREFIX).filter(|v| !v.is_empty()) else {
                return refuse(NOT_A_FILTER_LABEL);
            };
            if value.chars().count() > VALUE_CHARS {
                return refuse("the label is too long");
            }
            pairs(&[("type", J::str(kind)), ("value", J::str(value))])
        }
        _ => pairs(&[("type", J::str(kind))]),
    })
}

/// A rule from the arguments of add_filter or change_filter. `old` is the rule a change replaces:
/// its id, switch, period, spam choice and the keys the app does not know stay.
fn rule_from_args(args: &Value, folders: &[Mailbox], labels: &[Label], old: Option<&Rule>) -> Result<Rule> {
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
    // Only a label the user has: one label, not a second one made by the filter.
    for a in &actions {
        if s(a, "type") == Some("add_label") {
            let id = format!("{}{}", labels::FOREIGN_PREFIX, s(a, "value").unwrap_or(""));
            if !labels.iter().any(|l| l.id == id) {
                return refuse(NOT_A_FILTER_LABEL);
            }
        }
    }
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

/// The rule keeps later rules from mail it matches.
fn stops(rule: &Rule) -> bool {
    rule.enabled && (rule.stop_processing || rule.actions.iter().any(|a| s(a, "type") == Some("stop")))
}

/// Whether changing or switching off the rule at `at` could let a later rule that is not safe act
/// on more mail: the rule stops later rules, and one of them that is on is not safe.
/// The part another tool wrote (after the rules) counts as such a rule: what it does is not known.
fn opens_later(rules: &[Rule], external: bool, at: usize, folders: &[Mailbox]) -> bool {
    stops(&rules[at]) && (external || rules[at + 1..].iter().any(|r| r.enabled && !is_safe(r, folders)))
}

/// Whether moving the rule at `from` to `to` could let a rule that is not safe act on more mail.
/// The rule moved is safe (checked before), so only the rules it passes change what they see: when
/// it goes later and stops later rules, the rules it passes now see mail it stopped before. Going
/// earlier, the rules it passes see less (it now stops mail before them); it sees more itself, but
/// it only does what a rule of the chat may do. Every other pair of rules keeps its order, and the
/// part another tool wrote stays after all of them.
fn move_opens(rules: &[Rule], from: usize, to: usize, folders: &[Mailbox]) -> bool {
    to > from && stops(&rules[from]) && rules[from + 1..=to].iter().any(|r| r.enabled && !is_safe(r, folders))
}

/// The ids of the rules in their order.
fn order_of(rules: &[Rule]) -> Vec<String> {
    rules.iter().map(|r| r.id.clone()).collect()
}

/// `order` with `id` taken out and put in at `at` (counted from 0).
fn moved(order: &[String], id: &str, at: usize) -> Vec<String> {
    let mut out: Vec<String> = order.iter().filter(|i| *i != id).cloned().collect();
    out.insert(at.min(out.len()), id.to_string());
    out
}

/// A rule (any of them, on or off) that moves or copies mail into the folder, by its id or its path.
fn files_into(rules: &[Rule], folders: &[Mailbox], id: &str) -> bool {
    let path = path_of(folders, id).unwrap_or_default();
    rules.iter().flat_map(|r| r.actions.iter()).any(|a| {
        matches!(s(a, "type"), Some("move" | "copy"))
            && (s(a, "mailboxId") == Some(id)
                || (!path.is_empty() && s(a, "value").is_some_and(|v| v.trim().eq_ignore_ascii_case(&path))))
    })
}

/// A rule (any of them, on or off) that puts the label on mail. Only `$label:` labels can be set by a rule.
fn sets_label(rules: &[Rule], label_id: &str) -> bool {
    let Some(value) = label_id.strip_prefix(labels::FOREIGN_PREFIX) else { return false };
    rules
        .iter()
        .flat_map(|r| r.actions.iter())
        .any(|a| s(a, "type") == Some("add_label") && s(a, "value") == Some(value))
}

/// The filters, when the server has any and they can be read; None otherwise (nothing names
/// anything then). A sign-in or cache error passes.
fn filters_if_any(look: &Look<'_>) -> Result<Option<FilterRules>> {
    match look.filters() {
        Ok(rules) => Ok(Some(rules)),
        Err(Error::Invalid { .. }) => Ok(None),
        Err(e) => Err(e),
    }
}

/// A folder the assistant may rename, move or delete: there, and without a role.
fn own_folder<'a>(folders: &'a [Mailbox], id: &str) -> Result<&'a Mailbox> {
    let folder = folders.iter().find(|f| f.id == id).ok_or_else(|| Error::invalid(NO_FOLDER))?;
    match folder.role.as_deref().is_some_and(|r| !r.trim().is_empty()) {
        true => refuse(ROLE_FOLDER),
        false => Ok(folder),
    }
}

/// The path of the folder a folder is in; empty at the top level.
fn parent_path(folders: &[Mailbox], parent_id: Option<&str>) -> String {
    parent_id.and_then(|p| path_of(folders, p)).unwrap_or_default()
}

/// Why the folder cannot be deleted by the chat now, from the folders and filters as they are.
fn deletable(folders: &[Mailbox], filters: Option<&FilterRules>, id: &str) -> Result<()> {
    let folder = own_folder(folders, id)?;
    if folders.iter().any(|f| f.parent_id.as_deref() == Some(id)) {
        return refuse(HAS_FOLDERS);
    }
    if folder.total_emails > 0 {
        return refuse(NOT_EMPTY);
    }
    if filters.is_some_and(|f| files_into(&f.rules, folders, id)) {
        return refuse(FOLDER_IN_FILTER);
    }
    Ok(())
}

/// A rule that every mail matches, or one that stops later rules: its card asks to be read with care.
pub fn is_wide(rule: &Rule) -> bool {
    rule.stop_processing
        || rule.actions.iter().any(|a| s(a, "type") == Some("stop"))
        || rule.conditions.iter().any(|c| s(c, "field") == Some("all"))
}

/// The risk of a card of this file: Confirm for the away message (its text is mailed to everyone who
/// writes), for what deletes (a folder, a label, a rule) and for a rule that matches all mail or
/// stops later rules; Change otherwise.
pub fn risk(change: &AiChange) -> crate::model::AiRisk {
    use crate::model::AiRisk;
    let wide = |json: &str| rule_of_json(json).is_ok_and(|r| is_wide(&r));
    match change {
        AiChange::SetAway { .. }
        | AiChange::DeleteFolder { .. }
        | AiChange::DeleteLabel { .. }
        | AiChange::RemoveFilter { .. } => AiRisk::Confirm,
        AiChange::AddFilter { rule_json } | AiChange::ChangeFilter { rule_json, .. } if wide(rule_json) => {
            AiRisk::Confirm
        }
        AiChange::ToggleFilter { rule_json, on: true, .. } if wide(rule_json) => AiRisk::Confirm,
        _ => AiRisk::Change,
    }
}

/// An error at the tap as the user reads it: this file's sentences pass, anything else (a rule's
/// name, the server's reason) becomes a fixed sentence.
fn at_tap(e: Error) -> Error {
    match e {
        Error::Invalid { msg } if OWN.contains(&msg.as_str()) => Error::Invalid { msg },
        Error::Invalid { .. } => Error::invalid(NOT_SAVED),
        Error::Temporary { msg }
            if OWN.contains(&msg.as_str())
                || msg == crate::filters::bulwark::store::FILTERS_NOT_BACK
                || msg == crate::filters::bulwark::store::AWAY_NOT_ENDED =>
        {
            Error::Temporary { msg }
        }
        Error::Temporary { .. } => Error::temporary(OFFLINE_AT_TAP),
        other => other,
    }
}

fn links_in(text: &str) -> bool {
    let lower = text.to_lowercase();
    ["http://", "https://", "www.", "mailto:"].iter().any(|l| lower.contains(l))
}

/// The id a label the chat creates gets: `$label:<name>` when the name is plain (lower-case
/// letters, digits, - and _), so a filter can set the same label; otherwise the app's own form.
pub fn label_id_for(name: &str) -> String {
    let plain =
        !name.is_empty() && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_');
    match plain {
        true => format!("{}{name}", labels::FOREIGN_PREFIX),
        false => labels::keyword_for(name),
    }
}

/// A rule as the filter editor's JSON.
pub(super) fn json_of(rule: &Rule) -> String {
    rule_json(rule)
}

/// A rule from the filter editor's JSON.
pub(super) fn rule_from_json(text: &str) -> Result<Rule> {
    rule_of_json(text)
}

/// A folder's path as the filter editor names it.
pub(super) fn folder_path(folders: &[Mailbox], id: &str) -> Option<String> {
    path_of(folders, id)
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
            let rule = rule_from_args(args, &look.folders()?, &look.labels()?, None)?;
            Ok(AiChange::AddFilter { rule_json: rule_json(&rule) })
        }
        K::ChangeFilter => {
            let rules = usable(look)?;
            let old = find(&rules, &id_arg(args, "rule_id")?)?;
            let folders = look.folders()?;
            if !is_safe(old, &folders) {
                return refuse(NOT_SAFE_NOW);
            }
            let at = rules.rules.iter().position(|r| r.id == old.id).unwrap_or(0);
            if opens_later(&rules.rules, rules.external, at, &folders) {
                return refuse(OPENS_LATER);
            }
            let rule = rule_from_args(args, &folders, &look.labels()?, Some(old))?;
            Ok(AiChange::ChangeFilter {
                rule_id: old.id.clone(),
                before_json: rule_json(old),
                rule_json: rule_json(&rule),
            })
        }
        K::ToggleFilter => {
            let rules = usable(look)?;
            let old = find(&rules, &id_arg(args, "rule_id")?)?;
            let folders = look.folders()?;
            if !is_safe(old, &folders) {
                return refuse(NOT_SAFE_NOW);
            }
            let Some(on) = bool_arg(args, "on")? else { return refuse("the argument 'on' is missing") };
            let at = rules.rules.iter().position(|r| r.id == old.id).unwrap_or(0);
            if !on && opens_later(&rules.rules, rules.external, at, &folders) {
                return refuse(OPENS_LATER);
            }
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
                return refuse("the text is too long; write at most 1,000 characters");
            }
            if links_in(&text) || links_in(&subject) {
                return refuse(NO_LINKS);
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
            let (id, plain) = (label_id_for(&name), labels::keyword_for(&name));
            let lower = name.to_lowercase();
            if look.labels()?.iter().any(|l| l.id == id || l.id == plain || l.name.to_lowercase() == lower) {
                return refuse(LABEL_TAKEN);
            }
            Ok(AiChange::CreateLabel { name })
        }
        K::CreateFolder => {
            let folders = look.folders()?;
            let parent = optional_id(args, "parent_id")?;
            let parent_name = match &parent {
                Some(id) => path_of(&folders, id).ok_or_else(|| Error::invalid(NO_FOLDER))?,
                None => String::new(),
            };
            let name = folders::check_create(&folders, text_arg(args, "name")?.unwrap_or(""), parent.as_deref())?;
            Ok(AiChange::CreateFolder { name, parent_id: parent, parent_name })
        }
        K::RenameFolder => {
            let folders = look.folders()?;
            let id = id_arg(args, "folder_id")?;
            let folder = own_folder(&folders, &id)?;
            let Some(name) = folders::check_rename(&folders, &id, text_arg(args, "name")?.unwrap_or(""))? else {
                return refuse(SAME_NAME);
            };
            Ok(AiChange::RenameFolder {
                mailbox_id: id,
                before: folder.name.clone(),
                name,
                parent_name: parent_path(&folders, folder.parent_id.as_deref()),
            })
        }
        K::MoveFolder => {
            let folders = look.folders()?;
            let id = id_arg(args, "folder_id")?;
            let folder = own_folder(&folders, &id)?;
            let parent = optional_id(args, "parent_id")?;
            if let Some(p) = &parent {
                let target = folders.iter().find(|f| &f.id == p).ok_or_else(|| Error::invalid(NO_FOLDER))?;
                if kept_out_in(&folders, target) {
                    return refuse(INTO_KEPT_OUT);
                }
            }
            if !folders::check_move(&folders, &id, parent.as_deref())? {
                return refuse(ALREADY_THERE);
            }
            Ok(AiChange::MoveFolder {
                mailbox_id: id,
                name: folder.name.clone(),
                from_parent_id: folder.parent_id.clone(),
                from_parent_name: parent_path(&folders, folder.parent_id.as_deref()),
                parent_name: parent_path(&folders, parent.as_deref()),
                parent_id: parent,
            })
        }
        K::DeleteFolder => {
            let folders = look.folders()?;
            let id = id_arg(args, "folder_id")?;
            deletable(&folders, filters_if_any(look)?.as_ref(), &id)?;
            let folder = own_folder(&folders, &id)?;
            Ok(AiChange::DeleteFolder {
                mailbox_id: id,
                name: folder.name.clone(),
                parent_id: folder.parent_id.clone(),
                parent_name: parent_path(&folders, folder.parent_id.as_deref()),
            })
        }
        K::FolderNotifications => {
            let folders = look.folders()?;
            let id = id_arg(args, "folder_id")?;
            let folder = folders.iter().find(|f| f.id == id).ok_or_else(|| Error::invalid(NO_FOLDER))?;
            let Some(on) = bool_arg(args, "on")? else { return refuse("the argument 'on' is missing") };
            match role(folder).as_deref() {
                Some("inbox") => return refuse(INBOX_ALWAYS),
                Some("drafts" | "sent" | "trash" | "junk") if on => return refuse(NEVER_NOTIFIES),
                _ => {}
            }
            if folder.notify == on {
                return refuse(if on {
                    "new mail in that folder notifies already"
                } else {
                    "new mail in that folder does not notify already"
                });
            }
            let name = path_of(&folders, &id).unwrap_or_else(|| folder.name.clone());
            Ok(AiChange::FolderNotify { mailbox_id: id, name, on })
        }
        K::DeleteLabel => {
            let id = id_arg(args, "label_id")?;
            let label = look.labels()?.into_iter().find(|l| l.id == id).ok_or_else(|| Error::invalid(NO_SUCH_LABEL))?;
            if filters_if_any(look)?.is_some_and(|f| sets_label(&f.rules, &id)) {
                return refuse(LABEL_IN_FILTER);
            }
            Ok(AiChange::DeleteLabel { label_id: label.id, name: label.name })
        }
        K::MoveFilter => {
            let rules = usable(look)?;
            let old = find(&rules, &id_arg(args, "rule_id")?)?;
            let folders = look.folders()?;
            if !is_safe(old, &folders) {
                return refuse(NOT_SAFE_NOW);
            }
            let count = rules.rules.len();
            let Some(position) = int_arg(args, "position")? else {
                return refuse("the argument 'position' is missing");
            };
            if position < 1 || position > count as u64 {
                return refuse(&format!("the argument 'position' must be between 1 and {count}"));
            }
            let from = rules.rules.iter().position(|r| r.id == old.id).unwrap_or(0);
            let to = position as usize - 1;
            if from == to {
                return refuse(SAME_PLACE);
            }
            if move_opens(&rules.rules, from, to, &folders) {
                return refuse(MOVE_OPENS);
            }
            Ok(AiChange::MoveFilter {
                rule_id: old.id.clone(),
                rule_json: rule_json(old),
                order: order_of(&rules.rules),
                from: from as u32 + 1,
                position: position as u32,
            })
        }
        K::RemoveFilter => {
            let rules = usable(look)?;
            let old = find(&rules, &id_arg(args, "rule_id")?)?;
            let folders = look.folders()?;
            if !is_safe(old, &folders) {
                return refuse(NOT_SAFE_NOW);
            }
            let at = rules.rules.iter().position(|r| r.id == old.id).unwrap_or(0);
            if opens_later(&rules.rules, rules.external, at, &folders) {
                return refuse(OPENS_LATER);
            }
            Ok(AiChange::RemoveFilter { rule_id: old.id.clone(), rule_json: rule_json(old) })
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
            | AiChange::RenameFolder { .. }
            | AiChange::MoveFolder { .. }
            | AiChange::DeleteFolder { .. }
            | AiChange::FolderNotify { .. }
            | AiChange::DeleteLabel { .. }
            | AiChange::MoveFilter { .. }
            | AiChange::RemoveFilter { .. }
    )
}

/// The rules as a change of a filter card wants them, from the rules now; None: already so.
fn edited(change: &AiChange, now: &FilterRules, folders: &[Mailbox]) -> Result<Option<Vec<Rule>>> {
    if let Some(why) = now.blocked {
        return refuse(why);
    }
    let mut rules = now.rules.clone();
    match change {
        AiChange::AddFilter { rule_json: card } => {
            let mut rule = rule_of_json(card)?;
            rule.id = String::new();
            check_one(&rule, folders)?;
            // Tried again after an answer that did not come: the rule is there already.
            let blank = |r: &Rule| rule_json(&Rule { id: String::new(), ..r.clone() });
            if rules.last().is_some_and(|last| blank(last) == blank(&rule)) {
                return Ok(None);
            }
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
            if opens_later(&rules, now.external, at, folders) {
                return refuse(OPENS_LATER);
            }
            let rule = rule_of_json(wanted)?;
            if &rule.id != rule_id {
                return refuse(CHANGED);
            }
            check_one(&rule, folders)?;
            rules[at] = rule;
        }
        AiChange::ToggleFilter { rule_id, on, rule_json: shown } => {
            let at = rules.iter().position(|r| &r.id == rule_id).ok_or_else(|| Error::invalid(NO_RULE))?;
            if rules[at].enabled == *on {
                return Ok(None);
            }
            // The rule must still be the one the card showed.
            if rule_json(&rules[at]) != *shown {
                return refuse(CHANGED);
            }
            if !is_safe(&rules[at], folders) {
                return refuse(NOT_SAFE_NOW);
            }
            if !*on && opens_later(&rules, now.external, at, folders) {
                return refuse(OPENS_LATER);
            }
            rules[at].enabled = *on;
        }
        AiChange::MoveFilter { rule_id, rule_json: shown, order, position, .. } => {
            let to = (*position as usize).checked_sub(1).filter(|to| *to < order.len());
            let to = to.ok_or_else(|| Error::invalid(CHANGED))?;
            let now_order = order_of(&rules);
            // Tried again after an answer that did not come: it is there already.
            if now_order == moved(order, rule_id, to) {
                return Ok(None);
            }
            if now_order != *order {
                return refuse(CHANGED);
            }
            let at = rules.iter().position(|r| &r.id == rule_id).ok_or_else(|| Error::invalid(NO_RULE))?;
            if rule_json(&rules[at]) != *shown {
                return refuse(CHANGED);
            }
            if !is_safe(&rules[at], folders) {
                return refuse(NOT_SAFE_NOW);
            }
            if move_opens(&rules, at, to, folders) {
                return refuse(MOVE_OPENS);
            }
            let rule = rules.remove(at);
            rules.insert(to, rule);
        }
        AiChange::RemoveFilter { rule_id, rule_json: shown } => {
            // Gone already (a retry after an answer that did not come, or removed elsewhere).
            let Some(at) = rules.iter().position(|r| &r.id == rule_id) else { return Ok(None) };
            if rule_json(&rules[at]) != *shown {
                return refuse(CHANGED);
            }
            if !is_safe(&rules[at], folders) {
                return refuse(NOT_SAFE_NOW);
            }
            if opens_later(&rules, now.external, at, folders) {
                return refuse(OPENS_LATER);
            }
            rules.remove(at);
        }
        _ => return refuse("that is no change of the filters"),
    }
    Ok(Some(rules))
}

/// Applies a change of this file: reads the state now, checks again, acts once, and keeps what
/// takes it back.
pub(super) fn apply(look: &Look<'_>, writer: &dyn Writer, change: &AiChange) -> Applied {
    let done = |undo: Option<Undo>| Applied {
        result: Ok(AiApplied { can_undo: undo.is_some(), event_id: None, notice: String::new(), draft_id: None }),
        undo,
    };
    let failed = |e: Error| Applied { result: Err(e), undo: None };
    match change {
        AiChange::AddFilter { .. }
        | AiChange::ChangeFilter { .. }
        | AiChange::ToggleFilter { .. }
        | AiChange::MoveFilter { .. }
        | AiChange::RemoveFilter { .. } => {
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
                Err(e) => failed(at_tap(e)),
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
                // Already so (a retry after an answer that did not come): the filters are still put
                // right, nothing to take back.
                return match writer.set_away(&target, true) {
                    Ok(()) => done(None),
                    Err(e) => failed(at_tap(e)),
                };
            }
            // Strict: refused before anything is written when the filters that run could not run beside it.
            match writer.set_away(&target, true) {
                Ok(()) => done(Some(Undo::Away { before, set: target })),
                // Saved, but the filters could not be put right: done, with Undo, and the sentence shown.
                Err(Error::Temporary { msg }) if msg == FILTERS_NOT_BACK || msg == AWAY_NOT_ENDED => Applied {
                    result: Ok(AiApplied { can_undo: true, event_id: None, notice: msg, draft_id: None }),
                    undo: Some(Undo::Away { before, set: target }),
                },
                Err(e @ Error::Invalid { .. }) => failed(e),
                Err(e) => failed(at_tap(e)),
            }
        }
        AiChange::CreateLabel { name } => match writer.create_label(name, &label_id_for(name)) {
            Ok(id) => done(Some(Undo::NewLabel { id })),
            Err(e) => failed(e),
        },
        AiChange::CreateFolder { name, parent_id, .. } => match writer.create_folder(name, parent_id.as_deref()) {
            Ok(id) => done(Some(Undo::NewFolder { id })),
            Err(e) => failed(e),
        },
        AiChange::RenameFolder { .. }
        | AiChange::MoveFolder { .. }
        | AiChange::DeleteFolder { .. }
        | AiChange::FolderNotify { .. }
        | AiChange::DeleteLabel { .. } => match apply_folder_or_label(look, writer, change) {
            Ok(undo) => done(undo),
            Err(e) => failed(e),
        },
        _ => failed(Error::invalid("that is no change of this kind")),
    }
}

/// Applies a folder or label card: reads the folders or labels now, checks again, acts once. Ok(None):
/// already so (a retry after an answer that did not come), nothing to take back.
fn apply_folder_or_label(look: &Look<'_>, writer: &dyn Writer, change: &AiChange) -> Result<Option<Undo>> {
    if let AiChange::DeleteLabel { label_id, name } = change {
        let Some(label) = look.labels()?.into_iter().find(|l| &l.id == label_id) else { return Ok(None) };
        if &label.name != name {
            return refuse(NO_SUCH_LABEL);
        }
        if filters_if_any(look)?.is_some_and(|f| sets_label(&f.rules, label_id)) {
            return refuse(LABEL_IN_FILTER);
        }
        writer.delete_label(label_id).map_err(server_refused)?;
        return Ok(Some(Undo::RestoreLabel { label }));
    }
    let folders = look.folders()?;
    match change {
        AiChange::RenameFolder { mailbox_id, before, name, .. } => {
            let folder = own_folder(&folders, mailbox_id)?;
            if &folder.name == name {
                return Ok(None);
            }
            if &folder.name != before {
                return refuse(FOLDER_CHANGED);
            }
            writer.rename_folder(mailbox_id, before, name).map_err(server_refused)?;
            Ok(Some(Undo::FolderName { id: mailbox_id.clone(), from: name.clone(), to: before.clone() }))
        }
        AiChange::MoveFolder { mailbox_id, from_parent_id, parent_id, .. } => {
            let folder = own_folder(&folders, mailbox_id)?;
            if &folder.parent_id == parent_id {
                return Ok(None);
            }
            if &folder.parent_id != from_parent_id {
                return refuse(FOLDER_CHANGED);
            }
            if let Some(p) = parent_id {
                let target = folders.iter().find(|f| &f.id == p).ok_or_else(|| Error::invalid(NO_FOLDER))?;
                if kept_out_in(&folders, target) {
                    return refuse(INTO_KEPT_OUT);
                }
            }
            writer.move_folder(mailbox_id, from_parent_id.as_deref(), parent_id.as_deref()).map_err(server_refused)?;
            Ok(Some(Undo::FolderParent { id: mailbox_id.clone(), from: parent_id.clone(), to: from_parent_id.clone() }))
        }
        AiChange::DeleteFolder { mailbox_id, name, parent_id, .. } => {
            // Gone elsewhere already: as good as deleted, and nothing of it to make again.
            let Some(folder) = folders.iter().find(|f| &f.id == mailbox_id) else { return Ok(None) };
            if &folder.name != name || &folder.parent_id != parent_id {
                return refuse(FOLDER_CHANGED);
            }
            deletable(&folders, filters_if_any(look)?.as_ref(), mailbox_id)?;
            // Without its mail: the server refuses a folder that holds mail now.
            writer.delete_folder(mailbox_id).map_err(server_refused)?;
            Ok(Some(Undo::RecreateFolder { name: name.clone(), parent_id: parent_id.clone() }))
        }
        AiChange::FolderNotify { mailbox_id, on, .. } => {
            let folder = folders.iter().find(|f| &f.id == mailbox_id).ok_or_else(|| Error::invalid(NO_FOLDER))?;
            if folder.notify == *on {
                return Ok(None);
            }
            writer.set_folder_notify(mailbox_id, *on).map_err(server_refused)?;
            Ok(Some(Undo::FolderNotify { id: mailbox_id.clone(), on: !*on }))
        }
        _ => refuse("that is no change of this kind"),
    }
}

/// A refusal of the server at the tap as the user reads it: a fixed sentence, never its words.
pub(super) fn server_refused(e: Error) -> Error {
    match e {
        Error::Invalid { .. } => Error::invalid(NOT_ACCEPTED),
        Error::Temporary { .. } => Error::temporary(OFFLINE_AT_TAP),
        other => other,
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
        .map_err(at_tap)
}

/// Puts the away message back as it was, only while the server still has what the card set; the
/// filters that ran are kept running.
pub fn undo_away(writer: &dyn Writer, before: &AwayMessage, set: &AwayMessage) -> Result<()> {
    // Not the switch: on Stalwart filters that run the away message through their include report it
    // off although it answers.
    let now = writer.away().map_err(at_tap)?;
    // `is_enabled` as it answers (`away_as_it_answers`), so filters that run it count as on.
    let same =
        |a: &AwayMessage| (a.is_enabled, a.from, a.until, a.subject.trim().to_string(), a.text.trim().to_string());
    if same(&now) != same(set) {
        return refuse(AWAY_CHANGED);
    }
    // Strict: a failure to put the filters right is said, not hidden.
    writer.set_away(before, true).map_err(at_tap)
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
    use crate::model::{AiActionMode, AiRisk, AiToolKind as K, Label, MessageHeader};

    const ENV: Env<'static> = Env {
        zone: "Europe/Istanbul",
        now: 1_794_000_000,
        actions: AiActionMode::AskFirst,
        limits: crate::assistant::request::Limits::SMALL,
    };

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
            Some(FilterRules { rules: rules.iter().map(|r| rule(r)).collect(), external: false, blocked: None });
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

    fn folder_in(id: &str, name: &str, parent: &str) -> Mailbox {
        let mut f = super::super::tools::fake::folder(id, name, None);
        f.parent_id = Some(parent.into());
        f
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
        fake.labels.borrow_mut().push(Label { id: "$label:news".into(), name: "news".into() });
        let change = suggest(
            &fake,
            K::AddFilter,
            add_args(
                json!([{ "type": "move", "folder_id": "work" }, { "type": "add_label", "label_id": "$label:news" }]),
            ),
        );
        let AiChange::AddFilter { rule_json } = &change else { panic!("{change:?}") };
        let shown = rule(rule_json);
        assert_eq!(
            (shown.name.as_str(), shown.match_all, shown.stop_processing, shown.enabled),
            ("Newsletters", false, true, true)
        );
        assert_eq!(shown.actions[0], J::parse(r#"{"type":"move","value":"Work","mailboxId":"work"}"#).unwrap());
        assert_eq!(shown.actions[1], J::parse(r#"{"type":"add_label","value":"news"}"#).unwrap());
        assert!(calls(&fake).is_empty(), "a suggestion writes nothing");
        // It stops later rules: its card asks to be read with care.
        assert_eq!(changes::risk(&change), AiRisk::Confirm);

        let applied = changes::apply(&fake, &fake, &change);
        assert!(applied.result.as_ref().unwrap().can_undo);
        let rules = written(&fake);
        assert_eq!(rules.len(), 2);
        assert_eq!(rules[1].name, "Newsletters");
        assert!(!rules[1].id.is_empty());
        // Tried again (an answer that did not come): the rule is there already, nothing is added.
        let calls_before = calls(&fake).len();
        assert!(!changes::apply(&fake, &fake, &change).result.unwrap().can_undo);
        assert_eq!((written(&fake).len(), calls(&fake).len()), (2, calls_before));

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
        // A label only by an id a filter can set, of a label the user has.
        for id in ["todo", "$label:", "$label:nope"] {
            let said = refused(&fake, K::AddFilter, add_args(json!([{ "type": "add_label", "label_id": id }])));
            assert_eq!(said, NOT_A_FILTER_LABEL, "{id}");
        }
        // Not inside Trash either.
        let mut inside = folder_in("deep", "Old", "bin");
        inside.role = None;
        fake.folders.borrow_mut().push(inside);
        let said = refused(&fake, K::AddFilter, add_args(json!([{ "type": "copy", "folder_id": "deep" }])));
        assert_eq!(said, MOVE_KEPT_OUT);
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
        assert!(matches!(applied.undo, Some(Undo::Away { ref before, .. }) if before.is_enabled));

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
            suggest(&fake, K::RenameFolder, json!({ "folder_id": "work", "name": "Jobs" })),
            suggest(&fake, K::MoveFolder, json!({ "folder_id": "work", "parent_id": "arch" })),
            suggest(&fake, K::FolderNotifications, json!({ "folder_id": "work", "on": true })),
            suggest(&fake, K::DeleteLabel, json!({ "label_id": "todo" })),
            suggest(&fake, K::RemoveFilter, json!({ "rule_id": "a1" })),
        ];
        let origin = Origin { service_id: "s".into(), base_url: "https://ai.example.test".into(), model: "m".into() };
        let mut chat = Chat::new("c", "acc");
        chat.origin = Some(origin.clone());
        chat.auto = Some(origin);
        assert!(chat.automatic());
        for change in kinds {
            assert!(is_own(&change));
            assert!(!changes::automatic(&change, AiRisk::Change), "{change:?}");
            assert!(!changes::automatic(&change, changes::risk(&change)), "{change:?}");
            let proposal = changes::proposal("1".into(), change);
            assert!(!proposal.can_auto, "{proposal:?}");
            assert!(!chat.applies_itself(&proposal), "{proposal:?}");
        }
        assert!(calls(&fake).is_empty());
    }

    const STARS: &str = r#"{"id":"b2","name":"Stars","enabled":true,"matchType":"all","conditions":[{"field":"subject","comparator":"contains","value":"urgent"}],"actions":[{"type":"star"}],"stopProcessing":false}"#;

    fn empty_folder(fake: &Fake, id: &str, name: &str, parent: Option<&str>) {
        let mut f = super::super::tools::fake::folder(id, name, None);
        f.parent_id = parent.map(str::to_string);
        f.total_emails = 0;
        f.unread_emails = 0;
        fake.folders.borrow_mut().push(f);
    }

    fn folder_now(fake: &Fake, id: &str) -> Mailbox {
        fake.folders.borrow().iter().find(|f| f.id == id).cloned().expect("a folder of the fake")
    }

    fn ids_now(fake: &Fake) -> Vec<String> {
        written(fake).iter().map(|r| r.id.clone()).collect()
    }

    #[test]
    fn a_folder_is_renamed_and_moved_and_put_back_while_unchanged() {
        let fake = Fake::new();
        empty_folder(&fake, "tax", "Taxes", Some("work"));
        let rename = suggest(&fake, K::RenameFolder, json!({ "folder_id": "work", "name": " Jobs " }));
        assert_eq!(
            rename,
            AiChange::RenameFolder {
                mailbox_id: "work".into(),
                before: "Work".into(),
                name: "Jobs".into(),
                parent_name: String::new()
            }
        );
        assert_eq!(changes::risk(&rename), AiRisk::Change);
        assert!(calls(&fake).is_empty(), "a suggestion writes nothing");
        // Changed elsewhere before the tap: not applied.
        fake.folders.borrow_mut().iter_mut().find(|f| f.id == "work").unwrap().name = "Other".into();
        assert_eq!(message_of(&changes::apply(&fake, &fake, &rename).result), FOLDER_CHANGED);
        fake.folders.borrow_mut().iter_mut().find(|f| f.id == "work").unwrap().name = "Work".into();
        let applied = changes::apply(&fake, &fake, &rename);
        assert!(applied.result.as_ref().unwrap().can_undo);
        assert_eq!(calls(&fake), vec![Call::RenameFolder("work".into(), "Jobs".into())]);
        // Tried again: it has that name already, nothing is written.
        assert!(!changes::apply(&fake, &fake, &rename).result.unwrap().can_undo);
        assert_eq!(calls(&fake).len(), 1);
        changes::undo(&fake, applied.undo.as_ref().unwrap()).unwrap();
        assert_eq!(folder_now(&fake, "work").name, "Work");

        let up = suggest(&fake, K::MoveFolder, json!({ "folder_id": "tax" }));
        assert_eq!(
            up,
            AiChange::MoveFolder {
                mailbox_id: "tax".into(),
                name: "Taxes".into(),
                from_parent_id: Some("work".into()),
                from_parent_name: "Work".into(),
                parent_id: None,
                parent_name: String::new(),
            }
        );
        let applied = changes::apply(&fake, &fake, &up);
        assert_eq!(folder_now(&fake, "tax").parent_id, None);
        // Moved elsewhere since: the Undo leaves it alone.
        fake.folders.borrow_mut().iter_mut().find(|f| f.id == "tax").unwrap().parent_id = Some("arch".into());
        assert!(changes::undo(&fake, applied.undo.as_ref().unwrap()).is_err());
        fake.folders.borrow_mut().iter_mut().find(|f| f.id == "tax").unwrap().parent_id = None;
        changes::undo(&fake, applied.undo.as_ref().unwrap()).unwrap();
        assert_eq!(folder_now(&fake, "tax").parent_id.as_deref(), Some("work"));
    }

    #[test]
    fn folders_with_a_role_and_moves_into_trash_are_refused() {
        let fake = Fake::new();
        empty_folder(&fake, "tax", "Taxes", Some("work"));
        empty_folder(&fake, "old", "Old", None);
        for id in ["in", "arch", "bin", "junk", "dr"] {
            assert_eq!(refused(&fake, K::RenameFolder, json!({ "folder_id": id, "name": "X" })), ROLE_FOLDER, "{id}");
            assert_eq!(refused(&fake, K::MoveFolder, json!({ "folder_id": id, "parent_id": "work" })), ROLE_FOLDER);
            assert_eq!(refused(&fake, K::DeleteFolder, json!({ "folder_id": id })), ROLE_FOLDER);
        }
        // Sent too, and any other role the server gives.
        fake.folders.borrow_mut().push(super::super::tools::fake::folder("sent", "Sent", Some("sent")));
        assert_eq!(refused(&fake, K::RenameFolder, json!({ "folder_id": "sent", "name": "X" })), ROLE_FOLDER);
        assert_eq!(refused(&fake, K::RenameFolder, json!({ "folder_id": "work", "name": "Work" })), SAME_NAME);
        assert_eq!(refused(&fake, K::RenameFolder, json!({ "folder_id": "nope", "name": "X" })), NO_FOLDER);
        assert!(refused(&fake, K::RenameFolder, json!({ "folder_id": "work", "name": "old" })).contains("already"));
        assert!(refused(&fake, K::RenameFolder, json!({ "folder_id": "work", "name": "a/b" })).contains("slash"));
        for into in ["bin", "junk", "dr"] {
            let said = refused(&fake, K::MoveFolder, json!({ "folder_id": "old", "parent_id": into }));
            assert_eq!(said, INTO_KEPT_OUT, "{into}");
        }
        // Not inside a folder that is in the Trash either.
        let mut binned = super::super::tools::fake::folder("binned", "Binned", None);
        binned.parent_id = Some("bin".into());
        fake.folders.borrow_mut().push(binned);
        assert_eq!(refused(&fake, K::MoveFolder, json!({ "folder_id": "old", "parent_id": "binned" })), INTO_KEPT_OUT);
        assert!(refused(&fake, K::MoveFolder, json!({ "folder_id": "work", "parent_id": "tax" })).contains("itself"));
        assert_eq!(refused(&fake, K::MoveFolder, json!({ "folder_id": "tax", "parent_id": "work" })), ALREADY_THERE);
        assert_eq!(refused(&fake, K::MoveFolder, json!({ "folder_id": "old" })), ALREADY_THERE);
        assert_eq!(refused(&fake, K::MoveFolder, json!({ "folder_id": "old", "parent_id": "nope" })), NO_FOLDER);
        // A card changed on its way back is checked again at the tap.
        let forged = AiChange::MoveFolder {
            mailbox_id: "old".into(),
            name: "Old".into(),
            from_parent_id: None,
            from_parent_name: String::new(),
            parent_id: Some("bin".into()),
            parent_name: "Trash".into(),
        };
        assert_eq!(message_of(&changes::apply(&fake, &fake, &forged).result), INTO_KEPT_OUT);
        let forged = AiChange::RenameFolder {
            mailbox_id: "in".into(),
            before: "Inbox".into(),
            name: "X".into(),
            parent_name: String::new(),
        };
        assert_eq!(message_of(&changes::apply(&fake, &fake, &forged).result), ROLE_FOLDER);
        assert!(calls(&fake).is_empty());
    }

    #[test]
    fn only_an_empty_folder_is_deleted_and_only_by_its_own_tap() {
        let fake = Fake::new();
        empty_folder(&fake, "old", "Old", Some("work"));
        empty_folder(&fake, "box", "Box", None);
        empty_folder(&fake, "inner", "Inner", Some("box"));
        assert_eq!(refused(&fake, K::DeleteFolder, json!({ "folder_id": "work" })), HAS_FOLDERS);
        assert_eq!(refused(&fake, K::DeleteFolder, json!({ "folder_id": "box" })), HAS_FOLDERS);
        fake.folders.borrow_mut().retain(|f| f.id != "old");
        assert_eq!(refused(&fake, K::DeleteFolder, json!({ "folder_id": "work" })), NOT_EMPTY);
        assert_eq!(refused(&fake, K::DeleteFolder, json!({ "folder_id": "nope" })), NO_FOLDER);
        empty_folder(&fake, "old", "Old", Some("work"));
        // A rule that files into it, by id or by path: the folder stays.
        let into = |action: &str| {
            format!(
                r#"{{"id":"c3","name":"Into","enabled":false,"matchType":"all","conditions":[{{"field":"from","comparator":"contains","value":"x"}}],"actions":[{action}],"stopProcessing":false}}"#
            )
        };
        with_rules(&fake, &[&into(r#"{"type":"move","value":"Somewhere","mailboxId":"old"}"#)]);
        assert_eq!(refused(&fake, K::DeleteFolder, json!({ "folder_id": "old" })), FOLDER_IN_FILTER);
        with_rules(&fake, &[&into(r#"{"type":"copy","value":"work/OLD"}"#)]);
        assert_eq!(refused(&fake, K::DeleteFolder, json!({ "folder_id": "old" })), FOLDER_IN_FILTER);
        // No filters on this server: nothing names it.
        *fake.filters.borrow_mut() = None;
        let delete = suggest(&fake, K::DeleteFolder, json!({ "folder_id": "old" }));
        assert_eq!(
            delete,
            AiChange::DeleteFolder {
                mailbox_id: "old".into(),
                name: "Old".into(),
                parent_id: Some("work".into()),
                parent_name: "Work".into()
            }
        );
        assert_eq!(changes::risk(&delete), AiRisk::Confirm);
        assert!(!changes::automatic(&delete, AiRisk::Change));
        // Mail came in since: the tap is refused before anything is written.
        fake.folders.borrow_mut().iter_mut().find(|f| f.id == "old").unwrap().total_emails = 1;
        assert_eq!(message_of(&changes::apply(&fake, &fake, &delete).result), NOT_EMPTY);
        assert!(calls(&fake).is_empty());
        fake.folders.borrow_mut().iter_mut().find(|f| f.id == "old").unwrap().total_emails = 0;
        let applied = changes::apply(&fake, &fake, &delete);
        assert!(applied.result.as_ref().unwrap().can_undo);
        assert_eq!(calls(&fake), vec![Call::DeleteFolder("old".into())]);
        // Tried again: gone is deleted.
        assert!(!changes::apply(&fake, &fake, &delete).result.unwrap().can_undo);
        // The Undo makes an empty folder of that name in that place again.
        changes::undo(&fake, applied.undo.as_ref().unwrap()).unwrap();
        assert_eq!(calls(&fake).last(), Some(&Call::NewFolder("Old".into(), Some("work".into()))));
    }

    #[test]
    fn folder_notifications_are_switched_and_switched_back() {
        let fake = Fake::new();
        let on = suggest(&fake, K::FolderNotifications, json!({ "folder_id": "work", "on": true }));
        assert_eq!(on, AiChange::FolderNotify { mailbox_id: "work".into(), name: "Work".into(), on: true });
        assert_eq!(changes::risk(&on), AiRisk::Change);
        let applied = changes::apply(&fake, &fake, &on);
        assert!(folder_now(&fake, "work").notify);
        assert_eq!(calls(&fake), vec![Call::FolderNotify("work".into(), true)]);
        assert!(!changes::apply(&fake, &fake, &on).result.unwrap().can_undo, "already so");
        changes::undo(&fake, applied.undo.as_ref().unwrap()).unwrap();
        assert!(!folder_now(&fake, "work").notify);

        for on in [true, false] {
            assert_eq!(refused(&fake, K::FolderNotifications, json!({ "folder_id": "in", "on": on })), INBOX_ALWAYS);
        }
        for id in ["bin", "junk", "dr"] {
            let said = refused(&fake, K::FolderNotifications, json!({ "folder_id": id, "on": true }));
            assert_eq!(said, NEVER_NOTIFIES, "{id}");
        }
        assert!(refused(&fake, K::FolderNotifications, json!({ "folder_id": "work", "on": false })).contains("already"));
        assert_eq!(
            refused(&fake, K::FolderNotifications, json!({ "folder_id": "work" })),
            "the argument 'on' is missing"
        );
        // The Archive is no quiet folder: it may notify.
        suggest(&fake, K::FolderNotifications, json!({ "folder_id": "arch", "on": true }));
    }

    #[test]
    fn a_label_is_taken_off_the_list_and_put_back() {
        let fake = Fake::new();
        let delete = suggest(&fake, K::DeleteLabel, json!({ "label_id": "todo" }));
        assert_eq!(delete, AiChange::DeleteLabel { label_id: "todo".into(), name: "To do".into() });
        assert_eq!(changes::risk(&delete), AiRisk::Confirm);
        assert_eq!(refused(&fake, K::DeleteLabel, json!({ "label_id": "nope" })), NO_SUCH_LABEL);
        let applied = changes::apply(&fake, &fake, &delete);
        assert_eq!(calls(&fake), vec![Call::DeleteLabel("todo".into())]);
        assert!(fake.labels.borrow().is_empty());
        // Gone already: nothing more to do.
        assert!(!changes::apply(&fake, &fake, &delete).result.unwrap().can_undo);
        changes::undo(&fake, applied.undo.as_ref().unwrap()).unwrap();
        assert_eq!(fake.labels.borrow()[0], Label { id: "todo".into(), name: "To do".into() });

        // A label a filter rule puts on mail stays.
        fake.labels.borrow_mut().push(Label { id: "$label:news".into(), name: "news".into() });
        let labeled = SORT
            .replace(r#"{"type":"move","value":"Work","mailboxId":"work"}"#, r#"{"type":"add_label","value":"news"}"#);
        with_rules(&fake, &[&labeled]);
        assert_eq!(refused(&fake, K::DeleteLabel, json!({ "label_id": "$label:news" })), LABEL_IN_FILTER);
        let forged = AiChange::DeleteLabel { label_id: "$label:news".into(), name: "news".into() };
        assert_eq!(message_of(&changes::apply(&fake, &fake, &forged).result), LABEL_IN_FILTER);
    }

    #[test]
    fn a_rule_is_moved_only_while_the_order_is_as_suggested() {
        let fake = Fake::new();
        with_rules(&fake, &[SORT, STARS]);
        let down = suggest(&fake, K::MoveFilter, json!({ "rule_id": "a1", "position": 2 }));
        let AiChange::MoveFilter { rule_id, order, from, position, .. } = &down else { panic!("{down:?}") };
        assert_eq!((rule_id.as_str(), order.clone(), *from, *position), ("a1", vec!["a1".into(), "b2".into()], 1, 2));
        assert_eq!(changes::risk(&down), AiRisk::Change);
        assert!(calls(&fake).is_empty());
        let applied = changes::apply(&fake, &fake, &down);
        assert_eq!(ids_now(&fake), ["b2", "a1"]);
        // Tried again: it is there already.
        let before = calls(&fake).len();
        assert!(!changes::apply(&fake, &fake, &down).result.unwrap().can_undo);
        assert_eq!(calls(&fake).len(), before);
        changes::undo(&fake, applied.undo.as_ref().unwrap()).unwrap();
        assert_eq!(ids_now(&fake), ["a1", "b2"]);

        assert_eq!(refused(&fake, K::MoveFilter, json!({ "rule_id": "a1", "position": 1 })), SAME_PLACE);
        for bad in [0, 3] {
            let said = refused(&fake, K::MoveFilter, json!({ "rule_id": "a1", "position": bad }));
            assert_eq!(said, "the argument 'position' must be between 1 and 2");
        }
        assert_eq!(refused(&fake, K::MoveFilter, json!({ "rule_id": "a1" })), "the argument 'position' is missing");
        assert_eq!(refused(&fake, K::MoveFilter, json!({ "rule_id": "zz", "position": 1 })), NO_RULE);
        // A rule added since the suggestion: the order is not the one shown.
        with_rules(&fake, &[SORT, STARS, FORWARDS]);
        assert_eq!(message_of(&changes::apply(&fake, &fake, &down).result), CHANGED);
        // Nor is a rule that sends or deletes moved at all.
        assert_eq!(refused(&fake, K::MoveFilter, json!({ "rule_id": "f1", "position": 1 })), NOT_SAFE_NOW);
    }

    #[test]
    fn a_stopping_rule_is_not_moved_past_an_unsafe_one() {
        let fake = Fake::new();
        let stopper = SORT.replace("\"stopProcessing\":false", "\"stopProcessing\":true");
        let forwards_on = FORWARDS.replace("\"enabled\":false", "\"enabled\":true");
        with_rules(&fake, &[&stopper, &forwards_on, STARS]);
        for position in [2, 3] {
            let said = refused(&fake, K::MoveFilter, json!({ "rule_id": "a1", "position": position }));
            assert_eq!(said, MOVE_OPENS, "{position}");
        }
        // Moved earlier, a safe rule only passes the rules that now see less.
        suggest(&fake, K::MoveFilter, json!({ "rule_id": "b2", "position": 1 }));
        // With the unsafe rule off, the stopper may go later ...
        with_rules(&fake, &[&stopper, FORWARDS, STARS]);
        let down = suggest(&fake, K::MoveFilter, json!({ "rule_id": "a1", "position": 3 }));
        // ... unless it was switched on meanwhile: checked again at the tap.
        with_rules(&fake, &[&stopper, &forwards_on, STARS]);
        assert_eq!(message_of(&changes::apply(&fake, &fake, &down).result), MOVE_OPENS);
        // A stopper that does not stop (off) may pass it.
        let off = stopper.replace("\"enabled\":true", "\"enabled\":false");
        with_rules(&fake, &[&off, &forwards_on, STARS]);
        suggest(&fake, K::MoveFilter, json!({ "rule_id": "a1", "position": 3 }));
        assert!(calls(&fake).is_empty());
    }

    #[test]
    fn a_rule_is_removed_only_by_its_own_tap_and_never_one_that_shields() {
        let fake = Fake::new();
        with_rules(&fake, &[SORT, STARS]);
        let remove = suggest(&fake, K::RemoveFilter, json!({ "rule_id": "b2" }));
        assert_eq!(remove, AiChange::RemoveFilter { rule_id: "b2".into(), rule_json: json_of(&rule(STARS)) });
        assert_eq!(changes::risk(&remove), AiRisk::Confirm);
        assert!(!changes::automatic(&remove, AiRisk::Change));
        let applied = changes::apply(&fake, &fake, &remove);
        assert_eq!(ids_now(&fake), ["a1"]);
        // Gone already: nothing more is written.
        let before = calls(&fake).len();
        assert!(!changes::apply(&fake, &fake, &remove).result.unwrap().can_undo);
        assert_eq!(calls(&fake).len(), before);
        changes::undo(&fake, applied.undo.as_ref().unwrap()).unwrap();
        assert_eq!(ids_now(&fake), ["a1", "b2"]);

        // Changed since the suggestion: not removed.
        fake.filters.borrow_mut().as_mut().unwrap().rules[1].name = "Renamed".into();
        assert_eq!(message_of(&changes::apply(&fake, &fake, &remove).result), CHANGED);

        let stopper = SORT.replace("\"stopProcessing\":false", "\"stopProcessing\":true");
        let forwards_on = FORWARDS.replace("\"enabled\":false", "\"enabled\":true");
        with_rules(&fake, &[&stopper, &forwards_on, TRASHES]);
        assert_eq!(refused(&fake, K::RemoveFilter, json!({ "rule_id": "a1" })), OPENS_LATER);
        for id in ["f1", "t1"] {
            assert_eq!(refused(&fake, K::RemoveFilter, json!({ "rule_id": id })), NOT_SAFE_NOW);
        }
        let forged = AiChange::RemoveFilter { rule_id: "f1".into(), rule_json: forwards_on.clone() };
        assert_eq!(message_of(&changes::apply(&fake, &fake, &forged).result), NOT_SAFE_NOW);
        // The part another tool wrote counts as unsafe too.
        with_rules(&fake, &[&stopper]);
        fake.filters.borrow_mut().as_mut().unwrap().external = true;
        assert_eq!(refused(&fake, K::RemoveFilter, json!({ "rule_id": "a1" })), OPENS_LATER);
        fake.filters.borrow_mut().as_mut().unwrap().blocked = Some(BLOCKED_OPAQUE);
        assert_eq!(refused(&fake, K::RemoveFilter, json!({ "rule_id": "a1" })), BLOCKED_OPAQUE);
        assert_eq!(refused(&fake, K::MoveFilter, json!({ "rule_id": "a1", "position": 1 })), BLOCKED_OPAQUE);
    }

    #[test]
    fn a_rule_that_stops_unsafe_later_rules_is_not_loosened() {
        let fake = Fake::new();
        let stopper = SORT.replace("\"stopProcessing\":false", "\"stopProcessing\":true");
        let forwards_on = FORWARDS.replace("\"enabled\":false", "\"enabled\":true");
        with_rules(&fake, &[&stopper, &forwards_on]);
        assert_eq!(refused(&fake, K::ToggleFilter, json!({ "rule_id": "a1", "on": false })), OPENS_LATER);
        assert_eq!(refused(&fake, K::ChangeFilter, any_mail_star("a1")), OPENS_LATER);
        // With the later rule off, it may.
        with_rules(&fake, &[&stopper, FORWARDS]);
        let off = suggest(&fake, K::ToggleFilter, json!({ "rule_id": "a1", "on": false }));
        // ... unless the later rule was switched on meanwhile: checked again at the tap.
        with_rules(&fake, &[&stopper, &forwards_on]);
        assert_eq!(message_of(&changes::apply(&fake, &fake, &off).result), OPENS_LATER);
        // A switch whose rule changed since the card is refused.
        with_rules(&fake, &[SORT]);
        let off = suggest(&fake, K::ToggleFilter, json!({ "rule_id": "a1", "on": false }));
        fake.filters.borrow_mut().as_mut().unwrap().rules[0].name = "Renamed".into();
        assert_eq!(message_of(&changes::apply(&fake, &fake, &off).result), CHANGED);
        assert!(calls(&fake).is_empty());
    }

    #[test]
    fn the_away_card_asks_with_care_and_holds_no_links() {
        let fake = Fake::new();
        let away = suggest(&fake, K::SetAway, json!({ "text": "Away until Monday." }));
        assert_eq!(changes::risk(&away), AiRisk::Confirm);
        for text in ["See https://x.test", "www.x.test", "mail mailto:a@x.test", "HTTP://X"] {
            assert_eq!(refused(&fake, K::SetAway, json!({ "text": text })), NO_LINKS, "{text}");
        }
        assert_eq!(refused(&fake, K::SetAway, json!({ "text": "x", "subject": "see www.x.test" })), NO_LINKS);
        assert!(refused(&fake, K::SetAway, json!({ "text": "x".repeat(1_001) })).contains("1,000"));
        // Undo only while the server still has what the card set.
        let applied = changes::apply(&fake, &fake, &away);
        fake.away.borrow_mut().text = "Changed elsewhere.".into();
        let undone = changes::undo(&fake, applied.undo.as_ref().unwrap());
        assert!(matches!(undone, Err(Error::Invalid { ref msg }) if msg == AWAY_CHANGED), "{undone:?}");
    }

    #[test]
    fn a_label_of_the_chat_is_one_a_filter_can_set_and_errors_at_the_tap_say_nothing_of_the_rule() {
        assert_eq!(label_id_for("receipts"), "$label:receipts");
        assert_eq!(label_id_for("Receipts"), labels::keyword_for("Receipts"));
        let fake = Fake::new();
        let label = suggest(&fake, K::CreateLabel, json!({ "name": "receipts" }));
        changes::apply(&fake, &fake, &label).result.unwrap();
        assert!(fake.labels.borrow().iter().any(|l| l.id == "$label:receipts"));
        // Now a filter can set it.
        suggest(&fake, K::AddFilter, add_args(json!([{ "type": "add_label", "label_id": "$label:receipts" }])));

        let secret = Error::invalid("The rule \"Newsletters\" needs the Sieve extension \"copy\"");
        assert_eq!(at_tap(secret).to_string(), Error::invalid(NOT_SAVED).to_string());
        assert_eq!(at_tap(Error::temporary("503 from host")).to_string(), Error::temporary(OFFLINE_AT_TAP).to_string());
        assert_eq!(at_tap(Error::invalid(CHANGED)).to_string(), Error::invalid(CHANGED).to_string());
    }

    #[test]
    fn a_hand_written_part_after_the_rules_counts_as_unsafe() {
        let fake = Fake::new();
        let stopper = SORT.replace("\"stopProcessing\":false", "\"stopProcessing\":true");
        with_rules(&fake, &[&stopper]);
        fake.filters.borrow_mut().as_mut().unwrap().external = true;
        assert_eq!(refused(&fake, K::ToggleFilter, json!({ "rule_id": "a1", "on": false })), OPENS_LATER);
        assert_eq!(refused(&fake, K::ChangeFilter, any_mail_star("a1")), OPENS_LATER);
        // A rule that does not stop the others may be switched off.
        with_rules(&fake, &[SORT]);
        fake.filters.borrow_mut().as_mut().unwrap().external = true;
        suggest(&fake, K::ToggleFilter, json!({ "rule_id": "a1", "on": false }));
    }

    #[test]
    fn an_away_message_saved_without_its_filter_step_is_done_with_undo_and_says_so() {
        let fake = Fake::new();
        let away = suggest(&fake, K::SetAway, json!({ "text": "Away." }));
        fake.away_notice.set(Some(FILTERS_NOT_BACK));
        let applied = changes::apply(&fake, &fake, &away);
        let result = applied.result.unwrap();
        assert!(result.can_undo && result.notice == FILTERS_NOT_BACK, "{result:?}");
        assert!(applied.undo.is_some());
        // The undo's own filter step is said too.
        let undone = changes::undo(&fake, applied.undo.as_ref().unwrap());
        assert!(matches!(undone, Err(Error::Temporary { ref msg }) if msg == FILTERS_NOT_BACK), "{undone:?}");
        // A retry when it is already so still puts the filters right (and has nothing to take back).
        fake.away_notice.set(None);
        changes::apply(&fake, &fake, &away).result.unwrap();
        let before = calls(&fake).len();
        let again = changes::apply(&fake, &fake, &suggest(&fake, K::SetAway, json!({ "text": "Away." })));
        assert!(!again.result.unwrap().can_undo);
        assert_eq!(calls(&fake).len(), before + 1, "the keep-filters step ran");
    }
}
