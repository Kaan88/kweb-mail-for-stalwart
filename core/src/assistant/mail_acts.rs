//! Changes of the chat that act on mail beyond filing it, or answer for the user: answering an
//! invitation (a reply goes to the organiser), reporting spam, blocking a sender (a filter rule),
//! leaving a mailing list (a request goes out) and moving mail to the Trash. Each is a Confirm card
//! that says what is sent or removed and to whom, done only by its own tap: never automatic, never
//! in a batch. Each uses the app's own path (`respond_to_event`, `report_spam`, the filter editor's
//! rules, `unsubscribe`, the Trash action). Own account only. No network code here.

use serde_json::Value;

use super::{
    abilities,
    changes::{ids_arg, message_ref, movable, role_of, Applied, Undo, Writer},
    tasks::{other_zone, shown},
    tools::{id_arg, text_arg, Env, Look, MESSAGES_PER_CHANGE, NO_MESSAGE},
};
use crate::{
    filters::bulwark::Rule,
    model::{Action, AiApplied, AiChange, AiMessageRef, AiToolKind, Mailbox, MessageHeader},
    Error, Result,
};

const NO_EVENT: &str = "there is no such calendar entry; use an id from list_events";
const NOT_INVITED: &str = "that entry is not an invitation from someone else; there is nobody to answer";
const BAD_ANSWER: &str = "the argument 'answer' must be accept, maybe or decline";
const SAME_ANSWER: &str = "that is the answer already";
const REPEATS: &str = "the assistant answers a whole invitation only; that one repeats";
const CHANGED: &str = "it changed since it was suggested";
const NO_TRASH: &str = "the account has no Trash folder";
const NO_JUNK: &str = "the account has no Junk folder";
const IN_TRASH: &str = "one of these messages is in the Trash already";
const NO_SENDER: &str = "that message has no sender address to block";
const OWN_ADDRESS: &str = "that is one of the user's own addresses; blocking it would send their own mail to the Trash";
const NO_LIST: &str = "this message offers no way to leave its list that the app can use (only a web page, or none)";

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

