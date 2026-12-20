//! Trusted senders from the chat: the senders whose remote pictures load without a tap, listed
//! (read only), one added from a message's sender, one taken off. Adding is a Confirm card done
//! only by its own tap (pictures tell the sender that the mail was opened), never automatic,
//! never in a batch; taking one off is an ordinary card that asks. Each has an Undo.
//!
//! The list is the user's own account's. It never makes pictures load in a shared account or in
//! S/MIME content (`reading::may_load`), and a sender is never taken from encrypted mail, from
//! Junk or from the Trash. No network code here.

use serde_json::Value;

use super::{
    changes::{message_ref, role_of, Applied, Undo, Writer},
    tools::{field, id_arg, text_arg, Look, FROM_CHARS, NO_MESSAGE},
};
use crate::{
    model::{AiApplied, AiChange, AiRisk},
    reading::sender_key,
    Error, Result,
};

const NO_SENDER: &str = "that message has no sender address";
const JUNK: &str = "mail in Junk or the Trash is not trusted: its pictures would tell the sender the mail was opened";
const ENCRYPTED: &str =
    "pictures never load by themselves in encrypted or S/MIME mail; the assistant does not trust a \
     sender from it";
const TRUSTED: &str = "that sender is trusted already";
const NOT_TRUSTED: &str = "that sender is not trusted; use an address from list_trusted_senders";
const BAD_SENDER: &str = "the argument 'sender' must be one mail address";
/// The most senders `list_trusted_senders` lists.
const LISTED: usize = 200;
const ADDRESS_CHARS: usize = 254;

fn refuse<T>(sentence: &str) -> Result<T> {
    Err(Error::invalid(sentence))
}

/// Whether a change is one of this file's.
pub fn is_own(change: &AiChange) -> bool {
    matches!(change, AiChange::TrustSender { .. } | AiChange::UntrustSender { .. })
}

/// Trusting asks for a confirmation on its card; taking one off is an ordinary change.
pub fn risk(change: &AiChange) -> AiRisk {
    match change {
        AiChange::TrustSender { .. } => AiRisk::Confirm,
        _ => AiRisk::Change,
    }
}

/// Trusting is done only by its own tap: never in a batch.
pub fn one_at_a_time(change: &AiChange) -> bool {
    matches!(change, AiChange::TrustSender { .. })
}

/// An address as the list keeps it, or None when it is no plain address.
fn address_of(text: &str) -> Option<String> {
    let key = sender_key(text);
    let plain = !key.is_empty()
        && key.chars().count() <= ADDRESS_CHARS
        && key.contains('@')
        && !key.chars().any(|c| c.is_control() || c.is_whitespace() || matches!(c, '<' | '>' | ',' | ';'));
    plain.then_some(key)
}

/// `list_trusted_senders`: one address per line.
pub(super) fn list(look: &Look<'_>) -> Result<Vec<String>> {
    let senders = look.trusted_senders()?;
    let mut lines = vec![match senders.len() {
        0 => "No sender is trusted: remote pictures wait for a tap in every message.".to_string(),
        n if n > LISTED => {
            format!("{n} trusted senders (their remote pictures load without a tap); the first {LISTED}.")
        }
        n => format!("{n} trusted senders (their remote pictures load without a tap)."),
    }];
    lines.extend(senders.iter().take(LISTED).map(|s| field(s, FROM_CHARS * 2)));
    Ok(lines)
}

/// `trust_sender` (from a message) and `untrust_sender` (an address of the list).
pub(super) fn propose(look: &Look<'_>, untrust: bool, args: &Value) -> Result<AiChange> {
    let trusted = look.trusted_senders()?;
    let listed = |address: &str| trusted.iter().any(|t| sender_key(t) == address);
    if untrust {
        let address = address_of(text_arg(args, "sender")?.unwrap_or("")).ok_or_else(|| Error::invalid(BAD_SENDER))?;
        if !listed(&address) {
            return refuse(NOT_TRUSTED);
        }
        return Ok(AiChange::UntrustSender { address });
    }
    let id = id_arg(args, "message_id")?;
    let header = look.header(&id)?.ok_or_else(|| Error::invalid(NO_MESSAGE))?;
    let address = address_of(&header.from_email).ok_or_else(|| Error::invalid(NO_SENDER))?;
    let folders = look.folders()?;
    let in_junk = header
        .mailbox_ids
        .iter()
        .any(|m| folders.iter().any(|f| &f.id == m && matches!(role_of(f).as_deref(), Some("junk" | "trash"))));
    if in_junk {
        return refuse(JUNK);
    }
    if look.is_encrypted(&id)? {
        return refuse(ENCRYPTED);
    }
    if listed(&address) {
        return refuse(TRUSTED);
    }
    Ok(AiChange::TrustSender { address, messages: vec![message_ref(&header, &folders)] })
}

