//! Address books and contact cards over plain JMAP requests (jmap-client has no contacts
//! support). The JSContact side, and what Stalwart 1.1.0 does that the drafts do not say, is in
//! [`super::jscontact`].

use serde_json::{json, Value};

use super::{
    errors::is_state_mismatch,
    jscontact,
    send::{created_id, destroyed, response, updated, CREATE_ID},
    Connection,
};
use crate::{
    assistant::people,
    birthdays::birthday_of,
    contacts::Entry,
    model::{AddressBook, AiContactFields, Contact},
    Error, Result,
};

pub(super) const CONTACTS_CAPABILITY: &str = "urn:ietf:params:jmap:contacts";
const NO_SUCH_CONTACT: &str = "the contact no longer exists on the server";
/// Where a listing is given up, for a server that never ends a listing.
const MAX_CARDS: usize = 50_000;
/// What the list and the suggestions need of a card. Without it every picture and other media
/// of every card would be downloaded with each listing.
const LIST_PROPERTIES: [&str; 9] =
    ["id", "addressBookIds", "name", "organizations", "emails", "phones", "addresses", "notes", "anniversaries"];

/// Whether `e` says that the contact is not on the server any more.
pub fn is_no_such_contact(e: &Error) -> bool {
    matches!(e, Error::Invalid { msg } if msg == NO_SUCH_CONTACT)
}

impl Connection {
    fn contacts_account_id(&self) -> String {
        self.account_for(CONTACTS_CAPABILITY)
    }

    async fn contacts_call(&self, calls: &[(&str, Value)]) -> Result<Vec<(String, Value)>> {
        self.call(&[CONTACTS_CAPABILITY], calls).await
    }

    /// The user's address books, in the server's order (by `sortOrder`). A server without
    /// contacts has none.
    pub async fn address_books(&self) -> Result<Vec<AddressBook>> {
        self.address_books_in(&self.contacts_account_id()).await
    }

    /// The address books of the account `account`: the user's own or another user's.
    pub(super) async fn address_books_in(&self, account: &str) -> Result<Vec<AddressBook>> {
        if !self.has_capability(CONTACTS_CAPABILITY) {
            return Ok(Vec::new());
        }
        let args = json!({ "accountId": account });
        let responses = self.contacts_call(&[("AddressBook/get", args)]).await?;
        Ok(jscontact::address_books_from(response(&responses, "AddressBook/get")?))
    }

    /// Every card of the account, oldest first. Each page is one request: the ids and, by
    /// reference, the cards, without their media. The next page starts after the ids the server
    /// gave, not after the limit asked for (a server may give fewer), and the listing ends at an
    /// empty page or at the total the server counted. A server without contacts has none.
    pub async fn contact_cards(&self) -> Result<Vec<Entry>> {
        self.contact_cards_in(&self.contacts_account_id()).await
    }

    /// Like [`Connection::contact_cards`], for the account `account`.
    pub(super) async fn contact_cards_in(&self, account: &str) -> Result<Vec<Entry>> {
        if !self.has_capability(CONTACTS_CAPABILITY) {
            return Ok(Vec::new());
        }
        let limit = self.get_batch();
        let (mut out, mut position) = (Vec::new(), 0_usize);
        while position < MAX_CARDS {
            let query = json!({
                "accountId": account, "position": position, "limit": limit, "calculateTotal": true,
                "sort": [{ "property": "created" }],
            });
            let get = json!({
                "accountId": account, "properties": LIST_PROPERTIES,
                "#ids": { "resultOf": "c0", "name": "ContactCard/query", "path": "/ids" },
            });
            let responses = self.contacts_call(&[("ContactCard/query", query), ("ContactCard/get", get)]).await?;
            let answer = response(&responses, "ContactCard/query")?;
            let found = answer["ids"].as_array().map_or(0, Vec::len);
            let cards = response(&responses, "ContactCard/get")?["list"].as_array().into_iter().flatten();
            out.extend(cards.filter_map(entry_from));
            position += found;
            if found == 0 || answer["total"].as_u64().is_some_and(|total| position as u64 >= total) {
                break;
            }
        }
        Ok(out)
    }

    /// One card with the state of the cards it was read at. One the server does not have is
    /// `Error::Invalid`.
    async fn card_get_in(&self, account: &str, id: &str) -> Result<(Value, Option<String>)> {
        let args = json!({ "accountId": account, "ids": [id] });
        let responses = self.contacts_call(&[("ContactCard/get", args)]).await?;
        let answer = response(&responses, "ContactCard/get")?;
        let card = answer["list"].get(0).cloned().ok_or_else(|| Error::invalid(NO_SUCH_CONTACT))?;
        Ok((card, answer["state"].as_str().map(str::to_string)))
    }

