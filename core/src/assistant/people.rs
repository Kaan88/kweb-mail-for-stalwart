//! Contacts from the chat: finding them (read only), adding one (perhaps from a mail's sender),
//! changing one's name, first mail address, first phone number or note, and deleting one. Each
//! change is a card done only on the user's tap; none is automatic, and deleting is also never
//! done in a batch (`ai_apply_all`). Only the signed-in account's own address books: a shared
//! account is never reached. A change writes only the fields that differ, as of the state it was
//! read at, and refuses when the contact is no longer what the card showed. The Undo of a delete
//! makes the contact again from the server's own copy, with its uid.
//!
//! No network code, no `Store` and no `Core` in this file.

use serde_json::Value;

use super::{
    changes::{self, Applied, Undo, Writer},
    prompts,
    tools::{field, id_arg, text_arg, Look, ID_CHARS, LINE_TEXT_CHARS, NO_MESSAGE},
};
use crate::{
    compose::rules,
    model::{AddressBook, AiApplied, AiChange, AiContactFields, AiRisk, AiToolKind, Contact, Labeled},
    Error, Result,
};

pub(crate) const NOTHING_WRITTEN: &str = "that would write nothing";
pub(crate) const CHANGED: &str = "the contact changed since it was suggested";
const NO_BOOK: &str = "the user has no address book that can be added to";
const READ_ONLY: &str = "that contact is in an address book the user cannot change";
const CUT: &str = "that contact has a field too long to show on a card; the assistant does not change it";
pub(crate) const SECOND: &str = "that contact has more than one; the first cannot be taken away here";
const NOTHING: &str = "that changes nothing";
const NO_NAME: &str = "give the contact a name or a mail address";
const BAD_EMAIL: &str = "the argument 'email' must be one mail address";
/// The most contacts `find_contacts` lists.
const FOUND: usize = 30;
const NAME_CHARS: usize = 200;
const EMAIL_CHARS: usize = 254;
const PHONE_CHARS: usize = 60;
const NOTE_CHARS: usize = 2_000;

fn refuse<T>(sentence: &str) -> Result<T> {
    Err(Error::invalid(sentence))
}

/// Whether a change is one of this file's.
pub fn is_own(change: &AiChange) -> bool {
    matches!(change, AiChange::AddContact { .. } | AiChange::ChangeContact { .. } | AiChange::DeleteContact { .. })
}

/// Deleting asks for a confirmation on its card; the others are ordinary changes.
pub fn risk(change: &AiChange) -> AiRisk {
    match change {
        AiChange::DeleteContact { .. } => AiRisk::Confirm,
        _ => AiRisk::Change,
    }
}

/// A change that is done only by its own tap: never in a batch.
pub fn one_at_a_time(change: &AiChange) -> bool {
    matches!(change, AiChange::DeleteContact { .. })
}

fn one_line(text: &str, max: usize) -> String {
    let line: String = prompts::flatten(text).trim().chars().take(max).collect();
    line.trim_end().to_string()
}

fn note(text: &str) -> String {
    let note: String = text.trim().chars().take(NOTE_CHARS).collect();
    note.trim_end().to_string()
}

/// What a card shows of a contact. The checks compare the same form.
pub fn fields_of(contact: &Contact) -> AiContactFields {
    AiContactFields {
        name: one_line(&contact.name, NAME_CHARS),
        email: contact.emails.first().map_or(String::new(), |e| one_line(&e.value, EMAIL_CHARS)),
        phone: contact.phones.first().map_or(String::new(), |p| one_line(&p.value, PHONE_CHARS)),
        note: note(&contact.notes),
    }
}

/// `contact` with the fields of a card in place of the ones it shows; everything else stays.
pub fn with_fields(contact: &Contact, before: &AiContactFields, after: &AiContactFields) -> Contact {
    let mut out = contact.clone();
    if after.name != before.name {
        out.name = after.name.clone();
        // The parts of the old name would make it again.
        out.given_name.clear();
        out.family_name.clear();
    }
    let first = |list: &mut Vec<Labeled>, old: &str, new: &str| {
        if old == new {
            return;
        }
        match (list.is_empty(), new.is_empty()) {
            (true, false) => list.push(Labeled { label: String::new(), value: new.to_string() }),
            (false, false) => list[0].value = new.to_string(),
            (false, true) => {
                list.remove(0);
            }
            (true, true) => {}
        }
    };
    first(&mut out.emails, &before.email, &after.email);
    first(&mut out.phones, &before.phone, &after.phone);
    if after.note != before.note {
        out.notes = after.note.clone();
    }
    out
}

