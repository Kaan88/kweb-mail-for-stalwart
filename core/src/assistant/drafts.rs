//! Drafts the chat suggests: a reply, a reply to everyone or a new mail, saved in Drafts and
//! never sent. The card shows the recipients, the subject and the whole text; on the user's tap
//! the draft is made through the app's own compose path and opened in Compose, where only the user
//! can send it. Never automatic.
//!
//! A reply's recipients are the app's own reply rules, never the model's; a new mail's come from
//! the model and each one that is not in the conversation, the user's contacts or the user's own
//! addresses is flagged on the card. There is no Bcc and there are no files. A message that was
//! encrypted is never answered this way, so no decrypted text is quoted into a draft that goes to
//! the server. The Undo throws the draft away only while it is still exactly as it was saved.
//!
//! No network code, no `Store` and no `Core` in this file.

use std::collections::HashSet;

use serde_json::Value;

use super::{
    changes::{Applied, Undo, Writer},
    prompts,
    tools::{optional_id, text_arg, Env, Look, DRAFT_CHARS, DRAFT_RECIPIENTS, NO_MESSAGE},
};
use crate::{
    compose::rules,
    model::{Address, AiApplied, AiChange, AiDraftEdit, AiMessageRef, AiRecipient, MessageHeader},
    Error, Result,
};

pub const ENCRYPTED: &str = "that message was encrypted; the assistant does not write a draft that answers it";
const CHANGED: &str = "the conversation changed since the draft was suggested; suggest it again";
const BAD_KIND: &str = "the argument 'kind' must be reply, reply_all or new";
const NO_TEXT: &str = "the argument 'text' is missing";
const TOO_LONG: &str = "the text is too long; write at most 12,000 characters";
const NO_TO: &str = "a new mail needs at least one address in 'to'";
const TOO_MANY: &str = "a draft can have at most 20 recipients";
const REPLY_ADDRESSES: &str =
    "a reply goes to the people the app's reply rules choose; leave out 'to' and 'cc', or use kind new";
const BAD_NAME: &str = "a recipient's name cannot hold <, > or @";
const NO_SUBJECT: &str = "a new mail needs a subject";
pub const EDIT_ADDS: &str = "an edit can only take recipients off the draft; add them in Compose";
pub const EDIT_NO_TO: &str = "the draft needs at least one recipient in To";
pub const EDIT_NO_SUBJECT: &str = "the draft needs a subject";
pub const EDIT_SUBJECT: &str = "the subject must be one line of at most 300 characters";
/// The longest subject, in characters.
const SUBJECT_CHARS: usize = 300;
/// The longest name of a recipient.
const NAME_CHARS: usize = 120;

fn refuse<T>(sentence: &str) -> Result<T> {
    Err(Error::invalid(sentence))
}

/// Whether a change is one of this file's.
pub fn is_own(change: &AiChange) -> bool {
    matches!(change, AiChange::SaveDraft { .. })
}

/// A draft opens in Compose: it is done only by its own tap, never in a batch.
pub fn one_at_a_time(change: &AiChange) -> bool {
    is_own(change)
}

/// What the writer makes: the draft exactly as the card shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct DraftSpec {
    /// The message answered; None for a new mail.
    pub reply_to: Option<String>,
    pub reply_all: bool,
    pub to: Vec<Address>,
    pub cc: Vec<Address>,
    pub subject: String,
    pub text: String,
    pub zone: String,
}

/// The text of a draft the chat wrote above what the app made (a reply's quote, a signature).
pub fn with_text(body: &str, text: &str) -> String {
    let text = text.trim();
    match body {
        "" => text.to_string(),
        body if body.starts_with('\n') => format!("{text}{body}"),
        body => format!("{text}\n\n{body}"),
    }
}

/// One address the model gave: `name <address>` or the address alone.
fn parse_address(raw: &str) -> Result<Address> {
    let raw = prompts::flatten(raw);
    let raw = raw.trim();
    let (name, email) = match (raw.rfind('<'), raw.ends_with('>')) {
        (Some(at), true) => (raw[..at].trim().trim_matches('"').trim(), raw[at + 1..raw.len() - 1].trim()),
        _ => ("", raw),
    };
    if name.contains(['<', '>', '@']) {
        return refuse(BAD_NAME);
    }
    if !rules::valid_address(email) {
        return Err(Error::invalid(format!(
            "\"{}\" is not a mail address",
            email.chars().take(NAME_CHARS).collect::<String>()
        )));
    }
    Ok(Address { name: name.chars().take(NAME_CHARS).collect(), email: email.to_string() })
}

