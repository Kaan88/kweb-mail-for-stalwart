//! Changes of the chat that act on mail beyond filing it, or answer for the user: answering an
//! invitation (a reply goes to the organiser), reporting spam and marking mail not spam, blocking a
//! sender (a filter rule), leaving a mailing list (a request goes out), moving mail to the Trash,
//! deleting mail in the Trash or Junk for good, and marking a whole folder read. Each is a Confirm
//! card that says what is sent or removed and to whom, done only by its own tap: never automatic,
//! never in a batch. Each uses the app's own path (`respond_to_event`, `report_spam`, the filter
//! editor's rules, `unsubscribe`, the Trash action, the Destroy action, the folder's "Mark all
//! read") and is checked again at the tap against what the card showed. Own account only. No
//! network code here.

use serde_json::Value;

use super::{
    abilities,
    changes::{ids_arg, message_ref, movable, role_of, Applied, ListWay, Undo, Writer},
    tasks::{other_zone, shown},
    tools::{id_arg, text_arg, Env, Look, MESSAGES_PER_CHANGE, NO_FOLDER, NO_MESSAGE},
};
use crate::{
    filters::bulwark::{store::rules_to_json, Rule},
    model::{Action, AiApplied, AiChange, AiMessageRef, AiToolKind, EventDetail, Mailbox, MessageHeader},
    Error, Result,
};

const NO_EVENT: &str = "there is no such calendar entry; use an id from list_events";
const NOT_INVITED: &str = "that entry is not an invitation from someone else; there is nobody to answer";
const BAD_ANSWER: &str = "the argument 'answer' must be accept, maybe or decline";
const SAME_ANSWER: &str = "that is the answer already";
const REPEATS: &str = "the assistant answers a whole invitation only; that one repeats";
pub(crate) const CHANGED: &str = "it changed since it was suggested";
const NO_TRASH: &str = "the account has no Trash folder";
const NO_JUNK: &str = "the account has no Junk folder";
const NO_INBOX: &str = "the account has no Inbox";
const NOT_IN_JUNK: &str = "only mail in Junk can be marked as not spam";
const NO_UNREAD: &str = "there is no unread mail in that folder";
const MORE_UNREAD: &str = "more unread mail arrived in that folder since it was suggested";
const NOT_BINNED: &str =
    "only mail in the Trash or Junk can be deleted for good; suggest move_to_trash first for any other message";
const TOO_MANY_TO_DESTROY: &str = "at most 20 messages can be deleted for good in one suggestion";
/// The most messages one card deletes for good.
pub(crate) const DESTROY_MOST: usize = 20;
const IN_TRASH: &str = "one of these messages is in the Trash already";
const NO_SENDER: &str = "that message has no sender address to block";
const OWN_ADDRESS: &str = "that is one of the user's own addresses; blocking it would send their own mail to the Trash";
const NO_LIST: &str = "this message offers no way to leave its list that the app can use (only a web page, or none)";
const LIST_IN_JUNK: &str =
    "mail in Junk or the Trash is not answered: leaving its list would tell the sender the address works";
const FOREIGN: &str = "another program's filters are running; the assistant does not switch them off";
const ODD_MAIL: &str = "the list asks for a mail the assistant does not send (a long text or one with a link); leave it from the message itself";
/// The longest text of an unsubscribe mail the assistant sends.
const MAIL_BODY_CHARS: usize = 200;
/// Shown when the rule was written but the filters could not be switched on.
pub(crate) const BLOCK_NOT_READ: &str =
    "The sender's rule was saved, but the filters could not be read back to keep a copy for Undo. Check it in the mail \
     filters.";
pub(crate) const BLOCK_NOT_RUNNING: &str =
    "The sender's rule was added, but the filters could not be switched on, so it blocks nothing yet. Switch them on in \
     the mail filters, or take it back.";

fn refuse<T>(sentence: &str) -> Result<T> {
    Err(Error::invalid(sentence))
}

/// Whether a change is one of this file's: all of them are done one at a time, on their own tap.
pub fn is_own(change: &AiChange) -> bool {
    matches!(
        change,
        AiChange::AnswerInvitation { .. }
            | AiChange::ReportSpam { .. }
            | AiChange::BlockSender { .. }
            | AiChange::Unsubscribe { .. }
            | AiChange::MoveToTrash { .. }
            | AiChange::MarkFolderRead { .. }
            | AiChange::NotSpam { .. }
            | AiChange::DeleteForever { .. }
    )
}

/// "accept", "maybe", "decline" as JSCalendar has them.
fn answer_of(text: &str) -> Option<&'static str> {
    match text.trim().to_ascii_lowercase().as_str() {
        "accept" | "accepted" | "yes" => Some("accepted"),
        "maybe" | "tentative" => Some("tentative"),
        "decline" | "declined" | "no" => Some("declined"),
        _ => None,
    }
}

/// The organiser of an invitation the user is a guest on, as the card names them: the address the
/// reply goes to first, then the name.
fn organiser_of(detail: &EventDetail) -> Option<String> {
    detail.participants.iter().find(|p| p.is_organizer && !p.is_me).map(|p| match (p.email.trim(), p.name.trim()) {
        (email, "") => email.to_string(),
        ("", name) => name.to_string(),
        (email, name) => format!("{email} ({name})"),
    })
}

/// What of an invitation the card shows and the tap checks again: title, time, length, zone.
fn when_of(detail: &EventDetail, env: &Env<'_>) -> (String, String, bool, u64, Option<String>) {
    let i = &detail.input;
    (shown(&i.title), i.start.clone(), i.all_day, i.duration_secs, other_zone(i, env))
}

/// The headers of the messages named, from the cache.
fn headers(look: &Look<'_>, ids: &[String]) -> Result<Vec<MessageHeader>> {
    ids.iter().map(|id| look.header(id)?.ok_or_else(|| Error::invalid(NO_MESSAGE))).collect()
}

fn folder_with_role<'a>(folders: &'a [Mailbox], role: &str) -> Option<&'a Mailbox> {
    folders.iter().find(|f| role_of(f).as_deref() == Some(role))
}

/// The host of an https address, for a card (the rest may carry the user's identity).
fn host_of(url: &str) -> Option<String> {
    url::Url::parse(url).ok().and_then(|u| u.host_str().map(str::to_string))
}