    /// One contact, as the server has it now. One it does not have is `Error::Invalid`.
    pub async fn contact_card(&self, id: &str) -> Result<Entry> {
        self.contact_card_in(&self.contacts_account_id(), id).await
    }

    /// Like [`Connection::contact_card`], for a card of the account `account`.
    pub(super) async fn contact_card_in(&self, account: &str, id: &str) -> Result<Entry> {
        let (card, _) = self.card_get_in(account, id).await?;
        entry_from(&card).ok_or_else(|| Error::invalid(NO_SUCH_CONTACT))
    }

    /// Creates a contact (`id` is `None`) or changes one. Returns its id. Only what the app owns
    /// is written, and of that only what differs from `base`, the contact as the form was
    /// opened with (`None`: as the card is now); what was changed elsewhere since stays. A
    /// change that changes nothing sends nothing.
    pub async fn save_contact(&self, id: Option<&str>, contact: &Contact, base: Option<&Contact>) -> Result<String> {
        self.save_contact_in(&self.contacts_account_id(), id, contact, base).await
    }

    /// Like [`Connection::save_contact`], in the address books of the account `account`.
    pub(super) async fn save_contact_in(
        &self,
        account: &str,
        id: Option<&str>,
        contact: &Contact,
        base: Option<&Contact>,
    ) -> Result<String> {
        let books = self.address_books_in(account).await?;
        let Some(id) = id else {
            let clean = jscontact::validate(contact, &books, None)?;
            // The server keeps a card without a uid unless one is sent (checked on Stalwart 1.1).
            let mut object = jscontact::create_object(&clean);
            object["uid"] = json!(jscontact::new_uid()?);
            let args = json!({ "accountId": account, "create": { CREATE_ID: object } });
            let responses = self.contacts_call(&[("ContactCard/set", args)]).await?;
            return created_id(response(&responses, "ContactCard/set")?);
        };
        self.change_card(account, id, |card| {
            let now = jscontact::contact_from(card);
            let clean = jscontact::validate(contact, &books, Some(base.unwrap_or(&now)))?;
            Ok(jscontact::update_patch(card, &clean, base.unwrap_or(&now)))
        })
        .await?;
        Ok(id.to_string())
    }

    /// Deletes a contact. One that is already gone is as good as deleted.
    pub async fn delete_contact(&self, id: &str) -> Result<()> {
        self.delete_contact_in(&self.contacts_account_id(), id).await
    }

    /// Like [`Connection::delete_contact`], in the address books of the account `account`.
    pub(super) async fn delete_contact_in(&self, account: &str, id: &str) -> Result<()> {
        let args = json!({ "accountId": account, "destroy": [id] });
        let responses = self.contacts_call(&[("ContactCard/set", args)]).await?;
        destroyed(response(&responses, "ContactCard/set")?, id)
    }

    /// Reads the card, builds a patch from it and sends it as of the state it was read at. A
    /// card someone else changed in between is read again and the patch rebuilt, once. An empty
    /// patch sends nothing.
    async fn change_card(&self, account: &str, id: &str, build: impl Fn(&Value) -> Result<Value>) -> Result<()> {
        for _ in 0..2 {
            let (card, state) = self.card_get_in(account, id).await?;
            let patch = build(&card)?;
            if patch.as_object().is_some_and(|fields| fields.is_empty()) {
                return Ok(());
            }
            let mut args = json!({ "accountId": account, "update": { id: patch } });
            if let Some(state) = state {
                args["ifInState"] = json!(state);
            }
            match self.contacts_call(&[("ContactCard/set", args)]).await {
                Err(e) if is_state_mismatch(&e) => continue,
                Err(e) => return Err(e),
                Ok(responses) => return updated(response(&responses, "ContactCard/set")?, id, NO_SUCH_CONTACT),
            }
        }
        Err(Error::temporary("the contact was changed elsewhere while it was being saved; try again"))
    }
}

// ---- the assistant's changes (`assistant::people`), own address books only ----