fn addresses_arg(args: &Value, key: &str) -> Result<Vec<Address>> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::String(one)) if one.trim().is_empty() => Ok(Vec::new()),
        Some(Value::String(one)) => Ok(vec![parse_address(one)?]),
        Some(Value::Array(list)) => list
            .iter()
            .map(|item| match item {
                Value::String(text) => parse_address(text),
                _ => Err(Error::invalid(format!("the argument '{key}' must be a list of mail addresses"))),
            })
            .collect(),
        Some(_) => Err(Error::invalid(format!("the argument '{key}' must be a list of mail addresses"))),
    }
}

/// Every address of a list once, without regard to case; the ones in `seen` are left out.
fn once(list: Vec<Address>, seen: &mut HashSet<String>) -> Vec<Address> {
    list.into_iter().filter(|a| seen.insert(rules::address_key(&a.email))).collect()
}

/// The addresses a card counts as known: the user's own, the user's contacts' (not the ones this
/// chat added) and everyone on the conversation `thread` (when there is one). For a reply that is
/// the conversation answered; for a new mail only the one the chat was opened about, never a
/// message the model names.
fn known_addresses(look: &Look<'_>, thread: Option<&str>) -> Result<HashSet<String>> {
    let mut known: HashSet<String> = look.own_addresses()?.iter().map(|a| rules::address_key(a)).collect();
    let added: HashSet<String> = look.chat_added().iter().map(|a| rules::address_key(a)).collect();
    for (_, contact) in look.contacts("")? {
        known.extend(contact.emails.iter().map(|e| rules::address_key(&e.value)).filter(|a| !added.contains(a)));
    }
    if let Some(thread) = thread {
        for h in &look.thread_of(thread)? {
            known.insert(rules::address_key(&h.from_email));
            known.extend(h.to.iter().map(|a| rules::address_key(&a.email)));
            if let Ok(body) = look.body_of(&h.id) {
                for a in body.to.iter().chain(&body.cc).chain(&body.reply_to) {
                    known.insert(rules::address_key(&a.email));
                }
            }
        }
    }
    Ok(known)
}

fn recipients(list: &[Address], known: &HashSet<String>) -> Vec<AiRecipient> {
    list.iter()
        .map(|a| AiRecipient {
            name: a.name.clone(),
            email: a.email.clone(),
            known: known.contains(&rules::address_key(&a.email)),
        })
        .collect()
}

/// Who a reply to `header` goes to, by the app's own reply rules.
fn reply_recipients(look: &Look<'_>, header: &MessageHeader, all: bool) -> Result<rules::Recipients> {
    let body = look.body_of(&header.id)?;
    let own: HashSet<String> = look.own_addresses()?.iter().map(|a| rules::address_key(a)).collect();
    let sender = Address { name: header.from_name.clone(), email: header.from_email.clone() };
    Ok(rules::reply_recipients(all, &body.reply_to, &sender, &body.to, &body.cc, &own))
}

/// The message answered, from the cache, if it may be answered.
fn source(look: &Look<'_>, id: &str) -> Result<MessageHeader> {
    let header = look.header(id)?.ok_or_else(|| Error::invalid(NO_MESSAGE))?;
    if look.is_encrypted(id)? {
        return refuse(ENCRYPTED);
    }
    Ok(header)
}

fn one_line(text: &str, max: usize) -> String {
    let line: String = prompts::flatten(text).trim().chars().take(max).collect();
    line.trim_end().to_string()
}

