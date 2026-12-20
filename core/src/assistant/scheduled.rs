//! Scheduled sends from the chat: listing the messages the server holds back until their time
//! (read only), and taking one back to Drafts. Taking one back is a Confirm card done only by its
//! own tap, never automatic, never in a batch; it goes through the app's own cancel
//! (`compose::later::cancel_scheduled`), so only a cancel the server confirmed makes it a draft
//! again and nothing is ever sent by it. It has no Undo and there is no tool to schedule again or
//! move a time: either would send mail through the chat, which never sends.
//!
//! The messages that wait out the undo window of a send are not scheduled messages: the list
//! leaves them out, so the chat never reaches them. Own account only. No network code here.

use chrono::DateTime;
use chrono_tz::Tz;
use serde_json::Value;

use super::{
    changes::{Applied, Writer},
    prompts,
    tools::{field, id_arg, Look, FROM_CHARS, ID_CHARS, LINE_TEXT_CHARS},
};
use crate::{
    model::{AiApplied, AiChange, AiRisk, ScheduledSend},
    Error, Result,
};

const NO_SCHEDULED: &str = "there is no such scheduled message; use an id from list_scheduled";
const NOT_SCHEDULED: &str = "that message is no longer scheduled: it was sent or taken back already";
const CHANGED: &str = "the scheduled message changed since it was suggested";
/// The most scheduled messages `list_scheduled` lists.
const LISTED: usize = 50;
/// The most recipients a card shows and the longest subject.
const RECIPIENTS: usize = 50;
const SUBJECT_CHARS: usize = 300;
const ADDRESS_CHARS: usize = 254;

/// Whether a change is one of this file's.
pub fn is_own(change: &AiChange) -> bool {
    matches!(change, AiChange::CancelScheduled { .. })
}

/// Taking a send back asks for a confirmation on its card.
pub fn risk(_change: &AiChange) -> AiRisk {
    AiRisk::Confirm
}

/// Done only by its own tap: never in a batch.
pub fn one_at_a_time(change: &AiChange) -> bool {
    is_own(change)
}

fn one_line(text: &str, max: usize) -> String {
    let line: String = prompts::flatten(text).trim().chars().take(max).collect();
    line.trim_end().to_string()
}

/// The card of a scheduled message: its subject and recipients as one line each, at most 50.
fn card(send: &ScheduledSend) -> AiChange {
    AiChange::CancelScheduled {
        id: send.id.clone(),
        subject: one_line(&send.subject, SUBJECT_CHARS),
        to: send.to.iter().take(RECIPIENTS).map(|a| one_line(a, ADDRESS_CHARS)).collect(),
        send_at: send.send_at,
    }
}

/// `list_scheduled`: one line per message, soonest first.
pub(super) fn list(look: &Look<'_>, zone: Tz) -> Result<Vec<String>> {
    let sends = look.scheduled_sends()?;
    let mut lines = vec![match sends.len() {
        0 => "No messages are scheduled.".to_string(),
        1 => "1 scheduled message, with the local date and time it is sent.".to_string(),
        n if n > LISTED => format!("{n} scheduled messages; the {LISTED} sent soonest, with the local date and time."),
        n => format!("{n} scheduled messages, the soonest first, with the local date and time each is sent."),
    }];
    lines.extend(sends.iter().take(LISTED).map(|s| {
        let at = DateTime::from_timestamp(s.send_at, 0).unwrap_or_default().with_timezone(&zone).naive_local();
        format!(
            "id={} | {} | to: {} | {}",
            field(&s.id, ID_CHARS),
            at.format("%Y-%m-%d %H:%M"),
            field(&s.to.join(", "), FROM_CHARS * 2),
            field(&s.subject, LINE_TEXT_CHARS),
        )
    }));
    Ok(lines)
}

/// `cancel_scheduled`: the card of one message the server holds back now.
pub(super) fn propose(look: &Look<'_>, args: &Value) -> Result<AiChange> {
    let id = id_arg(args, "scheduled_id")?;
    let sends = look.scheduled_sends()?;
    let send = sends.iter().find(|s| s.id == id).ok_or_else(|| Error::invalid(NO_SCHEDULED))?;
    Ok(card(send))
}