/// In the Trash or Junk and in no other folder: only such mail is deleted for good.
pub(crate) fn binned(header: &MessageHeader, folders: &[Mailbox]) -> bool {
    !header.mailbox_ids.is_empty()
        && header
            .mailbox_ids
            .iter()
            .all(|m| folders.iter().any(|f| &f.id == m && matches!(role_of(f).as_deref(), Some("junk" | "trash"))))
}

/// In Junk and in no other folder: only such mail is marked not spam.
fn only_in(header: &MessageHeader, folder: &Mailbox) -> bool {
    header.mailbox_ids.as_slice() == std::slice::from_ref(&folder.id)
}

fn in_junk_or_trash(header: &MessageHeader, folders: &[Mailbox]) -> bool {
    header
        .mailbox_ids
        .iter()
        .any(|m| folders.iter().any(|f| &f.id == m && matches!(role_of(f).as_deref(), Some("junk" | "trash"))))
}

/// The way out of a list as the card shows it. A mail with a long text or a link is not sent.
pub(crate) fn list_way(options: &crate::unsubscribe::Options) -> Result<ListWay> {
    let way = ListWay {
        one_click_host: options.one_click.as_deref().and_then(host_of),
        mail_to: options.mail.as_ref().map(|m| m.to.clone()),
        mail_subject: options.mail.as_ref().map(|m| m.subject.clone()),
        mail_body: options.mail.as_ref().map(|m| m.body.clone()),
    };
    if let Some(body) = &way.mail_body {
        let text = format!("{} {body}", way.mail_subject.as_deref().unwrap_or("")).to_lowercase();
        let link = ["http:", "https:", "www.", "mailto:"].iter().any(|l| text.contains(l));
        if body.chars().count() > MAIL_BODY_CHARS || link {
            // That mail is not sent; the one-click way, if there is one, stays.
            if way.one_click_host.is_none() {
                return refuse(ODD_MAIL);
            }
            return Ok(ListWay { mail_to: None, mail_subject: None, mail_body: None, ..way });
        }
    }
    Ok(way)
}

/// How many rules start running when the filters are switched on with a block: None when they
/// run already.
fn starts_with_block(scripts: &super::changes::Scripts, rules: &[Rule]) -> Option<u32> {
    (!filters_run(scripts)).then_some(rules.iter().filter(|r| r.enabled).count() as u32)
}

fn filters_run(scripts: &super::changes::Scripts) -> bool {
    scripts.active.is_some() && scripts.active == scripts.filters
}

/// Another program's script runs (not the filters, not the away message): switching the filters
/// on would stop it.
fn foreign_runs(scripts: &super::changes::Scripts) -> bool {
    scripts.active.is_some() && scripts.active != scripts.filters && scripts.active != scripts.vacation
}

pub(super) fn propose(look: &Look<'_>, env: &Env<'_>, kind: AiToolKind, args: &Value) -> Result<AiChange> {
    match kind {
        AiToolKind::AnswerInvitation => {
            let id = id_arg(args, "event_id")?;
            let answer =
                answer_of(text_arg(args, "answer")?.unwrap_or("")).ok_or_else(|| Error::invalid(BAD_ANSWER))?;
            let detail = look.event(&id, None).map_err(|e| match e {
                Error::Invalid { .. } => Error::invalid(NO_EVENT),
                other => other,
            })?;
            let organiser = organiser_of(&detail).ok_or_else(|| Error::invalid(NOT_INVITED))?;
            if !detail.participants.iter().any(|p| p.is_me) {
                return refuse(NOT_INVITED);
            }
            if detail.input.repeat.is_some() || detail.has_complex_repeat {
                return refuse(REPEATS);
            }
            if detail.my_status.as_deref() == Some(answer) {
                return refuse(SAME_ANSWER);
            }
            let (title, start, all_day, duration_secs, zone) = when_of(&detail, env);
            Ok(AiChange::AnswerInvitation {
                event_id: id,
                title,
                start,
                all_day,
                zone,
                duration_secs,
                time_zone: detail.input.time_zone.clone(),
                answer: answer.to_string(),
                previous: detail.my_status.clone(),
                organiser,
            })
        }
        AiToolKind::ReportSpam | AiToolKind::MoveToTrash => {
            let ids = ids_arg(args)?;
            let found = headers(look, &ids)?;
            let folders = look.folders()?;
            let (role, missing) = match kind {
                AiToolKind::ReportSpam => ("junk", NO_JUNK),
                _ => ("trash", NO_TRASH),
            };
            let target = folder_with_role(&folders, role).ok_or_else(|| Error::invalid(missing))?;
            for header in &found {
                if header.mailbox_ids.contains(&target.id) {
                    return refuse(if kind == AiToolKind::MoveToTrash {
                        IN_TRASH
                    } else {
                        "one of these messages is in Junk already"
                    });
                }
                // In exactly one folder, and not Trash, Junk or Drafts: so that the Undo can put it back.
                movable(header, &folders)?;
            }
            let messages: Vec<AiMessageRef> = found.iter().map(|h| message_ref(h, &folders)).collect();
            Ok(match kind {
                AiToolKind::ReportSpam => AiChange::ReportSpam { messages },
                _ => AiChange::MoveToTrash { messages },
            })
        }
        AiToolKind::MarkFolderRead => {
            let id = id_arg(args, "folder_id")?;
            let folder = look.folders()?.into_iter().find(|f| f.id == id).ok_or_else(|| Error::invalid(NO_FOLDER))?;
            if folder.unread_emails == 0 {
                return refuse(NO_UNREAD);
            }
            Ok(AiChange::MarkFolderRead {
                mailbox_id: folder.id,
                mailbox_name: folder.name,
                unread: folder.unread_emails,
            })
        }
        AiToolKind::NotSpam => {
            let ids = ids_arg(args)?;
            let found = headers(look, &ids)?;
            let folders = look.folders()?;
            let junk = folder_with_role(&folders, "junk").ok_or_else(|| Error::invalid(NO_JUNK))?;
            folder_with_role(&folders, "inbox").ok_or_else(|| Error::invalid(NO_INBOX))?;
            if !found.iter().all(|h| only_in(h, junk)) {
                return refuse(NOT_IN_JUNK);
            }
            Ok(AiChange::NotSpam { messages: found.iter().map(|h| message_ref(h, &folders)).collect() })
        }
        AiToolKind::DeleteForever => {
            let ids = ids_arg(args)?;
            if ids.len() > DESTROY_MOST {
                return refuse(TOO_MANY_TO_DESTROY);
            }
            let found = headers(look, &ids)?;
            let folders = look.folders()?;
            if !found.iter().all(|h| binned(h, &folders)) {
                return refuse(NOT_BINNED);
            }
            Ok(AiChange::DeleteForever { messages: found.iter().map(|h| message_ref(h, &folders)).collect() })
        }
        AiToolKind::BlockSender => {
            let id = id_arg(args, "message_id")?;
            let header = look.header(&id)?.ok_or_else(|| Error::invalid(NO_MESSAGE))?;
            let address = header.from_email.trim().to_lowercase();
            if address.is_empty() || address.chars().any(char::is_control) || !address.contains('@') {
                return refuse(NO_SENDER);
            }
            if look.own_addresses()?.iter().any(|own| own.trim().eq_ignore_ascii_case(&address)) {
                return refuse(OWN_ADDRESS);
            }
            let folders = look.folders()?;
            let trash = folder_with_role(&folders, "trash").ok_or_else(|| Error::invalid(NO_TRASH))?;
            let rules = look.filters()?;
            if let Some(why) = rules.blocked {
                return refuse(why);
            }
            let scripts = look.filter_scripts()?;
            if foreign_runs(&scripts) {
                return refuse(FOREIGN);
            }
            if blocked_already(&rules.rules, &address, &trash.id) && filters_run(&scripts) {
                return refuse("that sender is blocked already");
            }
            let starts_filters = starts_with_block(&scripts, &rules.rules);
            Ok(AiChange::BlockSender { address, messages: vec![message_ref(&header, &folders)], starts_filters })
        }
        AiToolKind::Unsubscribe => {
            let id = id_arg(args, "message_id")?;
            let header = look.header(&id)?.ok_or_else(|| Error::invalid(NO_MESSAGE))?;
            let folders = look.folders()?;
            if in_junk_or_trash(&header, &folders) {
                return refuse(LIST_IN_JUNK);
            }
            let way = list_way(&look.unsubscribe_options(&id)?)?;
            if way.one_click_host.is_none() && way.mail_to.is_none() {
                return refuse(NO_LIST);
            }
            Ok(AiChange::Unsubscribe {
                messages: vec![message_ref(&header, &folders)],
                one_click_host: way.one_click_host,
                mail_to: way.mail_to,
                mail_subject: way.mail_subject,
                mail_body: way.mail_body,
            })
        }
        _ => refuse("that tool suggests no change"),
    }
}