/// The organiser of an invitation the user is a guest on, as the card names them.
fn organiser_of(detail: &crate::model::EventDetail) -> Option<String> {
    detail.participants.iter().find(|p| p.is_organizer && !p.is_me).map(|p| match (p.name.trim(), p.email.trim()) {
        ("", email) => email.to_string(),
        (name, "") => name.to_string(),
        (name, email) => format!("{name} <{email}>"),
    })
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
            Ok(AiChange::AnswerInvitation {
                event_id: id,
                title: shown(&detail.input.title),
                start: detail.input.start.clone(),
                all_day: detail.input.all_day,
                zone: other_zone(&detail.input, env),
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
            folder_with_role(&folders, "trash").ok_or_else(|| Error::invalid(NO_TRASH))?;
            let rules = look.filters()?;
            if let Some(why) = rules.blocked {
                return refuse(why);
            }
            if blocked_already(&rules.rules, &address) {
                return refuse("that sender is blocked already");
            }
            Ok(AiChange::BlockSender { address, messages: vec![message_ref(&header, &folders)] })
        }
        AiToolKind::Unsubscribe => {
            let id = id_arg(args, "message_id")?;
            let header = look.header(&id)?.ok_or_else(|| Error::invalid(NO_MESSAGE))?;
            let options = look.unsubscribe_options(&id)?;
            let one_click_host = options.one_click.as_deref().and_then(host_of);
            let mail_to = options.mail.as_ref().map(|m| m.to.clone());
            if one_click_host.is_none() && mail_to.is_none() {
                return refuse(NO_LIST);
            }
            let folders = look.folders()?;
            Ok(AiChange::Unsubscribe { messages: vec![message_ref(&header, &folders)], one_click_host, mail_to })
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

/// Whether an enabled rule already stops mail from exactly this address.
fn blocked_already(rules: &[Rule], address: &str) -> bool {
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
            && actions.iter().any(|a| a["type"] == "discard" || a["type"] == "move")
    })
}

/// Reads again, checks against the card, acts once.
pub(super) fn apply(look: &Look<'_>, writer: &dyn Writer, change: &AiChange) -> Applied {
    let done = |undo: Option<Undo>| Applied {
        result: Ok(AiApplied { can_undo: undo.is_some(), event_id: None, notice: String::new() }),
        undo,
    };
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

fn act(look: &Look<'_>, writer: &dyn Writer, change: &AiChange) -> Result<Option<Undo>> {
    match change {
        AiChange::AnswerInvitation { event_id, title, answer, previous, organiser, .. } => {
            let now = look.event(event_id, None)?;
            if shown(&now.input.title) != *title || organiser_of(&now).as_deref() != Some(organiser.as_str()) {
                return refuse(CHANGED);
            }
            if now.my_status.as_deref() == Some(answer.as_str()) {
                return Ok(None);
            }
            if now.my_status != *previous {
                return refuse(CHANGED);
            }
            writer.respond_to_event(event_id, answer)?;
            // An Undo sends the earlier answer again, when there was one the server takes.
            Ok(previous
                .as_deref()
                .filter(|p| matches!(*p, "accepted" | "tentative" | "declined"))
                .map(|p| Undo::Answer { id: event_id.clone(), answer: p.to_string() }))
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
        AiChange::BlockSender { address, .. } => {
            let folders = look.folders()?;
            let trash = folder_with_role(&folders, "trash").ok_or_else(|| Error::invalid(NO_TRASH))?.clone();
            let path = abilities::folder_path(&folders, &trash.id).unwrap_or_else(|| trash.name.clone());
            if look.own_addresses()?.iter().any(|own| own.trim().eq_ignore_ascii_case(address)) {
                return refuse(OWN_ADDRESS);
            }
            let edit = |now: &abilities::FilterRules| -> Result<Option<Vec<Rule>>> {
                if let Some(why) = now.blocked {
                    return refuse(why);
                }
                if blocked_already(&now.rules, address) {
                    return Ok(None);
                }
                let mut rules = vec![block_rule(address, &trash, &path)?];
                rules.extend(now.rules.iter().cloned());
                Ok(Some(rules))
            };
            // Read before the write: saving the first filters may switch them on by itself.
            let was_running = writer.filters_running()?;
            let written = writer.edit_filters(&edit)?;
            // A rule only blocks when the filters run: they are switched on, as the filter screen's
            // Block does, and switched off again by the Undo when they were off.
            writer.set_filters_running(true)?;
            match written {
                Some(abilities::FiltersDone { before, after: Some(after) }) => Ok(Some(Undo::Unblock {
                    before: crate::filters::bulwark::store::rules_to_json(&before),
                    after: crate::filters::bulwark::store::rules_to_json(&after),
                    was_running,
                })),
                _ => Ok(None),
            }
        }
        AiChange::Unsubscribe { messages, one_click_host, mail_to } => {
            let [message] = messages.as_slice() else { return refuse(CHANGED) };
            writer.unsubscribe(&message.id, one_click_host.as_deref(), mail_to.as_deref())?;
            Ok(None)
        }
        _ => refuse("that is no change of this kind"),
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
        let applied = changes::apply(&fake, &fake, &trash);
        applied.result.unwrap();
        assert_eq!(fake.get("m2").mailbox_ids, ["bin"]);
        assert!(matches!(fake.calls.borrow().last(), Some(Call::Trash(ids)) if ids == &["m2"]));
        assert!(
            suggest(&fake, AiToolKind::MoveToTrash, json!({ "message_ids": ["m2"] })).is_err(),
            "in the Trash already"
        );
        changes::undo(&fake, &applied.undo.unwrap()).unwrap();
        assert_eq!(fake.get("m2").mailbox_ids, ["work"]);
    }

    #[test]
    fn an_invitation_is_answered_and_the_earlier_answer_sent_again() {
        let fake = Fake::new();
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
        fake.statuses.borrow_mut().insert("e1".into(), "tentative".into());
        let card =
            suggest(&fake, AiToolKind::AnswerInvitation, json!({ "event_id": "e1", "answer": "decline" })).unwrap();
        every_one_asks(&card);
        assert!(matches!(&card, AiChange::AnswerInvitation { answer, organiser, previous, .. }
            if answer == "declined" && organiser == "Org <org@example.test>" && previous.as_deref() == Some("tentative")));
        let applied = changes::apply(&fake, &fake, &card);
        applied.result.unwrap();
        assert_eq!(fake.statuses.borrow()["e1"], "declined");
        changes::undo(&fake, &applied.undo.unwrap()).unwrap();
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
        let fake = Fake::with_mail(2);
        fake.lists.borrow_mut().insert(
            "m1".into(),
            (Some("https://lists.example.org/u?id=me".into()), Some("leave@lists.example.org".into())),
        );
        let card = suggest(&fake, AiToolKind::Unsubscribe, json!({ "message_id": "m1" })).unwrap();
        every_one_asks(&card);
        assert!(
            matches!(&card, AiChange::Unsubscribe { one_click_host: Some(h), mail_to: Some(t), .. }
            if h == "lists.example.org" && t == "leave@lists.example.org"),
            "the host only, never the address with the user in it"
        );
        let applied = changes::apply(&fake, &fake, &card);
        assert!(!applied.result.unwrap().can_undo);
        assert_eq!(
            suggest(&fake, AiToolKind::Unsubscribe, json!({ "message_id": "m2" })).unwrap_err().to_string(),
            NO_LIST
        );
    }

    #[test]
    fn a_sender_is_blocked_with_the_editors_rule_and_taken_back() {
        let fake = Fake::with_mail(1);
        let card = suggest(&fake, AiToolKind::BlockSender, json!({ "message_id": "m1" })).unwrap();
        every_one_asks(&card);
        assert!(matches!(&card, AiChange::BlockSender { address, .. } if address == "ann@example.test"));
        let before = fake.filters.borrow().clone().unwrap().rules.len();
        let applied = changes::apply(&fake, &fake, &card);
        applied.result.unwrap();
        let rules = fake.filters.borrow().clone().unwrap().rules;
        assert_eq!(rules.len(), before + 1);
        assert_eq!(rules[0].name, "Blocked: ann@example.test");
        assert!(blocked_already(&rules, "ann@example.test"));
        assert!(fake.running.get(), "the filters run, or the rule would block nothing");
        assert_eq!(
            suggest(&fake, AiToolKind::BlockSender, json!({ "message_id": "m1" })).unwrap_err().to_string(),
            "that sender is blocked already"
        );
        changes::undo(&fake, &applied.undo.unwrap()).unwrap();
        assert_eq!(fake.filters.borrow().clone().unwrap().rules.len(), before);
        assert!(!fake.running.get(), "they did not run before, so they stop again");
        // The user's own address is never blocked.
        fake.edit("m1", |m| m.from_email = "Me@Example.test".into());
        assert_eq!(
            suggest(&fake, AiToolKind::BlockSender, json!({ "message_id": "m1" })).unwrap_err().to_string(),
            OWN_ADDRESS
        );
    }
}