pub(super) fn propose(look: &Look<'_>, env: &Env<'_>, args: &Value) -> Result<AiChange> {
    let reply_all = match text_arg(args, "kind")?.map(str::trim) {
        Some("reply") => Some(false),
        Some("reply_all") => Some(true),
        Some("new") => None,
        _ => return refuse(BAD_KIND),
    };
    let text = text_arg(args, "text")?.unwrap_or("").trim().to_string();
    if text.is_empty() {
        return refuse(NO_TEXT);
    }
    if text.chars().count() > DRAFT_CHARS {
        return refuse(TOO_LONG);
    }
    let subject = text_arg(args, "subject")?.map(|s| one_line(s, SUBJECT_CHARS)).filter(|s| !s.is_empty());
    let message_id = optional_id(args, "message_id")?;
    let (to, cc) = (addresses_arg(args, "to")?, addresses_arg(args, "cc")?);
    let folders = look.folders()?;
    match reply_all {
        Some(all) => {
            if !to.is_empty() || !cc.is_empty() {
                return refuse(REPLY_ADDRESSES);
            }
            let Some(id) = message_id else { return refuse("a reply needs 'message_id'") };
            let header = source(look, &id)?;
            let answer = reply_recipients(look, &header, all)?;
            let mut known = known_addresses(look, Some(&header.thread_id))?;
            known.insert(rules::address_key(&header.from_email));
            Ok(AiChange::SaveDraft {
                reply_to: Some(super::changes::message_ref(&header, &folders)),
                reply_all: all,
                to: recipients(&answer.to, &known),
                cc: recipients(&answer.cc, &known),
                subject: subject.unwrap_or_else(|| rules::reply_subject(&header.subject)),
                text,
                zone: env.zone.to_string(),
            })
        }
        None => {
            let mut seen = HashSet::new();
            let (to, cc) = (once(to, &mut seen), once(cc, &mut seen));
            if to.is_empty() {
                return refuse(NO_TO);
            }
            if to.len() + cc.len() > DRAFT_RECIPIENTS {
                return refuse(TOO_MANY);
            }
            let Some(subject) = subject else { return refuse(NO_SUBJECT) };
            let known = known_addresses(look, look.about_thread().as_deref())?;
            Ok(AiChange::SaveDraft {
                reply_to: None,
                reply_all: false,
                to: recipients(&to, &known),
                cc: recipients(&cc, &known),
                subject,
                text,
                zone: env.zone.to_string(),
            })
        }
    }
}

fn emails(list: &[AiRecipient]) -> Vec<String> {
    list.iter().map(|r| rules::address_key(&r.email)).collect()
}

fn addresses(list: &[AiRecipient]) -> Vec<Address> {
    list.iter().map(|r| Address { name: r.name.clone(), email: r.email.clone() }).collect()
}

/// The card of `change` as the user edited it: only recipients the card had, each kept in its own
/// list with its flag and in the card's order, and the new subject and text, checked as a proposal
/// is (at least one recipient in To, a subject of one line, a text within the limit). The reply it
/// answers, the kind and the zone stay the card's. Nothing is added: no address, no Bcc, no file.
pub fn edited(change: &AiChange, edit: &AiDraftEdit) -> Result<AiChange> {
    let AiChange::SaveDraft { reply_to, reply_all, to, cc, zone, .. } = change else {
        return refuse("that is no draft");
    };
    let keep = |list: &[AiRecipient], wanted: &[String]| -> Result<Vec<AiRecipient>> {
        let wanted: HashSet<String> = wanted.iter().map(|a| rules::address_key(a.trim())).collect();
        let had: HashSet<String> = list.iter().map(|r| rules::address_key(&r.email)).collect();
        if !wanted.is_subset(&had) {
            return refuse(EDIT_ADDS);
        }
        Ok(list.iter().filter(|r| wanted.contains(&rules::address_key(&r.email))).cloned().collect())
    };
    let (to, cc) = (keep(to, &edit.to)?, keep(cc, &edit.cc)?);
    if to.is_empty() {
        return refuse(EDIT_NO_TO);
    }
    let subject = edit.subject.trim();
    if subject.is_empty() {
        return refuse(EDIT_NO_SUBJECT);
    }
    if subject.chars().any(char::is_control) || subject.chars().count() > SUBJECT_CHARS {
        return refuse(EDIT_SUBJECT);
    }
    let text = edit.text.trim();
    if text.is_empty() {
        return refuse(NO_TEXT);
    }
    if text.chars().count() > DRAFT_CHARS {
        return refuse(TOO_LONG);
    }
    Ok(AiChange::SaveDraft {
        reply_to: reply_to.clone(),
        reply_all: *reply_all,
        to,
        cc,
        subject: subject.to_string(),
        text: text.to_string(),
        zone: zone.clone(),
    })
}