/// The block rule as the filter editor makes it: From address is exactly this, move to the Trash,
/// stop, also for spam.
fn block_rule(address: &str, trash: &Mailbox, path: &str) -> Result<Rule> {
    let json = serde_json::json!({
        "id": "",
        "name": format!("Blocked: {address}"),
        "enabled": true,
        "matchType": "all",
        "conditions": [{ "field": "from", "comparator": "address_is", "value": address }],
        "actions": [{ "type": "move", "value": path, "mailboxId": trash.id }],
        "stopProcessing": true,
        "includeSpam": true,
    });
    abilities::rule_from_json(&json.to_string())
}

/// Whether an enabled rule already sends mail from exactly this address to the Trash.
fn blocked_already(rules: &[Rule], address: &str, trash_id: &str) -> bool {
    rules.iter().any(|rule| {
        let j: Value = serde_json::from_str(&abilities::json_of(rule)).unwrap_or_default();
        let conditions = j["conditions"].as_array().cloned().unwrap_or_default();
        let actions = j["actions"].as_array().cloned().unwrap_or_default();
        j["enabled"] == true
            && j["matchType"] == "all"
            && conditions.len() == 1
            && conditions[0]["field"] == "from"
            && conditions[0]["comparator"] == "address_is"
            && conditions[0]["value"].as_str().is_some_and(|v| v.eq_ignore_ascii_case(address))
            && actions.iter().any(|a| a["type"] == "move" && a["mailboxId"] == trash_id)
    })
}

/// The rules put back from `after` to `before`: done when they are `before` already (a second try),
/// refused when they are neither.
pub(crate) fn unblock_rules(writer: &dyn Writer, before: &str, after: &str) -> Result<()> {
    let back = crate::filters::bulwark::store::rules_from_json(before)?;
    writer
        .edit_filters(&|now| {
            if let Some(why) = now.blocked {
                return refuse(why);
            }
            let now_json = rules_to_json(&now.rules);
            if now_json == before {
                Ok(None)
            } else if now_json == after {
                Ok(Some(back.clone()))
            } else {
                refuse("the filters changed since; take the rule out in the mail filters")
            }
        })
        .map(|_| ())
}

/// Reads again, checks against the card, acts once.
pub(super) fn apply(look: &Look<'_>, writer: &dyn Writer, change: &AiChange) -> Applied {
    let done = |undo: Option<Undo>| Applied {
        result: Ok(AiApplied { can_undo: undo.is_some(), event_id: None, notice: String::new(), draft_id: None }),
        undo,
    };
    if let AiChange::BlockSender { .. } = change {
        return block(look, writer, change);
    }
    match act(look, writer, change) {
        Ok(undo) => done(undo),
        Err(e) => Applied { result: Err(e), undo: None },
    }
}

/// Where each message is now, checked as the card was: in one folder, not in Trash, Junk or Drafts.
fn back_moves(look: &Look<'_>, messages: &[AiMessageRef]) -> Result<(Vec<String>, Vec<Action>)> {
    if messages.is_empty() || messages.len() > MESSAGES_PER_CHANGE {
        return refuse(CHANGED);
    }
    let folders = look.folders()?;
    let mut ids = Vec::new();
    let mut back = Vec::new();
    for m in messages {
        let header = look.header(&m.id)?.ok_or_else(|| Error::invalid("one of these messages is no longer there"))?;
        movable(&header, &folders).map_err(|_| Error::invalid(CHANGED))?;
        let folder = header.mailbox_ids[0].clone();
        ids.push(m.id.clone());
        back.push(Action::Move { message_id: m.id.clone(), mailbox_id: folder });
    }
    Ok((ids, back))
}