/// Reads the list again and changes it once; already as the card wants it is done, with nothing
/// to take back.
pub(super) fn apply(look: &Look<'_>, writer: &dyn Writer, change: &AiChange) -> Applied {
    let done = |undo: Option<Undo>| Applied {
        result: Ok(AiApplied { can_undo: undo.is_some(), event_id: None, notice: String::new(), draft_id: None }),
        undo,
    };
    let failed = |e: Error| Applied { result: Err(e), undo: None };
    let (address, trust) = match change {
        AiChange::TrustSender { address, .. } => (address, true),
        AiChange::UntrustSender { address } => (address, false),
        _ => return failed(Error::invalid("that is no change of this kind")),
    };
    let Some(address) = address_of(address) else { return failed(Error::invalid(BAD_SENDER)) };
    let listed = match look.trusted_senders() {
        Ok(list) => list.iter().any(|t| sender_key(t) == address),
        Err(e) => return failed(e),
    };
    if listed == trust {
        return done(None);
    }
    let written = if trust { writer.trust_sender(&address) } else { writer.untrust_sender(&address) };
    match written {
        Ok(()) if trust => done(Some(Undo::Untrust { address })),
        Ok(()) => done(Some(Undo::Trust { address })),
        Err(e) => failed(super::abilities::server_refused(e)),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{
        super::{
            changes::{self, apply as apply_any, automatic, undo},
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

    fn suggest(fake: &Fake, kind: AiToolKind, args: Value) -> Result<AiChange> {
        changes::propose(fake, &ENV, kind, &args)
    }

    fn refused(fake: &Fake, kind: AiToolKind, args: Value) -> String {
        match suggest(fake, kind, args) {
            Err(Error::Invalid { msg }) => msg,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_sender_is_trusted_from_a_message_on_its_own_tap() {
        let fake = Fake::with_mail(3);
        fake.edit("m1", |m| m.from_email = " Ann@Example.TEST ".into());
        let change = suggest(&fake, AiToolKind::TrustSender, json!({ "message_id": "m1" })).unwrap();
        let AiChange::TrustSender { address, messages } = &change else { panic!("{change:?}") };
        assert_eq!((address.as_str(), messages.len(), messages[0].id.as_str()), ("ann@example.test", 1, "m1"));
        assert_eq!(changes::risk(&change), AiRisk::Confirm);
        assert!(one_at_a_time(&change) && !automatic(&change, AiRisk::Change));
        assert!(fake.calls.borrow().is_empty());

        let applied = apply_any(&fake, &fake, &change);
        assert!(applied.result.unwrap().can_undo);
        assert_eq!(*fake.calls.borrow(), [Call::Trust("ann@example.test".into(), true)]);
        assert_eq!(*fake.trusted.borrow(), ["ann@example.test"]);
        // Trusted now: a second card is refused, a second tap does nothing.
        assert_eq!(refused(&fake, AiToolKind::TrustSender, json!({ "message_id": "m2" })), TRUSTED);
        let again = apply_any(&fake, &fake, &change);
        assert!(!again.result.unwrap().can_undo && again.undo.is_none());
        // Undo takes it off again.
        undo(&fake, &applied.undo.unwrap()).unwrap();
        assert!(fake.trusted.borrow().is_empty());
        assert!(changes::may_retry(&Undo::Untrust { address: "a@b".into() }));
    }

    #[test]
    fn no_sender_is_trusted_from_junk_trash_encrypted_mail_or_no_address() {
        let fake = Fake::with_mail(4);
        fake.edit("m1", |m| m.mailbox_ids = vec!["junk".into()]);
        fake.edit("m2", |m| m.mailbox_ids = vec!["bin".into()]);
        fake.encrypted.borrow_mut().insert("m3".into());
        fake.edit("m4", |m| m.from_email = "undisclosed".into());
        let trust = |id: &str| refused(&fake, AiToolKind::TrustSender, json!({ "message_id": id }));
        assert_eq!(trust("m1"), JUNK);
        assert_eq!(trust("m2"), JUNK);
        assert_eq!(trust("m3"), ENCRYPTED);
        assert_eq!(trust("m4"), NO_SENDER);
        assert_eq!(trust("nope"), NO_MESSAGE);
        assert!(fake.calls.borrow().is_empty());
    }

    #[test]
    fn a_trusted_sender_is_taken_off_and_put_back() {
        let fake = Fake::new();
        *fake.trusted.borrow_mut() = vec!["bo@example.test".into()];
        let change = suggest(&fake, AiToolKind::UntrustSender, json!({ "sender": " BO@example.test" })).unwrap();
        assert_eq!(change, AiChange::UntrustSender { address: "bo@example.test".into() });
        // An ordinary card: it asks (never automatic), and it may be approved with others.
        assert_eq!(changes::risk(&change), AiRisk::Change);
        assert!(!one_at_a_time(&change) && !automatic(&change, AiRisk::Change));
        assert_eq!(refused(&fake, AiToolKind::UntrustSender, json!({ "sender": "cy@example.test" })), NOT_TRUSTED);
        assert_eq!(refused(&fake, AiToolKind::UntrustSender, json!({ "sender": "Bo <bo@example.test>" })), BAD_SENDER);

        let applied = apply_any(&fake, &fake, &change);
        assert!(applied.result.unwrap().can_undo);
        assert!(fake.trusted.borrow().is_empty());
        undo(&fake, &applied.undo.unwrap()).unwrap();
        assert_eq!(*fake.trusted.borrow(), ["bo@example.test"]);
        assert_eq!(
            *fake.calls.borrow(),
            [Call::Trust("bo@example.test".into(), false), Call::Trust("bo@example.test".into(), true)]
        );
    }

    #[test]
    fn the_list_is_data_one_line_each() {
        let fake = Fake::new();
        assert_eq!(
            list(&Look(&fake)).unwrap()[0],
            "No sender is trusted: remote pictures wait for a tap in every message."
        );
        *fake.trusted.borrow_mut() = vec!["a@x.test".into(), "<b>@x.test".into()];
        let lines = list(&Look(&fake)).unwrap();
        assert_eq!(
            lines,
            ["2 trusted senders (their remote pictures load without a tap).", "a@x.test", "&lt;b&gt;@x.test"]
        );
    }
}