/// Checks the card against the mailbox now and saves the draft once.
pub(super) fn apply(look: &Look<'_>, writer: &dyn Writer, change: &AiChange) -> Applied {
    apply_as(look, writer, change, change)
}

/// Checks the card the chat suggested (`shown`) against the mailbox now, as [apply] does, and saves
/// `saved`: the same card, or that card as the user edited it ([edited]).
pub(super) fn apply_as(look: &Look<'_>, writer: &dyn Writer, shown: &AiChange, saved: &AiChange) -> Applied {
    let failed = |e: Error| Applied { result: Err(e), undo: None };
    let AiChange::SaveDraft { reply_to, reply_all, to, cc, .. } = shown else {
        return failed(Error::invalid("that is no draft"));
    };
    let AiChange::SaveDraft {
        reply_to: same_reply,
        reply_all: same_all,
        to: kept_to,
        cc: kept_cc,
        subject,
        text,
        zone,
    } = saved
    else {
        return failed(Error::invalid("that is no draft"));
    };
    if reply_to != same_reply || reply_all != same_all {
        return failed(Error::invalid("that is another draft"));
    }
    if let Err(e) = check(look, reply_to.as_ref(), *reply_all, to, cc) {
        return failed(e);
    }
    let spec = DraftSpec {
        reply_to: reply_to.as_ref().map(|m| m.id.clone()),
        reply_all: *reply_all,
        to: addresses(kept_to),
        cc: addresses(kept_cc),
        subject: subject.clone(),
        text: text.clone(),
        zone: zone.clone(),
    };
    match writer.save_chat_draft(&spec) {
        Ok(saved) => Applied {
            result: Ok(AiApplied {
                can_undo: true,
                event_id: None,
                notice: String::new(),
                draft_id: Some(saved.id.clone()),
            }),
            undo: Some(Undo::Draft { saved: Box::new(saved) }),
        },
        Err(e) => failed(e),
    }
}

fn check(
    look: &Look<'_>,
    reply_to: Option<&AiMessageRef>,
    all: bool,
    to: &[AiRecipient],
    cc: &[AiRecipient],
) -> Result<()> {
    let Some(message) = reply_to else { return Ok(()) };
    let header = source(look, &message.id)?;
    let now = reply_recipients(look, &header, all)?;
    let same = |now: &[Address], shown: &[AiRecipient]| {
        now.iter().map(|a| rules::address_key(&a.email)).collect::<Vec<_>>() == emails(shown)
    };
    if !same(&now.to, to) || !same(&now.cc, cc) {
        return refuse(CHANGED);
    }
    Ok(())
}

/// Whether a message's structure holds an encrypted part anywhere (also inside a signed one):
/// OpenPGP/MIME, or S/MIME data that may be encrypted.
pub fn has_encrypted_part(tree: &crate::crypto::mime::TypeTree) -> bool {
    let media = tree.media.to_ascii_lowercase();
    media == "multipart/encrypted"
        || media == "application/pgp-encrypted"
        || media.ends_with("pkcs7-mime")
        || tree.children.iter().any(has_encrypted_part)
}

/// Whether a text (plain or HTML) carries an armored OpenPGP message.
pub fn armored(text: Option<&str>) -> bool {
    text.is_some_and(|t| t.contains("-----BEGIN PGP MESSAGE-----"))
}