/// The ids of the messages a card named, each still in the cache and still as `holds` wants it.
fn checked_ids(
    look: &Look<'_>,
    messages: &[AiMessageRef],
    most: usize,
    holds: impl Fn(&MessageHeader, &[Mailbox]) -> bool,
) -> Result<Vec<String>> {
    if messages.is_empty() || messages.len() > most {
        return refuse(CHANGED);
    }
    let folders = look.folders()?;
    let mut ids = Vec::with_capacity(messages.len());
    for m in messages {
        let header = look.header(&m.id)?.ok_or_else(|| Error::invalid("one of these messages is no longer there"))?;
        if !holds(&header, &folders) {
            return refuse(CHANGED);
        }
        ids.push(m.id.clone());
    }
    Ok(ids)
}

fn act(look: &Look<'_>, writer: &dyn Writer, change: &AiChange) -> Result<Option<Undo>> {
    match change {
        AiChange::AnswerInvitation {
            event_id,
            title,
            start,
            all_day,
            duration_secs,
            zone,
            time_zone,
            answer,
            previous,
            organiser,
        } => {
            let now = look.event(event_id, None)?;
            // The same invitation at the same time, as the card showed it, in the same zone.
            let card = (title.clone(), start.clone(), *all_day, *duration_secs, zone.clone());
            let same_when = when_matches(&now, &card) && now.input.time_zone == *time_zone;
            let repeats = now.input.repeat.is_some() || now.has_complex_repeat;
            if !same_when || repeats || organiser_of(&now).as_deref() != Some(organiser.as_str()) {
                return refuse(CHANGED);
            }
            if now.my_status.as_deref() == Some(answer.as_str()) {
                return Ok(None);
            }
            if now.my_status != *previous {
                return refuse(CHANGED);
            }
            writer.respond_to_event(event_id, answer, None)?;
            // An Undo sends the earlier answer again, when there was one the server takes.
            Ok(previous
                .as_deref()
                .filter(|p| matches!(*p, "accepted" | "tentative" | "declined"))
                .map(|p| Undo::Answer { id: event_id.clone(), answer: p.to_string(), expect: answer.clone() }))
        }
        AiChange::ReportSpam { messages } => {
            let (ids, back) = back_moves(look, messages)?;
            writer.report_spam(&ids, true)?;
            Ok(Some(Undo::NotSpam { ids, back }))
        }
        AiChange::MoveToTrash { messages } => {
            let (ids, back) = back_moves(look, messages)?;
            writer.move_to_trash(&ids)?;
            Ok(Some(Undo::Actions(back)))
        }
        AiChange::MarkFolderRead { mailbox_id, unread, .. } => {
            let folder =
                look.folders()?.into_iter().find(|f| &f.id == mailbox_id).ok_or_else(|| Error::invalid(CHANGED))?;
            if folder.unread_emails == 0 {
                return Ok(None);
            }
            // Fewer is fine (the user read some meanwhile); more is mail the card did not count.
            if folder.unread_emails > *unread {
                return refuse(MORE_UNREAD);
            }
            let marked = writer.mark_folder_read(mailbox_id)?;
            let back: Vec<Action> = marked.into_iter().map(|message_id| Action::MarkUnread { message_id }).collect();
            Ok((!back.is_empty()).then_some(Undo::Actions(back)))
        }
        AiChange::NotSpam { messages } => {
            let ids = checked_ids(look, messages, MESSAGES_PER_CHANGE, |h, folders| {
                folder_with_role(folders, "junk").is_some_and(|junk| only_in(h, junk))
                    && folder_with_role(folders, "inbox").is_some()
            })?;
            writer.report_spam(&ids, false)?;
            Ok(Some(Undo::Spam { ids }))
        }
        AiChange::DeleteForever { messages } => {
            let ids = checked_ids(look, messages, DESTROY_MOST, binned)?;
            writer.destroy_messages(&ids)?;
            Ok(None)
        }
        AiChange::Unsubscribe { messages, one_click_host, mail_to, mail_subject, mail_body } => {
            let [message] = messages.as_slice() else { return refuse(CHANGED) };
            let header = look.header(&message.id)?.ok_or_else(|| Error::invalid(CHANGED))?;
            let folders = look.folders()?;
            if in_junk_or_trash(&header, &folders) {
                return refuse(LIST_IN_JUNK);
            }
            let way = ListWay {
                one_click_host: one_click_host.clone(),
                mail_to: mail_to.clone(),
                mail_subject: mail_subject.clone(),
                mail_body: mail_body.clone(),
            };
            writer.unsubscribe(&message.id, &way)?;
            Ok(None)
        }
        _ => refuse("that is no change of this kind"),
    }
}

/// The title as shown and the time as the card has them, compared field by field.
fn when_matches(now: &EventDetail, card: &(String, String, bool, u64, Option<String>)) -> bool {
    shown(&now.input.title) == card.0
        && now.input.start == card.1
        && now.input.all_day == card.2
        && now.input.duration_secs == card.3
        // The card names the event's zone only when it is not the phone's; then it must be the same.
        && card.4.as_ref().is_none_or(|z| now.input.time_zone.as_ref() == Some(z))
}