/// Whether the change takes away a first phone number or address while the contact has another.
pub fn loses_a_second(contact: &Contact, before: &AiContactFields, after: &AiContactFields) -> bool {
    (after.phone.is_empty() && !before.phone.is_empty() && contact.phones.len() > 1)
        || (after.email.is_empty() && !before.email.is_empty() && contact.emails.len() > 1)
}

/// The book new contacts go in: the default one the user may write, else the first such one.
fn book_for_new(books: &[AddressBook]) -> Result<&AddressBook> {
    books
        .iter()
        .find(|b| b.is_default && b.may_write)
        .or_else(|| books.iter().find(|b| b.may_write))
        .ok_or_else(|| Error::invalid(NO_BOOK))
}

/// The contact as it is now, if the assistant may change it, with its book's name. A contact
/// whose shown fields would be cut on a card is not changed or deleted: the card must show it whole.
fn own_contact(look: &Look<'_>, id: &str) -> Result<(Contact, String)> {
    let contact = look.contact(id)?;
    let books = look.address_books()?;
    let book = match books.iter().find(|b| b.id == contact.address_book_id) {
        Some(book) if book.may_write => book.name.clone(),
        _ => return refuse(READ_ONLY),
    };
    let shown = fields_of(&contact);
    let first = |list: &[Labeled]| list.first().map_or(String::new(), |l| l.value.trim().to_string());
    let whole = shown.name == contact.name.trim()
        && shown.email == first(&contact.emails)
        && shown.phone == first(&contact.phones)
        && shown.note == contact.notes.trim();
    if !whole {
        return refuse(CUT);
    }
    Ok((contact, book))
}

fn email_arg(args: &Value) -> Result<Option<String>> {
    match text_arg(args, "email")?.map(str::trim) {
        None => Ok(None),
        Some(email) if rules::valid_address(email) && email.chars().count() <= EMAIL_CHARS => {
            Ok(Some(email.to_string()))
        }
        Some(_) => refuse(BAD_EMAIL),
    }
}

/// The id of a contact that already has `email` (first or not), if there is one.
fn holder(look: &Look<'_>, email: &str) -> Result<Option<String>> {
    let key = rules::address_key(email);
    Ok(look
        .contacts(email)?
        .into_iter()
        .find(|(_, c)| c.emails.iter().any(|e| rules::address_key(&e.value) == key))
        .map(|(id, _)| id))
}

/// `find_contacts`: one line per contact.
pub(super) fn find(look: &Look<'_>, args: &Value) -> Result<Vec<String>> {
    let query = one_line(text_arg(args, "query")?.unwrap_or(""), 200);
    let found = look.contacts(&query)?;
    if found.is_empty() {
        return Ok(vec!["No contact matches.".into()]);
    }
    let books = look.address_books()?;
    let mut lines = vec![match found.len() {
        n if n > FOUND => format!("{n} contacts match; the first {FOUND}."),
        n => format!("{n} contacts."),
    }];
    lines.extend(found.iter().take(FOUND).map(|(id, c)| {
        let list = |items: &[Labeled]| items.iter().map(|i| i.value.as_str()).collect::<Vec<_>>().join(", ");
        let may_write = books.iter().any(|b| b.id == c.address_book_id && b.may_write);
        let mut line = format!(
            "id={} | {} | mail: {} | phone: {}",
            field(id, ID_CHARS),
            field(&c.name, LINE_TEXT_CHARS),
            field(&list(&c.emails), LINE_TEXT_CHARS),
            field(&list(&c.phones), LINE_TEXT_CHARS),
        );
        if !c.notes.trim().is_empty() {
            line.push_str(&format!(" | note: {}", field(&c.notes, LINE_TEXT_CHARS)));
        }
        if !may_write {
            line.push_str(" | read only");
        }
        line
    }));
    Ok(lines)
}