/// Whether a draft as stored is still the one the chat saved: the recipients, the subject, the
/// text and the files.
pub fn unchanged(now: &crate::model::Draft, saved: &crate::model::Draft) -> bool {
    now.formats == saved.formats
        && now.protection == saved.protection
        && now.to == saved.to
        && now.cc == saved.cc
        && now.bcc == saved.bcc
        && now.subject == saved.subject
        && now.body == saved.body
        && now.attachments == saved.attachments
        && now.identity_id == saved.identity_id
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
    use crate::model::{AiActionMode, AiRisk, AiToolKind};

    const ENV: Env<'static> = Env {
        zone: "Europe/Istanbul",
        now: 1_794_000_000,
        actions: AiActionMode::AskFirst,
        limits: crate::assistant::request::Limits::SMALL,
    };

    fn suggest(fake: &Fake, args: Value) -> Result<AiChange> {
        changes::propose(fake, &ENV, AiToolKind::SaveDraft, &args)
    }

    #[test]
    fn a_reply_goes_to_whom_the_app_says_and_is_saved_never_sent() {
        let fake = Fake::with_mail(1);
        let change =
            suggest(&fake, json!({ "kind": "reply", "message_id": "m1", "text": "Yes, Friday works." })).unwrap();
        let AiChange::SaveDraft { reply_to, to, cc, subject, .. } = &change else { panic!() };
        assert_eq!(reply_to.as_ref().unwrap().id, "m1");
        assert_eq!((to.len(), to[0].email.as_str(), to[0].known, cc.len()), (1, "ann@example.test", true, 0));
        assert_eq!(subject, "Re: Subject m1");
        assert_eq!(changes::risk(&change), AiRisk::Change);
        assert!(!automatic(&change, changes::risk(&change)) && one_at_a_time(&change));
        let applied = changes::apply(&fake, &fake, &change);
        let done = applied.result.unwrap();
        assert!(done.can_undo && done.draft_id.as_deref() == Some("d1"));
        let Some(Call::Draft(spec)) = fake.calls.borrow().last().cloned() else { panic!() };
        assert_eq!(
            (spec.reply_to.as_deref(), spec.to.len(), spec.text.as_str()),
            (Some("m1"), 1, "Yes, Friday works.")
        );
        let undo = applied.undo.unwrap();
        assert!(changes::may_retry(&undo));
        changes::undo(&fake, &undo).unwrap();
        assert!(fake.drafts.borrow().is_empty());
    }

    #[test]
    fn a_draft_changed_by_the_user_is_kept_by_the_undo() {
        let fake = Fake::with_mail(1);
        let change = suggest(&fake, json!({ "kind": "reply", "message_id": "m1", "text": "Yes." })).unwrap();
        let undo = changes::apply(&fake, &fake, &change).undo.unwrap();
        fake.drafts.borrow_mut()[0].body.push_str(" And more.");
        assert!(changes::undo(&fake, &undo).is_err());
        assert_eq!(fake.drafts.borrow().len(), 1);
    }

    #[test]
    fn a_reply_takes_no_addresses_and_encrypted_mail_is_not_answered() {
        let fake = Fake::with_mail(1);
        let err = |args| suggest(&fake, args).unwrap_err().to_string();
        assert_eq!(
            err(json!({ "kind": "reply", "message_id": "m1", "text": "x", "to": ["a@b.test"] })),
            REPLY_ADDRESSES
        );
        assert_eq!(err(json!({ "kind": "forward", "message_id": "m1", "text": "x" })), BAD_KIND);
        assert_eq!(err(json!({ "kind": "reply", "message_id": "m1", "text": " " })), NO_TEXT);
        fake.encrypted.borrow_mut().insert("m1".into());
        assert_eq!(err(json!({ "kind": "reply", "message_id": "m1", "text": "x" })), ENCRYPTED);
    }

    #[test]
    fn a_message_that_became_encrypted_or_changed_is_refused_at_the_tap() {
        let fake = Fake::with_mail(1);
        let change = suggest(&fake, json!({ "kind": "reply_all", "message_id": "m1", "text": "Yes." })).unwrap();
        fake.encrypted.borrow_mut().insert("m1".into());
        assert_eq!(changes::apply(&fake, &fake, &change).result.unwrap_err().to_string(), ENCRYPTED);
        fake.encrypted.borrow_mut().clear();
        fake.edit("m1", |m| m.from_email = "bob@example.test".into());
        assert_eq!(changes::apply(&fake, &fake, &change).result.unwrap_err().to_string(), CHANGED);
        assert!(fake.drafts.borrow().is_empty());
    }

    #[test]
    fn a_new_mail_flags_addresses_nobody_knows() {
        let fake = Fake::with_mail(1);
        let new = json!({ "kind": "new", "to": ["ann@example.test", "zoe@x.test"], "subject": "s", "text": "x", "message_id": "m1" });
        // A message the model names makes no address known; the chat's own conversation does.
        let AiChange::SaveDraft { to, .. } = suggest(&fake, new.clone()).unwrap() else { panic!() };
        assert_eq!(to.iter().map(|r| r.known).collect::<Vec<_>>(), [false, true]);
        // A contact this chat added counts for nothing.
        fake.added.borrow_mut().push("ZOE@x.test".into());
        let AiChange::SaveDraft { to, .. } = suggest(&fake, new).unwrap() else { panic!() };
        assert_eq!(to.iter().map(|r| r.known).collect::<Vec<_>>(), [false, false]);
        fake.added.borrow_mut().clear();
        assert_eq!(
            suggest(
                &fake,
                json!({ "kind": "new", "to": ["Boss <boss@x.test> <evil@y.test>"], "subject": "s", "text": "x" })
            )
            .unwrap_err()
            .to_string(),
            BAD_NAME
        );
        *fake.about.borrow_mut() = Some("t-m1".into());
        let change = suggest(
            &fake,
            json!({
                "kind": "new",
                "to": ["Ann <ann@example.test>", "stranger@else.test"],
                "cc": ["ANN@example.test", "zoe@x.test"],
                "subject": "Lunch\nplans",
                "text": "Shall we?",
                "message_id": "m1",
            }),
        )
        .unwrap();
        let AiChange::SaveDraft { to, cc, subject, reply_to: None, .. } = &change else { panic!() };
        assert_eq!(subject, "Lunch plans");
        assert_eq!(
            to.iter().map(|r| (r.email.as_str(), r.known)).collect::<Vec<_>>(),
            [("ann@example.test", true), ("stranger@else.test", false)]
        );
        assert_eq!(to[0].name, "Ann");
        // The copy of Ann is dropped; Zoë is a contact.
        assert_eq!(cc.iter().map(|r| (r.email.as_str(), r.known)).collect::<Vec<_>>(), [("zoe@x.test", true)]);
        let err = |args| suggest(&fake, args).unwrap_err().to_string();
        assert_eq!(err(json!({ "kind": "new", "subject": "s", "text": "x" })), NO_TO);
        assert_eq!(err(json!({ "kind": "new", "to": ["a@b.test"], "text": "x" })), NO_SUBJECT);
        assert!(err(json!({ "kind": "new", "to": ["not an address"], "subject": "s", "text": "x" }))
            .contains("not a mail address"));
        let many: Vec<String> = (0..21).map(|i| format!("p{i}@x.test")).collect();
        assert_eq!(err(json!({ "kind": "new", "to": many, "subject": "s", "text": "x" })), TOO_MANY);
    }

    fn edit(to: &[&str], cc: &[&str], subject: &str, text: &str) -> AiDraftEdit {
        AiDraftEdit {
            to: to.iter().map(|s| s.to_string()).collect(),
            cc: cc.iter().map(|s| s.to_string()).collect(),
            subject: subject.into(),
            text: text.into(),
        }
    }

    #[test]
    fn an_edited_card_saves_what_the_user_kept_and_nothing_more() {
        let fake = Fake::with_mail(1);
        let change = suggest(
            &fake,
            json!({ "kind": "new", "to": ["ann@example.test", "zoe@x.test"], "cc": ["c@x.test"], "subject": "s", "text": "x" }),
        )
        .unwrap();
        let ok = edit(&["zoe@x.test"], &["C@X.test"], "  New subject ", "\nNew text.\n");
        let edited = edited(&change, &ok).unwrap();
        let AiChange::SaveDraft { to, cc, subject, text, reply_to: None, .. } = &edited else { panic!() };
        // The card's own entries, flags and order; the subject and text trimmed.
        assert_eq!(to.iter().map(|r| (r.email.as_str(), r.known)).collect::<Vec<_>>(), [("zoe@x.test", true)]);
        assert_eq!(cc.iter().map(|r| r.email.as_str()).collect::<Vec<_>>(), ["c@x.test"]);
        assert_eq!((subject.as_str(), text.as_str()), ("New subject", "New text."));
        let applied = changes::apply_edited(&fake, &fake, &change, &ok);
        assert!(applied.result.unwrap().draft_id.is_some());
        let Some(Call::Draft(spec)) = fake.calls.borrow().last().cloned() else { panic!() };
        assert_eq!(
            (spec.to.len(), spec.cc.len(), spec.subject.as_str(), spec.text.as_str()),
            (1, 1, "New subject", "New text.")
        );
        // The Undo throws it away while it is unchanged.
        changes::undo(&fake, &applied.undo.unwrap()).unwrap();
        assert!(fake.drafts.borrow().is_empty());
    }

    #[test]
    fn an_edit_never_adds_and_is_checked_like_a_proposal() {
        let fake = Fake::with_mail(1);
        let change = suggest(
            &fake,
            json!({ "kind": "new", "to": ["ann@example.test"], "cc": ["c@x.test"], "subject": "s", "text": "x" }),
        )
        .unwrap();
        let err = |e: AiDraftEdit| edited(&change, &e).unwrap_err().to_string();
        assert_eq!(err(edit(&["ann@example.test", "new@x.test"], &[], "s", "x")), EDIT_ADDS);
        // Moving an address from Cc to To is adding it to To.
        assert_eq!(err(edit(&["c@x.test"], &[], "s", "x")), EDIT_ADDS);
        assert_eq!(err(edit(&[], &["c@x.test"], "s", "x")), EDIT_NO_TO);
        assert_eq!(err(edit(&["ann@example.test"], &[], " ", "x")), EDIT_NO_SUBJECT);
        assert_eq!(err(edit(&["ann@example.test"], &[], "a\nb", "x")), EDIT_SUBJECT);
        assert_eq!(err(edit(&["ann@example.test"], &[], &"s".repeat(301), "x")), EDIT_SUBJECT);
        assert_eq!(err(edit(&["ann@example.test"], &[], "s", " \n")), NO_TEXT);
        assert_eq!(err(edit(&["ann@example.test"], &[], "s", &"x".repeat(DRAFT_CHARS + 1))), TOO_LONG);
        let other = AiChange::MoveToTrash { messages: vec![] };
        assert!(edited(&other, &edit(&["ann@example.test"], &[], "s", "x")).is_err());
        assert!(changes::apply_edited(&fake, &fake, &other, &edit(&["a@b.test"], &[], "s", "x")).result.is_err());
        assert!(fake.drafts.borrow().is_empty());
    }

    #[test]
    fn an_edited_reply_is_checked_against_the_card_the_chat_made() {
        let fake = Fake::with_mail(1);
        let change = suggest(&fake, json!({ "kind": "reply", "message_id": "m1", "text": "Yes." })).unwrap();
        let ok = edit(&["ann@example.test"], &[], "Re: other", "Sure.");
        fake.encrypted.borrow_mut().insert("m1".into());
        assert_eq!(changes::apply_edited(&fake, &fake, &change, &ok).result.unwrap_err().to_string(), ENCRYPTED);
        fake.encrypted.borrow_mut().clear();
        fake.edit("m1", |m| m.from_email = "bob@example.test".into());
        assert_eq!(changes::apply_edited(&fake, &fake, &change, &ok).result.unwrap_err().to_string(), CHANGED);
        assert!(fake.drafts.borrow().is_empty());
    }

    #[test]
    fn an_encrypted_part_is_found_inside_a_signed_one_and_in_html() {
        use crate::crypto::mime::TypeTree;
        let leaf = |m: &str| TypeTree { media: m.into(), children: vec![] };
        let signed = TypeTree {
            media: "multipart/signed".into(),
            children: vec![
                TypeTree { media: "multipart/encrypted".into(), children: vec![leaf("application/pgp-encrypted")] },
                leaf("application/pgp-signature"),
            ],
        };
        assert!(has_encrypted_part(&signed));
        assert!(has_encrypted_part(&leaf("application/x-pkcs7-mime")));
        let plain = TypeTree {
            media: "multipart/signed".into(),
            children: vec![leaf("text/plain"), leaf("application/pgp-signature")],
        };
        assert!(!has_encrypted_part(&plain));
        assert!(armored(Some("<p>-----BEGIN PGP MESSAGE-----</p>")));
        assert!(!armored(Some("-----BEGIN PGP SIGNED MESSAGE-----")) && !armored(None));
    }

    #[test]
    fn the_text_goes_above_what_the_app_made() {
        assert_eq!(with_text("", " Hi "), "Hi");
        assert_eq!(with_text("\n\nOn Monday Ann wrote:", "Hi"), "Hi\n\nOn Monday Ann wrote:");
        assert_eq!(with_text("-- \nMe", "Hi"), "Hi\n\n-- \nMe");
    }
}