/// Blocking: the rule first in the filters, and the filters switched on when they did not run.
fn block(look: &Look<'_>, writer: &dyn Writer, change: &AiChange) -> Applied {
    let failed = |e: Error| Applied { result: Err(e), undo: None };
    let AiChange::BlockSender { address, starts_filters, .. } = change else { return failed(Error::invalid(CHANGED)) };
    let prepared = (|| -> Result<(Mailbox, String, super::changes::Scripts)> {
        let folders = look.folders()?;
        let trash = folder_with_role(&folders, "trash").ok_or_else(|| Error::invalid(NO_TRASH))?.clone();
        let path = abilities::folder_path(&folders, &trash.id).unwrap_or_else(|| trash.name.clone());
        if look.own_addresses()?.iter().any(|own| own.trim().eq_ignore_ascii_case(address)) {
            return refuse(OWN_ADDRESS);
        }
        Ok((trash, path, writer.filter_scripts()?))
    })();
    let (trash, path, scripts) = match prepared {
        Ok(p) => p,
        Err(e) => return failed(e),
    };
    if foreign_runs(&scripts) {
        return failed(Error::invalid(FOREIGN));
    }
    let edit = |now: &abilities::FilterRules| -> Result<Option<Vec<Rule>>> {
        if let Some(why) = now.blocked {
            return refuse(why);
        }
        // Whether the filters run, and how many rules would start running, is what the card said.
        if starts_with_block(&scripts, &now.rules) != *starts_filters {
            return refuse(CHANGED);
        }
        if blocked_already(&now.rules, address, &trash.id) {
            return Ok(None);
        }
        let mut rules = vec![block_rule(address, &trash, &path)?];
        rules.extend(now.rules.iter().cloned());
        Ok(Some(rules))
    };
    let (before, after) = match writer.edit_filters(&edit) {
        Ok(Some(abilities::FiltersDone { before, after: Some(after) })) => (before, after),
        // Saved, but not read back: the rule is there and is switched on as promised; there is no
        // copy to take back exactly, so no Undo, and the card says to check.
        Ok(Some(abilities::FiltersDone { after: None, .. })) => {
            let notice = match starts_filters.is_some() && writer.set_filters_running(true).is_err() {
                true => BLOCK_NOT_RUNNING,
                false => BLOCK_NOT_READ,
            };
            return Applied {
                result: Ok(AiApplied { can_undo: false, event_id: None, notice: notice.to_string(), draft_id: None }),
                undo: None,
            };
        }
        // The rule was there already, in filters that do not run: switching them on is the block.
        Ok(None) => match look.filters() {
            Ok(now) if starts_filters.is_some() => (now.rules.clone(), now.rules),
            Ok(_) => {
                return Applied {
                    result: Ok(AiApplied { can_undo: false, event_id: None, notice: String::new(), draft_id: None }),
                    undo: None,
                }
            }
            Err(e) => return failed(e),
        },
        Err(e) => return failed(e),
    };
    // The filters' own id, also when this write made the script.
    let filters_id = writer.filter_scripts().ok().and_then(|s| s.filters).or(scripts.filters.clone());
    let undo = Undo::Unblock {
        before: rules_to_json(&before),
        after: rules_to_json(&after),
        previous_active: scripts.active.clone(),
        filters_id,
        away_was_on: scripts.away_on,
    };
    let ok = |notice: &str| Applied {
        result: Ok(AiApplied { can_undo: true, event_id: None, notice: notice.to_string(), draft_id: None }),
        undo: Some(undo.clone()),
    };
    if starts_filters.is_none() {
        return ok("");
    }
    // A rule only blocks when the filters run: switched on, as the filter screen's Block does.
    match writer.set_filters_running(true) {
        Ok(_) => ok(""),
        Err(_) => ok(BLOCK_NOT_RUNNING),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{
        super::{
            changes::{self, automatic},
            tools::fake::{Call, Fake},
        },
        *,
    };
    use crate::model::{AiActionMode, AiRisk, Occurrence};

    const ENV: Env<'static> = Env {
        zone: "Europe/Istanbul",
        now: 1_794_000_000,
        actions: AiActionMode::AskFirst,
        limits: crate::assistant::request::Limits::SMALL,
    };

    fn suggest(fake: &Fake, kind: AiToolKind, args: Value) -> Result<AiChange> {
        changes::propose(fake, &ENV, kind, &args)
    }

    fn every_one_asks(change: &AiChange) {
        assert_eq!(changes::risk(change), AiRisk::Confirm);
        assert!(is_own(change) && !automatic(change, changes::risk(change)));
    }

    fn refused(fake: &Fake, change: &AiChange) -> String {
        changes::apply(fake, fake, change).result.unwrap_err().to_string()
    }

    fn invitation(fake: &Fake, status: &str) {
        fake.entries.borrow_mut().push(Occurrence {
            event_id: "e1".into(),
            recurrence_id: None,
            calendar_id: "home".into(),
            title: "Party".into(),
            location: String::new(),
            starts_at: 1_794_000_000,
            ends_at: 1_794_003_600,
            all_day: false,
            is_task: false,
            is_done: false,
            is_recurring: false,
            my_status: None,
        });
        fake.statuses.borrow_mut().insert("e1".into(), status.into());
    }

    #[test]
    fn spam_and_trash_move_and_come_back_where_they_were() {
        let fake = Fake::with_mail(2);
        fake.edit("m2", |m| m.mailbox_ids = vec!["work".into()]);
        let spam = suggest(&fake, AiToolKind::ReportSpam, json!({ "message_ids": ["m1", "m2"] })).unwrap();
        every_one_asks(&spam);
        let applied = changes::apply(&fake, &fake, &spam);
        applied.result.unwrap();
        assert_eq!(fake.get("m2").mailbox_ids, ["junk"]);
        changes::undo(&fake, &applied.undo.unwrap()).unwrap();
        assert_eq!(
            (fake.get("m1").mailbox_ids, fake.get("m2").mailbox_ids),
            (vec!["in".to_string()], vec!["work".to_string()])
        );

        let trash = suggest(&fake, AiToolKind::MoveToTrash, json!({ "message_ids": ["m2"] })).unwrap();
        every_one_asks(&trash);
        // Moved elsewhere between the card and the tap: refused, nothing moved.
        fake.edit("m2", |m| m.mailbox_ids = vec!["dr".into()]);
        assert_eq!(refused(&fake, &trash), CHANGED);
        fake.edit("m2", |m| m.mailbox_ids = vec!["work".into()]);
        let applied = changes::apply(&fake, &fake, &trash);
        applied.result.unwrap();
        assert_eq!(fake.get("m2").mailbox_ids, ["bin"]);
        assert!(matches!(fake.calls.borrow().last(), Some(Call::Trash(ids)) if ids == &["m2"]));
        assert!(suggest(&fake, AiToolKind::MoveToTrash, json!({ "message_ids": ["m2"] })).is_err(), "in the Trash");
        changes::undo(&fake, &applied.undo.unwrap()).unwrap();
        assert_eq!(fake.get("m2").mailbox_ids, ["work"]);
        // A message the cache does not have is no card.
        assert!(suggest(&fake, AiToolKind::ReportSpam, json!({ "message_ids": ["elsewhere"] })).is_err());
    }

    #[test]
    fn a_folder_is_marked_read_as_the_card_counted_and_undo_marks_exactly_those_unread() {
        let fake = Fake::with_mail(3);
        fake.folders.borrow_mut()[0].unread_emails = 3;
        let card = suggest(&fake, AiToolKind::MarkFolderRead, json!({ "folder_id": "in" })).unwrap();
        every_one_asks(&card);
        assert_eq!(card, AiChange::MarkFolderRead { mailbox_id: "in".into(), mailbox_name: "Inbox".into(), unread: 3 });
        assert!(changes::actions_of(&card).is_empty(), "not a batch of mail actions");
        // More unread mail came in between: refused, nothing marked.
        fake.folders.borrow_mut()[0].unread_emails = 4;
        assert_eq!(refused(&fake, &card), MORE_UNREAD);
        assert!(!fake.calls.borrow().iter().any(|c| matches!(c, Call::MarkFolderRead(_))));
        fake.folders.borrow_mut()[0].unread_emails = 3;
        let applied = changes::apply(&fake, &fake, &card);
        assert!(applied.result.unwrap().can_undo);
        assert!(matches!(fake.calls.borrow().last(), Some(Call::MarkFolderRead(id)) if id == "in"));
        assert!((1..=3).all(|i| !fake.get(&format!("m{i}")).is_unread));
        // A message read before the tap is not marked unread by the Undo.
        let undo = applied.undo.unwrap();
        assert_eq!(
            undo,
            Undo::Actions(
                ["m1", "m2", "m3"].iter().map(|id| Action::MarkUnread { message_id: id.to_string() }).collect()
            )
        );
        changes::undo(&fake, &undo).unwrap();
        assert!((1..=3).all(|i| fake.get(&format!("m{i}")).is_unread));

        // Nothing unread, no such folder, no folder named: a sentence.
        assert_eq!(
            suggest(&fake, AiToolKind::MarkFolderRead, json!({ "folder_id": "work" })).map(|_| ()),
            Ok(()),
            "the fake's folders have two unread"
        );
        fake.folders.borrow_mut()[5].unread_emails = 0;
        assert_eq!(
            suggest(&fake, AiToolKind::MarkFolderRead, json!({ "folder_id": "work" })).unwrap_err().to_string(),
            NO_UNREAD
        );
        assert_eq!(
            suggest(&fake, AiToolKind::MarkFolderRead, json!({ "folder_id": "gone" })).unwrap_err().to_string(),
            NO_FOLDER
        );
        assert!(suggest(&fake, AiToolKind::MarkFolderRead, json!({})).unwrap_err().to_string().contains("folder_id"));
        // Read meanwhile: done, with nothing to take back.
        fake.folders.borrow_mut()[0].unread_emails = 0;
        let applied = changes::apply(&fake, &fake, &card);
        assert!(!applied.result.unwrap().can_undo && applied.undo.is_none());
    }

    #[test]
    fn mail_in_junk_is_marked_not_spam_and_the_undo_reports_it_again() {
        let fake = Fake::with_mail(2);
        fake.edit("m1", |m| m.mailbox_ids = vec!["junk".into()]);
        assert_eq!(
            suggest(&fake, AiToolKind::NotSpam, json!({ "message_ids": ["m1", "m2"] })).unwrap_err().to_string(),
            NOT_IN_JUNK
        );
        let card = suggest(&fake, AiToolKind::NotSpam, json!({ "message_ids": ["m1"] })).unwrap();
        every_one_asks(&card);
        assert!(
            matches!(&card, AiChange::NotSpam { messages } if messages.len() == 1 && messages[0].mailbox_name == "Junk")
        );
        // Taken out of Junk between the card and the tap: refused.
        fake.edit("m1", |m| m.mailbox_ids = vec!["work".into()]);
        assert_eq!(refused(&fake, &card), CHANGED);
        fake.edit("m1", |m| m.mailbox_ids = vec!["junk".into()]);
        let applied = changes::apply(&fake, &fake, &card);
        assert!(applied.result.unwrap().can_undo);
        assert_eq!(fake.get("m1").mailbox_ids, ["in"]);
        assert!(matches!(fake.calls.borrow().last(), Some(Call::Spam(ids, false)) if ids == &["m1"]));
        changes::undo(&fake, &applied.undo.unwrap()).unwrap();
        assert_eq!(fake.get("m1").mailbox_ids, ["junk"]);
        assert!(matches!(fake.calls.borrow().last(), Some(Call::Spam(ids, true)) if ids == &["m1"]));
        assert!(suggest(&fake, AiToolKind::NotSpam, json!({ "message_ids": [] })).is_err());
    }

    #[test]
    fn only_a_few_messages_in_the_trash_or_junk_are_deleted_for_good_with_no_undo() {
        let fake = Fake::with_mail(3);
        fake.edit("m1", |m| m.mailbox_ids = vec!["bin".into()]);
        fake.edit("m2", |m| m.mailbox_ids = vec!["junk".into()]);
        // Mail anywhere else is moved to the Trash first, never deleted for good from where it is.
        assert_eq!(
            suggest(&fake, AiToolKind::DeleteForever, json!({ "message_ids": ["m1", "m3"] })).unwrap_err().to_string(),
            NOT_BINNED
        );
        let many: Vec<String> = (1..=21).map(|i| format!("x{i}")).collect();
        assert_eq!(
            suggest(&fake, AiToolKind::DeleteForever, json!({ "message_ids": many })).unwrap_err().to_string(),
            TOO_MANY_TO_DESTROY
        );
        let card = suggest(&fake, AiToolKind::DeleteForever, json!({ "message_ids": ["m1", "m2"] })).unwrap();
        every_one_asks(&card);
        assert!(changes::actions_of(&card).is_empty(), "never a Destroy through submit_all");
        // Put back in the Inbox between the card and the tap: refused, nothing deleted.
        fake.edit("m2", |m| m.mailbox_ids = vec!["junk".into(), "in".into()]);
        assert_eq!(refused(&fake, &card), CHANGED);
        assert!(!fake.calls.borrow().iter().any(|c| matches!(c, Call::Destroy(_))));
        fake.edit("m2", |m| m.mailbox_ids = vec!["junk".into()]);
        let applied = changes::apply(&fake, &fake, &card);
        assert!(!applied.result.unwrap().can_undo && applied.undo.is_none(), "it cannot be undone");
        assert!(matches!(fake.calls.borrow().last(), Some(Call::Destroy(ids)) if ids == &["m1", "m2"]));
        assert_eq!(fake.mail.borrow().len(), 1);
        // Gone now: a second tap deletes nothing.
        assert!(changes::apply(&fake, &fake, &card).result.is_err());
        assert_eq!(fake.calls.borrow().iter().filter(|c| matches!(c, Call::Destroy(_))).count(), 1);
    }

    #[test]
    fn an_invitation_is_answered_as_the_card_showed_and_the_earlier_answer_sent_again() {
        let fake = Fake::new();
        invitation(&fake, "tentative");
        let card =
            suggest(&fake, AiToolKind::AnswerInvitation, json!({ "event_id": "e1", "answer": "decline" })).unwrap();
        every_one_asks(&card);
        assert!(matches!(&card, AiChange::AnswerInvitation { answer, organiser, previous, .. }
            if answer == "declined" && organiser == "org@example.test (Org)" && previous.as_deref() == Some("tentative")));
        // Moved in between: refused.
        fake.entries.borrow_mut()[0].ends_at += 1_800;
        assert_eq!(refused(&fake, &card), CHANGED);
        fake.entries.borrow_mut()[0].ends_at -= 1_800;
        let applied = changes::apply(&fake, &fake, &card);
        applied.result.unwrap();
        assert_eq!(fake.statuses.borrow()["e1"], "declined");
        let undo = applied.undo.unwrap();
        // Answered again elsewhere since: the Undo sends nothing.
        fake.statuses.borrow_mut().insert("e1".into(), "accepted".into());
        assert!(changes::undo(&fake, &undo).is_err());
        fake.statuses.borrow_mut().insert("e1".into(), "declined".into());
        changes::undo(&fake, &undo).unwrap();
        assert_eq!(fake.statuses.borrow()["e1"], "tentative");
        assert_eq!(
            suggest(&fake, AiToolKind::AnswerInvitation, json!({ "event_id": "e1", "answer": "soon" }))
                .unwrap_err()
                .to_string(),
            BAD_ANSWER
        );
    }

    #[test]
    fn a_list_is_left_only_as_the_card_says_and_never_without_a_way() {
        let fake = Fake::with_mail(3);
        let one_click = Some("https://lists.example.org/u?id=me".to_string());
        fake.lists.borrow_mut().insert("m1".into(), (one_click, Some("leave@lists.example.org".into())));
        let card = suggest(&fake, AiToolKind::Unsubscribe, json!({ "message_id": "m1" })).unwrap();
        every_one_asks(&card);
        assert!(
            matches!(&card, AiChange::Unsubscribe { one_click_host: Some(h), mail_to: Some(t), mail_subject: Some(s), .. }
            if h == "lists.example.org" && t == "leave@lists.example.org" && s == "unsubscribe"),
            "the host only, never the address with the user in it"
        );
        // The list changed its address in between: nothing is sent.
        fake.lists.borrow_mut().insert("m1".into(), (Some("https://other.example.net/u".into()), None));
        assert!(refused(&fake, &card).contains("changed"));
        assert!(!fake.calls.borrow().iter().any(|c| matches!(c, Call::Unsubscribe(..))));
        fake.lists.borrow_mut().insert(
            "m1".into(),
            (Some("https://lists.example.org/u?id=me".into()), Some("leave@lists.example.org".into())),
        );
        let applied = changes::apply(&fake, &fake, &card);
        assert!(!applied.result.unwrap().can_undo);
        // The one-click way is what reaches the writer: the host the card named.
        assert!(matches!(fake.calls.borrow().last(),
            Some(Call::Unsubscribe(id, Some(host), Some(to))) if id == "m1" && host == "lists.example.org" && to == "leave@lists.example.org"));
        assert_eq!(
            suggest(&fake, AiToolKind::Unsubscribe, json!({ "message_id": "m2" })).unwrap_err().to_string(),
            NO_LIST
        );
        // Mail in Junk is not answered.
        fake.lists.borrow_mut().insert("m3".into(), (None, Some("leave@lists.example.org".into())));
        fake.edit("m3", |m| m.mailbox_ids = vec!["junk".into()]);
        assert_eq!(
            suggest(&fake, AiToolKind::Unsubscribe, json!({ "message_id": "m3" })).unwrap_err().to_string(),
            LIST_IN_JUNK
        );
    }

    #[test]
    fn an_unsubscribe_mail_with_a_link_or_a_long_text_is_not_sent() {
        let options = |body: &str| crate::unsubscribe::Options {
            one_click: None,
            web: None,
            mail: Some(crate::unsubscribe::MailRequest {
                to: "l@x.test".into(),
                subject: "unsubscribe".into(),
                body: body.into(),
            }),
        };
        assert!(list_way(&options("please remove me")).is_ok());
        assert_eq!(list_way(&options("see https://x.test/confirm")).unwrap_err().to_string(), ODD_MAIL);
        assert_eq!(list_way(&options(&"x".repeat(201))).unwrap_err().to_string(), ODD_MAIL);
    }

    #[test]
    fn a_sender_is_blocked_with_the_editors_rule_the_filters_switched_on_and_all_taken_back() {
        let fake = Fake::with_mail(1);
        let card = suggest(&fake, AiToolKind::BlockSender, json!({ "message_id": "m1" })).unwrap();
        every_one_asks(&card);
        let before = fake.filters.borrow().clone().unwrap().rules.len();
        assert!(
            matches!(&card, AiChange::BlockSender { address, starts_filters: Some(n), .. }
            if address == "ann@example.test" && *n as usize == before),
            "the card says the filters start running"
        );
        let applied = changes::apply(&fake, &fake, &card);
        applied.result.unwrap();
        let rules = fake.filters.borrow().clone().unwrap().rules;
        assert_eq!(rules.len(), before + 1);
        assert_eq!(rules[0].name, "Blocked: ann@example.test");
        assert!(blocked_already(&rules, "ann@example.test", "bin"));
        assert!(!blocked_already(&rules, "ann@example.test", "work"), "only a rule to the Trash counts");
        assert!(fake.running(), "the filters run, or the rule would block nothing");
        assert_eq!(
            suggest(&fake, AiToolKind::BlockSender, json!({ "message_id": "m1" })).unwrap_err().to_string(),
            "that sender is blocked already"
        );
        let undo = applied.undo.unwrap();
        changes::undo(&fake, &undo).unwrap();
        assert_eq!(fake.filters.borrow().clone().unwrap().rules.len(), before);
        assert!(!fake.running(), "they did not run before, so they stop again");
        // A second try after the first went half way does no harm.
        changes::undo(&fake, &undo).unwrap();
        assert!(changes::may_retry(&undo));
        // The user's own address is never blocked.
        fake.edit("m1", |m| m.from_email = "Me@Example.test".into());
        assert_eq!(
            suggest(&fake, AiToolKind::BlockSender, json!({ "message_id": "m1" })).unwrap_err().to_string(),
            OWN_ADDRESS
        );
    }

    #[test]
    fn with_the_away_message_on_the_undo_puts_it_back_running() {
        let fake = Fake::with_mail(1);
        *fake.active_script.borrow_mut() = Some("vacation".into());
        fake.away.borrow_mut().is_enabled = true;
        let card = suggest(&fake, AiToolKind::BlockSender, json!({ "message_id": "m1" })).unwrap();
        let applied = changes::apply(&fake, &fake, &card);
        applied.result.unwrap();
        assert!(fake.running());
        changes::undo(&fake, &applied.undo.unwrap()).unwrap();
        assert_eq!(fake.active_script.borrow().as_deref(), Some("vacation"), "the away message answers again");
    }

    #[test]
    fn a_change_of_the_filters_between_card_and_tap_is_refused_and_a_failed_switch_keeps_the_undo() {
        let fake = Fake::with_mail(1);
        let card = suggest(&fake, AiToolKind::BlockSender, json!({ "message_id": "m1" })).unwrap();
        // Switched on by the user in between: the card's "switched on too" no longer holds.
        *fake.active_script.borrow_mut() = Some("filters".into());
        assert_eq!(refused(&fake, &card), CHANGED);
        *fake.active_script.borrow_mut() = None;
        fake.fail_switch.set(true);
        let applied = changes::apply(&fake, &fake, &card);
        let done = applied.result.unwrap();
        assert!(done.can_undo && done.notice == BLOCK_NOT_RUNNING, "{}", done.notice);
        changes::undo(&fake, &applied.undo.unwrap()).unwrap();
        assert!(!fake.filters.borrow().clone().unwrap().rules.iter().any(|r| r.name.starts_with("Blocked:")));
    }

    #[test]
    fn an_away_message_ended_before_the_undo_stays_ended_and_a_half_done_undo_finishes() {
        let fake = Fake::with_mail(1);
        *fake.active_script.borrow_mut() = Some("vacation".into());
        fake.away.borrow_mut().is_enabled = true;
        let card = suggest(&fake, AiToolKind::BlockSender, json!({ "message_id": "m1" })).unwrap();
        let undo = changes::apply(&fake, &fake, &card).undo.unwrap();
        // The filters run and include it (as Stalwart answers); the user then ends it.
        fake.away.borrow_mut().is_enabled = false;
        changes::undo(&fake, &undo).unwrap();
        assert!(!fake.away.borrow().is_enabled && fake.active_script.borrow().is_none(), "not revived");

        // A first Undo that stopped the filters but failed before the away message: a retry finishes it.
        let fake = Fake::with_mail(1);
        *fake.active_script.borrow_mut() = Some("vacation".into());
        fake.away.borrow_mut().is_enabled = true;
        let card = suggest(&fake, AiToolKind::BlockSender, json!({ "message_id": "m1" })).unwrap();
        let undo = changes::apply(&fake, &fake, &card).undo.unwrap();
        *fake.active_script.borrow_mut() = None;
        unblock_rules(
            &fake,
            &match &undo {
                Undo::Unblock { before, .. } => before.clone(),
                _ => unreachable!(),
            },
            &match &undo {
                Undo::Unblock { after, .. } => after.clone(),
                _ => unreachable!(),
            },
        )
        .unwrap();
        changes::undo(&fake, &undo).unwrap();
        assert!(fake.away.borrow().is_enabled);
        assert_eq!(fake.active_script.borrow().as_deref(), Some("vacation"));
    }

    #[test]
    fn a_rule_saved_but_not_read_back_is_done_with_a_notice_and_no_undo() {
        let fake = Fake::with_mail(1);
        fake.unread_after.set(true);
        let card = suggest(&fake, AiToolKind::BlockSender, json!({ "message_id": "m1" })).unwrap();
        let applied = changes::apply(&fake, &fake, &card);
        let done = applied.result.unwrap();
        assert!(!done.can_undo && done.notice == BLOCK_NOT_READ && applied.undo.is_none());
        assert!(fake.running(), "the rule is there, so the filters are switched on as the card said");
    }

    #[test]
    fn an_invitation_moved_to_another_zone_is_not_answered() {
        let fake = Fake::new();
        invitation(&fake, "needs-action");
        let card =
            suggest(&fake, AiToolKind::AnswerInvitation, json!({ "event_id": "e1", "answer": "accept" })).unwrap();
        assert!(matches!(&card, AiChange::AnswerInvitation { time_zone: Some(z), .. } if z == "Europe/Istanbul"));
        let AiChange::AnswerInvitation { time_zone, .. } = &card else { unreachable!() };
        let mut moved = card.clone();
        if let AiChange::AnswerInvitation { time_zone: z, .. } = &mut moved {
            *z = Some("Asia/Tokyo".into());
        }
        assert_eq!(refused(&fake, &moved), CHANGED, "the card's zone differs from the event's");
        assert!(time_zone.is_some());
        changes::apply(&fake, &fake, &card).result.unwrap();
    }

    #[test]
    fn a_list_mail_that_went_to_junk_is_not_answered_and_an_odd_mail_keeps_the_one_click_way() {
        let fake = Fake::with_mail(1);
        fake.lists.borrow_mut().insert("m1".into(), (None, Some("leave@lists.example.org".into())));
        let card = suggest(&fake, AiToolKind::Unsubscribe, json!({ "message_id": "m1" })).unwrap();
        fake.edit("m1", |m| m.mailbox_ids = vec!["junk".into()]);
        assert_eq!(refused(&fake, &card), LIST_IN_JUNK);
        assert!(!fake.calls.borrow().iter().any(|c| matches!(c, Call::Unsubscribe(..))));
        let odd = crate::unsubscribe::Options {
            one_click: Some("https://lists.example.org/u".into()),
            web: None,
            mail: Some(crate::unsubscribe::MailRequest {
                to: "l@x.test".into(),
                subject: "unsubscribe".into(),
                body: "see https://x.test/confirm".into(),
            }),
        };
        let way = list_way(&odd).unwrap();
        assert_eq!((way.one_click_host.as_deref(), way.mail_to), (Some("lists.example.org"), None));
    }
}