impl Connection {
    /// Changes the fields a card of the chat shows from `before` to `after`: only those fields,
    /// only while the contact still shows `before`, as of the state it was read at (a change in
    /// between is refused, not merged). Returns the top-level properties the patch touches exactly
    /// as they were (JSON; null for one that was not there), for the Undo.
    pub async fn chat_change_contact(
        &self,
        id: &str,
        before: &AiContactFields,
        after: &AiContactFields,
    ) -> std::result::Result<Option<String>, (Error, Option<String>)> {
        let plain = |e: Error| (e, None);
        let account = self.contacts_account_id();
        let books = self.address_books_in(&account).await.map_err(plain)?;
        let (card, state) = self.card_get_in(&account, id).await.map_err(plain)?;
        let now = jscontact::contact_from(&card);
        let shown = people::fields_of(&now);
        if shown == *after {
            return Ok(None);
        }
        if shown != *before {
            return Err(plain(Error::invalid(people::CHANGED)));
        }
        // Checked again on the copy written: a second number or address added since is not lost.
        if people::loses_a_second(&now, before, after) {
            return Err(plain(Error::invalid(people::SECOND)));
        }
        // Only the changed fields: everything else is the card as it is, untrimmed.
        let wanted = people::with_fields(&now, before, after);
        jscontact::validate(&wanted, &books, Some(&now)).map_err(plain)?;
        let patch = jscontact::update_patch(&card, &wanted, &now);
        let mut kept = serde_json::Map::new();
        for key in patch.as_object().into_iter().flatten().map(|(k, _)| k) {
            let top = key.split('/').next().unwrap_or(key).to_string();
            kept.insert(top.clone(), card.get(&top).cloned().unwrap_or(Value::Null));
        }
        if kept.is_empty() {
            return Err(plain(Error::invalid(people::NOTHING_WRITTEN)));
        }
        let record = |written: Value| json!({ "before": Value::Object(kept.clone()), "after": written }).to_string();
        let mut args = json!({ "accountId": account, "update": { id: patch } });
        if let Some(state) = state {
            args["ifInState"] = json!(state);
        }
        let result = match self.contacts_call(&[("ContactCard/set", args)]).await {
            Err(e) if is_state_mismatch(&e) => return Err(plain(Error::invalid(people::CHANGED))),
            Err(e @ Error::Invalid { .. }) => return Err(plain(e)),
            Err(e) => Err(e),
            Ok(responses) => response(&responses, "ContactCard/set").and_then(|set| updated(set, id, NO_SUCH_CONTACT)),
        };
        // The touched properties as written, so that the Undo goes only while they are still so.
        let written = match self.card_get_in(&account, id).await {
            Ok((card, _)) => {
                Value::Object(kept.keys().map(|k| (k.clone(), card.get(k).cloned().unwrap_or(Value::Null))).collect())
            }
            Err(_) => Value::Null,
        };
        match result {
            Ok(()) => Ok(Some(record(written))),
            // The answer was lost: it may have been written. The Undo is kept.
            Err(e @ Error::Invalid { .. }) => Err((e, None)),
            Err(e) => Err((e, Some(record(written)))),
        }
    }

    /// Puts back the properties `chat_change_contact` kept (`record`), only while the contact
    /// still shows `after` and the touched properties are still as written.
    pub async fn chat_restore_contact(&self, id: &str, record: &str, after: &AiContactFields) -> Result<()> {
        const KEPT: &str = "the contact was changed since; it is kept as it is";
        let record: Value = serde_json::from_str(record).map_err(|_| Error::invalid("there is nothing to put back"))?;
        let account = self.contacts_account_id();
        let (card, state) = self.card_get_in(&account, id).await?;
        if people::fields_of(&jscontact::contact_from(&card)) != *after {
            return Err(Error::invalid(KEPT));
        }
        if let Some(written) = record["after"].as_object() {
            if written.iter().any(|(k, v)| card.get(k).unwrap_or(&Value::Null) != v) {
                return Err(Error::invalid(KEPT));
            }
        }
        let mut args = json!({ "accountId": account, "update": { id: record["before"].clone() } });
        if let Some(state) = state {
            args["ifInState"] = json!(state);
        }
        match self.contacts_call(&[("ContactCard/set", args)]).await {
            Err(e) if is_state_mismatch(&e) => Err(Error::invalid(KEPT)),
            Err(e) => Err(e),
            Ok(responses) => updated(response(&responses, "ContactCard/set")?, id, NO_SUCH_CONTACT),
        }
    }

    /// Makes a contact with `uid` in the user's own address books; a create whose answer was lost
    /// is found by its uid. Returns its id.
    pub async fn chat_add_contact(&self, contact: &Contact, uid: &str) -> Result<String> {
        let account = self.contacts_account_id();
        let books = self.address_books_in(&account).await?;
        let clean = jscontact::validate(contact, &books, None)?;
        let mut object = jscontact::create_object(&clean);
        object["uid"] = json!(uid);
        let args = json!({ "accountId": account, "create": { CREATE_ID: object } });
        let made = match self.contacts_call(&[("ContactCard/set", args)]).await {
            Ok(responses) => created_id(response(&responses, "ContactCard/set")?),
            Err(e) => Err(e),
        };
        match made {
            Ok(id) => Ok(id),
            Err(e) => match self.contact_with_uid(Some(uid)).await {
                Some(found) => Ok(found),
                None => Err(e),
            },
        }
    }

    /// One of the user's own cards whole, as the server has it now, with the state it was read at.
    pub async fn contact_card_raw(&self, id: &str) -> Result<(Value, Option<String>)> {
        self.card_get_in(&self.contacts_account_id(), id).await
    }