pub(super) fn propose(look: &Look<'_>, kind: AiToolKind, args: &Value) -> Result<AiChange> {
    let text = |key: &str, max: usize| -> Result<Option<String>> {
        Ok(text_arg(args, key)?.map(|t| if key == "note" { note(t) } else { one_line(t, max) }))
    };
    match kind {
        AiToolKind::AddContact => {
            let books = look.address_books()?;
            let book = book_for_new(&books)?;
            let from = match text_arg(args, "message_id")? {
                Some(id) if !id.trim().is_empty() => {
                    let id = super::tools::check_id(id, "message_id")?;
                    let header = look.header(&id)?.ok_or_else(|| Error::invalid(NO_MESSAGE))?;
                    Some(header)
                }
                _ => None,
            };
            let email =
                email_arg(args)?.or_else(|| from.as_ref().map(|h| h.from_email.trim().to_string())).unwrap_or_default();
            let name = text("name", NAME_CHARS)?
                .filter(|n| !n.is_empty())
                .or_else(|| from.as_ref().map(|h| one_line(&h.from_name, NAME_CHARS)))
                .unwrap_or_default();
            if name.is_empty() && email.is_empty() {
                return refuse(NO_NAME);
            }
            if !email.is_empty() {
                if let Some(id) = holder(look, &email)? {
                    return Err(Error::invalid(format!(
                        "that address is a contact already (id={}); use change_contact",
                        field(&id, ID_CHARS)
                    )));
                }
            }
            let fields = AiContactFields {
                name,
                email: one_line(&email, EMAIL_CHARS),
                phone: text("phone", PHONE_CHARS)?.unwrap_or_default(),
                note: text("note", NOTE_CHARS)?.unwrap_or_default(),
            };
            let folders = look.folders()?;
            Ok(AiChange::AddContact {
                fields,
                book_id: book.id.clone(),
                book_name: book.name.clone(),
                uid: crate::jmap::new_contact_uid()?,
                from_message: from.map(|h| changes::message_ref(&h, &folders)),
            })
        }
        AiToolKind::ChangeContact => {
            let id = id_arg(args, "contact_id")?;
            let (contact, book_name) = own_contact(look, &id)?;
            let before = fields_of(&contact);
            let mut after = before.clone();
            if let Some(name) = text("name", NAME_CHARS)? {
                if name.is_empty() {
                    return refuse("the argument 'name' cannot be empty");
                }
                after.name = name;
            }
            if let Some(email) = email_arg(args)? {
                after.email = email;
            }
            if let Some(phone) = text("phone", PHONE_CHARS)? {
                after.phone = phone;
            }
            if let Some(note) = text("note", NOTE_CHARS)? {
                after.note = note;
            }
            if after == before {
                return refuse(NOTHING);
            }
            if loses_a_second(&contact, &before, &after) {
                return refuse(SECOND);
            }
            if after.email != before.email && !after.email.is_empty() {
                if let Some(other) = holder(look, &after.email)?.filter(|other| *other != id) {
                    return Err(Error::invalid(format!(
                        "that address belongs to another contact (id={})",
                        field(&other, ID_CHARS)
                    )));
                }
            }
            let book_id = contact.address_book_id.clone();
            Ok(AiChange::ChangeContact { contact_id: id, book_id, book_name, before, after })
        }
        AiToolKind::DeleteContact => {
            let id = id_arg(args, "contact_id")?;
            let (contact, book_name) = own_contact(look, &id)?;
            let book_id = contact.address_book_id.clone();
            Ok(AiChange::DeleteContact { contact_id: id, book_id, book_name, fields: fields_of(&contact) })
        }
        _ => refuse("that tool suggests no change"),
    }
}