/// Reads the list again, checks the message is still as the card showed it, takes it back once.
pub(super) fn apply(look: &Look<'_>, writer: &dyn Writer, change: &AiChange) -> Applied {
    let failed = |e: Error| Applied { result: Err(e), undo: None };
    let AiChange::CancelScheduled { id, .. } = change else { return failed(Error::invalid(CHANGED)) };
    let sends = match look.scheduled_sends() {
        Ok(sends) => sends,
        Err(e) => return failed(e),
    };
    let Some(now) = sends.iter().find(|s| &s.id == id) else { return failed(Error::invalid(NOT_SCHEDULED)) };
    if card(now) != *change {
        return failed(Error::invalid(CHANGED));
    }
    match writer.cancel_scheduled(id) {
        Ok(()) => Applied {
            result: Ok(AiApplied { can_undo: false, event_id: None, notice: String::new(), draft_id: None }),
            undo: None,
        },
        Err(e) => failed(super::abilities::server_refused(e)),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{
        super::{
            changes::{self, apply as apply_any, automatic},
            tools::{
                fake::{Call, Fake},
                Env,
            },
        },
        *,
    };
    use crate::model::{AiActionMode, AiToolKind};

    const ENV: Env<'static> = Env {
        zone: "Europe/Istanbul",
        now: 1_794_000_000,
        actions: AiActionMode::AskFirst,
        limits: crate::assistant::request::Limits::SMALL,
    };

    fn send(id: &str) -> ScheduledSend {
        ScheduledSend {
            id: id.into(),
            subject: format!("Plan\n{id}"),
            to: vec!["ann@example.test".into(), "bo@example.test".into()],
            send_at: 1_794_100_000,
            message_id: String::new(),
        }
    }

    fn fake() -> Fake {
        let fake = Fake::new();
        *fake.scheduled.borrow_mut() = vec![send("s1"), send("s2")];
        fake
    }

    fn suggest(fake: &Fake, args: Value) -> Result<AiChange> {
        changes::propose(fake, &ENV, AiToolKind::CancelScheduled, &args)
    }

    #[test]
    fn a_card_names_one_scheduled_message_as_the_server_has_it() {
        let fake = fake();
        let change = suggest(&fake, json!({ "scheduled_id": "s2" })).unwrap();
        assert_eq!(
            change,
            AiChange::CancelScheduled {
                id: "s2".into(),
                subject: "Plan s2".into(),
                to: vec!["ann@example.test".into(), "bo@example.test".into()],
                send_at: 1_794_100_000,
            }
        );
        // Asks, one at a time, never automatic.
        assert_eq!(changes::risk(&change), AiRisk::Confirm);
        assert!(one_at_a_time(&change) && !automatic(&change, AiRisk::Change));
        assert!(fake.calls.borrow().is_empty());
        let refused = |args: Value| match suggest(&fake, args) {
            Err(Error::Invalid { msg }) => msg,
            other => panic!("{other:?}"),
        };
        assert_eq!(refused(json!({ "scheduled_id": "s9" })), NO_SCHEDULED);
        assert_eq!(refused(json!({})), "the argument 'scheduled_id' is missing");
    }

    #[test]
    fn it_is_taken_back_only_while_it_is_as_the_card_showed_it() {
        let fake = fake();
        let change = suggest(&fake, json!({ "scheduled_id": "s1" })).unwrap();
        // Another time now: refused, nothing done.
        fake.scheduled.borrow_mut()[0].send_at += 60;
        let applied = apply_any(&fake, &fake, &change);
        assert!(matches!(applied.result, Err(Error::Invalid { msg }) if msg == CHANGED));
        // Gone from the list (sent, or taken back meanwhile): refused.
        fake.scheduled.borrow_mut().remove(0);
        let applied = apply_any(&fake, &fake, &change);
        assert!(matches!(applied.result, Err(Error::Invalid { msg }) if msg == NOT_SCHEDULED));
        assert!(fake.calls.borrow().is_empty());

        // As shown: taken back once, nothing to undo.
        let change = suggest(&fake, json!({ "scheduled_id": "s2" })).unwrap();
        let applied = apply_any(&fake, &fake, &change);
        assert_eq!(
            applied.result.unwrap(),
            AiApplied { can_undo: false, event_id: None, notice: String::new(), draft_id: None }
        );
        assert!(applied.undo.is_none());
        assert_eq!(*fake.calls.borrow(), [Call::CancelScheduled("s2".into())]);
        // A second tap finds it no longer scheduled.
        assert!(apply_any(&fake, &fake, &change).result.is_err());
        assert_eq!(fake.calls.borrow().len(), 1);
    }

    #[test]
    fn the_list_is_data_one_line_each() {
        let fake = fake();
        let lines = list(&Look(&fake), chrono_tz::Europe::Istanbul).unwrap();
        assert_eq!(lines[0], "2 scheduled messages, the soonest first, with the local date and time each is sent.");
        assert_eq!(lines[1], "id=s1 | 2026-11-08 04:06 | to: ann@example.test, bo@example.test | Plan s1");
        fake.scheduled.borrow_mut().clear();
        assert_eq!(list(&Look(&fake), chrono_tz::UTC).unwrap(), ["No messages are scheduled."]);
    }
}