    /// Deletes one of the user's own contacts only while the cards are still in `state` (a change
    /// in between is refused). One that is gone already is as good as deleted.
    pub async fn destroy_contact_if_unchanged(&self, id: &str, state: Option<&str>) -> Result<()> {
        let mut args = json!({ "accountId": self.contacts_account_id(), "destroy": [id] });
        if let Some(state) = state {
            args["ifInState"] = json!(state);
        }
        match self.contacts_call(&[("ContactCard/set", args)]).await {
            Err(e) if is_state_mismatch(&e) => Err(Error::invalid(people::CHANGED)),
            Err(e) => Err(e),
            Ok(responses) => destroyed(response(&responses, "ContactCard/set")?, id),
        }
    }

    /// Makes a contact again from the server's JSON of it, with its uid; one that is there
    /// already (an earlier try that went through) is not made twice. Returns its id.
    pub async fn chat_recreate_contact(&self, raw: &str) -> Result<String> {
        let raw: Value = serde_json::from_str(raw).map_err(|_| Error::invalid("there is nothing to make again"))?;
        let mut object = raw.as_object().cloned().ok_or_else(|| Error::invalid("there is nothing to make again"))?;
        object.remove("id");
        let uid = object.get("uid").and_then(Value::as_str).map(str::to_string);
        if uid.as_deref().is_none_or(str::is_empty) {
            return Err(Error::invalid("there is nothing to make again"));
        }
        if let Some(found) = self.contact_with_uid(uid.as_deref()).await {
            return Ok(found);
        }
        let account = self.contacts_account_id();
        let args = json!({ "accountId": account, "create": { CREATE_ID: Value::Object(object) } });
        let made = match self.contacts_call(&[("ContactCard/set", args)]).await {
            Ok(responses) => created_id(response(&responses, "ContactCard/set")?),
            Err(e) => Err(e),
        };
        match made {
            Ok(id) => Ok(id),
            Err(e) => match self.contact_with_uid(uid.as_deref()).await {
                Some(found) => Ok(found),
                None => Err(e),
            },
        }
    }

    /// Deletes a contact the chat made, only while it still shows `fields`; one that is gone is
    /// as good as deleted.
    pub async fn chat_remove_new_contact(&self, id: &str, fields: &AiContactFields) -> Result<()> {
        let account = self.contacts_account_id();
        let (card, state) = match self.card_get_in(&account, id).await {
            Err(e) if is_no_such_contact(&e) => return Ok(()),
            other => other?,
        };
        if people::fields_of(&jscontact::contact_from(&card)) != *fields {
            return Err(Error::invalid("the contact was changed since it was made; it is kept"));
        }
        let mut args = json!({ "accountId": account, "destroy": [id] });
        if let Some(state) = state {
            args["ifInState"] = json!(state);
        }
        match self.contacts_call(&[("ContactCard/set", args)]).await {
            Err(e) if is_state_mismatch(&e) => {
                Err(Error::invalid("the contact was changed since it was made; it is kept"))
            }
            Err(e) => Err(e),
            Ok(responses) => destroyed(response(&responses, "ContactCard/set")?, id),
        }
    }

    /// The id of the user's own contact with this uid, if there is one: the server's query is
    /// believed only when the card it names has that very uid. A lookup that fails is none.
    pub async fn contact_with_uid(&self, uid: Option<&str>) -> Option<String> {
        let uid = uid.filter(|u| !u.is_empty())?;
        let account = self.contacts_account_id();
        let args = json!({ "accountId": account, "filter": { "uid": uid } });
        let responses = self.contacts_call(&[("ContactCard/query", args)]).await.ok()?;
        let ids = response(&responses, "ContactCard/query").ok()?["ids"].as_array().cloned().unwrap_or_default();
        for id in ids.iter().filter_map(Value::as_str) {
            if let Ok((card, _)) = self.card_get_in(&account, id).await {
                if card["uid"] == uid {
                    return Some(id.to_string());
                }
            }
        }
        None
    }
}

/// A card of a `ContactCard/get` answer as a cache entry; `None` when it has no id.
fn entry_from(card: &Value) -> Option<Entry> {
    let mut entry = Entry::new(card["id"].as_str()?.to_string(), jscontact::contact_from(card));
    entry.birthday = birthday_of(card);
    Some(entry)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_without_an_id_is_not_an_entry() {
        let card = json!({ "id": "c1", "name": { "full": "Ann" }, "addressBookIds": { "b": true } });
        let entry = entry_from(&card).unwrap();
        assert_eq!(
            (entry.id.as_str(), entry.row.name.as_str(), entry.contact.address_book_id.as_str()),
            ("c1", "Ann", "b")
        );
        assert!(entry_from(&json!({ "name": { "full": "Ann" } })).is_none());
    }
}