/// Reads the contact again, checks that it is still what the card showed, acts once.
pub(super) fn apply(look: &Look<'_>, writer: &dyn Writer, change: &AiChange) -> Applied {
    let done = |undo: Option<Undo>| Applied {
        result: Ok(AiApplied { can_undo: undo.is_some(), event_id: None, notice: String::new(), draft_id: None }),
        undo,
    };
    let failed = |e: Error, undo: Option<Undo>| Applied { result: Err(e), undo };
    match change {
        AiChange::AddContact { fields, book_id, uid, .. } => {
            let made = (|| {
                // An earlier try that went through is found by its uid, not made twice.
                if let Some(id) = writer.contact_with_uid(uid)? {
                    return Ok(id);
                }
                let books = look.address_books()?;
                let book = book_for_new(&books)?;
                if book.id != *book_id {
                    return refuse(CHANGED);
                }
                if !fields.email.is_empty() && holder(look, &fields.email)?.is_some() {
                    return refuse("that address is a contact already");
                }
                let labeled = |value: &str| match value {
                    "" => Vec::new(),
                    value => vec![Labeled { label: String::new(), value: value.to_string() }],
                };
                let contact = Contact {
                    address_book_id: book.id.clone(),
                    name: fields.name.clone(),
                    given_name: String::new(),
                    family_name: String::new(),
                    organization: String::new(),
                    emails: labeled(&fields.email),
                    phones: labeled(&fields.phone),
                    addresses: Vec::new(),
                    notes: fields.note.clone(),
                };
                writer.add_contact(&contact, uid)
            })();
            match made {
                Ok(id) => done(Some(Undo::NewContact { id, fields: fields.clone() })),
                Err(e) => failed(e, None),
            }
        }
        AiChange::ChangeContact { contact_id, book_id, before, after, .. } => {
            match own_contact(look, contact_id) {
                Ok((now, _)) if now.address_book_id == *book_id => {}
                Ok(_) => return failed(Error::invalid(CHANGED), None),
                Err(e) => return failed(e, None),
            }
            let undo = |props: String| Undo::ContactRestore { id: contact_id.clone(), props, after: after.clone() };
            match writer.change_contact(contact_id, before, after) {
                Ok(Some(props)) => done(Some(undo(props))),
                // It showed the change already: done, nothing to take back.
                Ok(None) => done(None),
                // Not known whether it was written: the Undo is kept.
                Err((e, props)) => failed(e, props.map(undo)),
            }
        }
        AiChange::DeleteContact { contact_id, book_id, fields, .. } => {
            if let Err(e) = own_contact(look, contact_id) {
                return failed(e, None);
            }
            let check = |now: &Contact| match fields_of(now) == *fields && now.address_book_id == *book_id {
                true => Ok(()),
                false => refuse(CHANGED),
            };
            match writer.delete_contact_checked(contact_id, &check) {
                Ok(raw) => done(Some(Undo::RecreateContact { raw })),
                Err((e, raw)) => failed(e, raw.map(|raw| Undo::RecreateContact { raw })),
            }
        }
        _ => failed(Error::invalid("that is no change of a contact"), None),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{
        super::{
            changes::automatic,
            tools::{
                self,
                fake::{Call, Fake},
                Env,
            },
        },
        *,
    };
    use crate::model::AiActionMode;

    const ENV: Env<'static> = Env {
        zone: "Europe/Istanbul",
        now: 1_794_000_000,
        actions: AiActionMode::AskFirst,
        limits: crate::assistant::request::Limits::SMALL,
    };

    fn suggest(fake: &Fake, kind: AiToolKind, args: Value) -> Result<AiChange> {
        changes::propose(fake, &ENV, kind, &args)
    }

    #[test]
    fn a_sender_becomes_a_contact_on_a_tap_and_the_undo_removes_it() {
        let fake = Fake::with_mail(1);
        let change =
            suggest(&fake, AiToolKind::AddContact, json!({ "message_id": "m1", "phone": "+90 555 0101" })).unwrap();
        let AiChange::AddContact { fields, book_name, from_message, uid, .. } = &change else { panic!() };
        assert!(uid.starts_with("urn:uuid:"));
        assert_eq!((fields.name.as_str(), fields.email.as_str()), ("Ann", "ann@example.test"));
        assert_eq!((book_name.as_str(), from_message.as_ref().unwrap().id.as_str()), ("Contacts", "m1"));
        assert_eq!(changes::risk(&change), AiRisk::Change);
        assert!(!automatic(&change, changes::risk(&change)) && !one_at_a_time(&change));
        let applied = changes::apply(&fake, &fake, &change);
        assert!(applied.result.unwrap().can_undo);
        assert_eq!(fake.contacts.borrow().len(), 2);
        // Asked again, it is a contact already.
        let again = suggest(&fake, AiToolKind::AddContact, json!({ "message_id": "m1" })).unwrap_err().to_string();
        assert!(again.starts_with("that address is a contact already"), "{again}");
        changes::undo(&fake, &applied.undo.unwrap()).unwrap();
        assert_eq!(fake.contacts.borrow().len(), 1);
    }

    #[test]
    fn a_change_writes_only_what_differs_and_is_checked_at_the_tap() {
        let fake = Fake::new();
        let change =
            suggest(&fake, AiToolKind::ChangeContact, json!({ "contact_id": "z1", "phone": "+49 30 999" })).unwrap();
        let AiChange::ChangeContact { before, after, .. } = &change else { panic!() };
        assert_eq!(
            (before.phone.as_str(), after.phone.as_str(), after.name.as_str()),
            ("+49 30 1234", "+49 30 999", "Zoë")
        );
        assert!(!automatic(&change, changes::risk(&change)));
        let applied = changes::apply(&fake, &fake, &change);
        applied.result.unwrap();
        assert_eq!(fake.contacts.borrow()[0].1.phones[0].value, "+49 30 999");
        assert_eq!(fake.contacts.borrow()[0].1.notes, "met at the fair", "the rest stays");
        changes::undo(&fake, &applied.undo.unwrap()).unwrap();
        assert_eq!(fake.contacts.borrow()[0].1.phones[0].value, "+49 30 1234");
        // Changed elsewhere between the card and the tap: nothing is written.
        fake.contacts.borrow_mut()[0].1.notes = "other".into();
        let change = suggest(&fake, AiToolKind::ChangeContact, json!({ "contact_id": "z1", "name": "Zoe" })).unwrap();
        fake.contacts.borrow_mut()[0].1.phones[0].value = "0".into();
        assert_eq!(changes::apply(&fake, &fake, &change).result.unwrap_err().to_string(), CHANGED);
        assert_eq!(
            suggest(&fake, AiToolKind::ChangeContact, json!({ "contact_id": "z1", "name": "Zoë" }))
                .unwrap_err()
                .to_string(),
            NOTHING
        );
    }

    #[test]
    fn deleting_asks_on_its_own_card_and_undo_makes_it_again_with_its_uid() {
        let fake = Fake::new();
        let change = suggest(&fake, AiToolKind::DeleteContact, json!({ "contact_id": "z1" })).unwrap();
        assert_eq!(changes::risk(&change), AiRisk::Confirm);
        assert!(one_at_a_time(&change) && !automatic(&change, changes::risk(&change)));
        let applied = changes::apply(&fake, &fake, &change);
        applied.result.unwrap();
        assert!(fake.contacts.borrow().is_empty());
        let undo = applied.undo.unwrap();
        assert!(changes::may_retry(&undo));
        changes::undo(&fake, &undo).unwrap();
        assert!(matches!(fake.calls.borrow().last(), Some(Call::RecreateContact(raw)) if raw.contains("urn:uuid:z1")));
        assert_eq!(fake.contacts.borrow()[0].1.name, "Zoë");
    }

    #[test]
    fn a_contact_changed_after_the_card_is_not_deleted_and_shared_books_are_left_alone() {
        let fake = Fake::new();
        let change = suggest(&fake, AiToolKind::DeleteContact, json!({ "contact_id": "z1" })).unwrap();
        fake.contacts.borrow_mut()[0].1.name = "Zoë Ö".into();
        assert_eq!(changes::apply(&fake, &fake, &change).result.unwrap_err().to_string(), CHANGED);
        assert_eq!(fake.contacts.borrow().len(), 1);
        fake.contacts.borrow_mut()[0].1.address_book_id = "ro".into();
        let said = suggest(&fake, AiToolKind::DeleteContact, json!({ "contact_id": "z1" })).unwrap_err().to_string();
        assert_eq!(said, READ_ONLY);
        let said = suggest(&fake, AiToolKind::DeleteContact, json!({ "contact_id": "nope" })).unwrap_err().to_string();
        assert_eq!(said, tools::NO_CONTACT);
    }

    #[test]
    fn an_add_whose_answer_was_lost_is_found_by_its_uid_and_not_made_twice() {
        let fake = Fake::with_mail(1);
        let change = suggest(&fake, AiToolKind::AddContact, json!({ "message_id": "m1" })).unwrap();
        fake.lose_answer.set(true);
        assert!(changes::apply(&fake, &fake, &change).result.is_err());
        let applied = changes::apply(&fake, &fake, &change);
        assert!(applied.result.unwrap().can_undo);
        assert_eq!(fake.contacts.borrow().len(), 2, "made once");
    }

    #[test]
    fn a_contact_that_cannot_be_shown_whole_or_would_lose_a_second_number_is_left_alone() {
        let fake = Fake::new();
        fake.contacts.borrow_mut()[0].1.notes = "n".repeat(NOTE_CHARS + 1);
        let said = suggest(&fake, AiToolKind::ChangeContact, json!({ "contact_id": "z1", "name": "Z" }));
        assert_eq!(said.unwrap_err().to_string(), CUT);
        let said = suggest(&fake, AiToolKind::DeleteContact, json!({ "contact_id": "z1" }));
        assert_eq!(said.unwrap_err().to_string(), CUT);
        let fake = Fake::new();
        fake.contacts.borrow_mut()[0].1.phones.push(Labeled { label: "home".into(), value: "2".into() });
        let said = suggest(&fake, AiToolKind::ChangeContact, json!({ "contact_id": "z1", "phone": "" }));
        assert_eq!(said.unwrap_err().to_string(), SECOND);
    }

    #[test]
    fn the_undo_of_a_change_puts_back_exactly_what_was_there() {
        let fake = Fake::new();
        {
            let mut contacts = fake.contacts.borrow_mut();
            let c = &mut contacts[0].1;
            c.given_name = "Zo".into();
            c.phones[0].label = "work".into();
        }
        let original = fake.contacts.borrow()[0].1.clone();
        let change =
            suggest(&fake, AiToolKind::ChangeContact, json!({ "contact_id": "z1", "name": "Zoe Z", "phone": "9" }))
                .unwrap();
        let applied = changes::apply(&fake, &fake, &change);
        applied.result.unwrap();
        assert!(fake.contacts.borrow()[0].1.given_name.is_empty());
        changes::undo(&fake, &applied.undo.unwrap()).unwrap();
        assert_eq!(fake.contacts.borrow()[0].1, original, "the name's parts and the phone's label are back");
    }

    #[test]
    fn a_change_whose_answer_was_lost_keeps_its_undo_and_one_changed_since_is_not_put_back() {
        let fake = Fake::new();
        let change = suggest(&fake, AiToolKind::ChangeContact, json!({ "contact_id": "z1", "phone": "9" })).unwrap();
        fake.lose_answer.set(true);
        let applied = changes::apply(&fake, &fake, &change);
        assert!(matches!(applied.result, Err(Error::Temporary { .. })));
        let undo = applied.undo.expect("the Undo is kept");
        // A second number added since: the Undo would drop it, so it refuses.
        fake.contacts.borrow_mut()[0].1.phones.push(Labeled { label: String::new(), value: "2".into() });
        assert!(changes::undo(&fake, &undo).is_err());
        fake.contacts.borrow_mut()[0].1.phones.pop();
        changes::undo(&fake, &undo).unwrap();
        assert_eq!(fake.contacts.borrow()[0].1.phones[0].value, "+49 30 1234");
        // Applied once more when it shows the change already: done, nothing to take back.
        fake.contacts.borrow_mut()[0].1.phones[0].value = "9".into();
        let again = changes::apply(&fake, &fake, &change);
        assert!(!again.result.unwrap().can_undo);
    }

    #[test]
    fn find_lists_contacts_as_data() {
        let fake = Fake::new();
        let lines = find(&Look(&fake), &json!({ "query": "zoe" })).unwrap();
        assert_eq!(lines[0], "1 contacts.");
        assert!(lines[1].starts_with("id=z1 | Zoë | mail: zoe@x.test | phone: +49 30 1234 | note: met at the fair"));
    }

    #[test]
    fn with_fields_keeps_what_the_card_does_not_show() {
        let c = Contact {
            address_book_id: "b".into(),
            name: "A B".into(),
            given_name: "A".into(),
            family_name: "B".into(),
            organization: "Org".into(),
            emails: vec![
                Labeled { label: "work".into(), value: "a@x.test".into() },
                Labeled { label: String::new(), value: "b@x.test".into() },
            ],
            phones: vec![],
            addresses: vec![],
            notes: String::new(),
        };
        let before = fields_of(&c);
        let after = AiContactFields { email: "c@x.test".into(), phone: "1".into(), ..before.clone() };
        let out = with_fields(&c, &before, &after);
        assert_eq!((out.given_name.as_str(), out.organization.as_str()), ("A", "Org"));
        assert_eq!(
            (out.emails[0].label.as_str(), out.emails[0].value.as_str(), out.emails[1].value.as_str()),
            ("work", "c@x.test", "b@x.test")
        );
        assert_eq!(out.phones[0].value, "1");
        let renamed = with_fields(&c, &before, &AiContactFields { name: "C".into(), ..before.clone() });
        assert!(renamed.given_name.is_empty() && renamed.name == "C");
    }
}
