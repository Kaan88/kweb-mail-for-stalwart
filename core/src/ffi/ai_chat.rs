//! M7, stages 2 to 4 of the assistant across the bridge: the parsers of the stage 2 answers, the
//! chat, and the suggestions the user approves.
//!
//! The chat reads with tools and never changes anything by itself: `ai_chat_send` holds only a
//! reader. A change is a suggestion the core keeps; it is done by [`Core::ai_apply`] with its
//! id, which the host calls when the user taps the card, and nowhere else.
//!
//! Everything here is bound to one account: the reader and the writer name the account that was
//! signed in when the call began in every store call, and look again before each one. The only
//! code that holds a writer is `ai_apply` and `ai_undo`.

use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, MutexGuard},
    time::Duration,
};

use chrono::TimeZone;

use super::{now, Core};
use crate::{
    actions,
    assistant::{
        self,
        abilities::{self, FilterRules, FiltersDone},
        changes::{self, Writer},
        chat::{self, Chat, Model, Origin, State},
        prompts,
        provider::{self, Endpoint},
        tools::{Env, Reader},
        wire::{Reply, ToolSpec, ToolsRefused, Turn},
        Running,
    },
    filters::bulwark::{store as filter_store, Rule},
    jmap,
    model::{
        Action, Agenda, AiAbout, AiActionMode, AiApplied, AiAutoResult, AiChange, AiChatEnd, AiChatMessage,
        AiChatOpened, AiChatSummary, AiChatTurn, AiDraftEdit, AiFinding, AiSettings, AiStep, AwayMessage, Calendar,
        EventDetail, EventInput, Label, Mailbox, MessageBody, MessageHeader, SearchFilter, SearchResult,
    },
    sync, Error, Result,
};

/// The longest one tool, an apply or an undo waits for the mail server.
const TOOL_BUDGET: Duration = Duration::from_secs(30);

const FOLDER_GONE: &str = "that folder is no longer there";
const FOLDER_CHANGED: &str = "the folder changed since; change it in the folder settings";

/// What the id of a card of a sparkle run starts with (`sparkle~<run id>:<number>`). A chat is never
/// given an id that starts with it, so the two lists of cards never hold the same id.
pub(super) const RUN_CARD: &str = "sparkle~";

fn over() -> Error {
    Error::invalid("this conversation is over")
}

fn gone() -> Error {
    Error::invalid("this suggestion is no longer there")
}

pub(super) fn cancelled() -> Error {
    Error::invalid("cancelled")
}

/// The account `account_id` is still the one signed in.
fn still_signed_in<'a>(core: &Core, account_id: &'a str) -> Result<&'a str> {
    match core.account_id()? == account_id {
        true => Ok(account_id),
        false => Err(Error::sign_in_needed("not signed in")),
    }
}

/// What the chat reads through: the cache and the server of one account, and nothing that
/// changes mail, events or settings.
pub(super) struct CoreReader<'a> {
    pub(super) core: &'a Core,
    pub(super) account_id: String,
    /// The conversation the chat was opened about.
    pub(super) about: Option<String>,
    /// The addresses of contacts this chat added.
    pub(super) added: Vec<String>,
}

impl CoreReader<'_> {
    fn check(&self) -> Result<&str> {
        still_signed_in(self.core, &self.account_id)
    }
}

impl Reader for CoreReader<'_> {
    fn folders(&self) -> Result<Vec<Mailbox>> {
        self.core.store.list_mailboxes(self.check()?)
    }

    fn list(&self, mailbox_id: &str, limit: u32) -> Result<Vec<MessageHeader>> {
        self.core.store.list_messages(self.check()?, mailbox_id, limit, 0)
    }

    fn search(&self, query: &str, narrow: &SearchFilter, limit: u32) -> Result<SearchResult> {
        let account_id = self.check()?;
        let query = query.trim();
        // No words and nothing that narrows: nothing is asked for, as in `Core::search_with`.
        if query.is_empty() && !narrow.narrows() {
            return Ok(SearchResult { messages: Vec::new(), from_cache: false });
        }
        let store = &self.core.store;
        // A folder that is not there is refused in words, as in `Core::search_with`.
        for id in &narrow.mailbox_ids {
            if store.get_mailbox(account_id, id)?.is_none() {
                return Err(Error::invalid("that folder no longer exists"));
            }
        }
        let found = self.core.with_connection_within(Some(TOOL_BUDGET), |conn| async move {
            sync::search_with(&conn, store, account_id, query, narrow, limit as usize).await
        });
        match found {
            Ok(messages) => Ok(SearchResult { messages, from_cache: false }),
            Err(e @ (Error::SignInNeeded { .. } | Error::Invalid { .. })) => Err(e),
            Err(_) => {
                let messages = store.search_messages_with(self.check()?, query, narrow, limit)?;
                Ok(SearchResult { messages, from_cache: true })
            }
        }
    }

    fn header(&self, id: &str) -> Result<Option<MessageHeader>> {
        self.core.store.get_message(self.check()?, id)
    }

    fn body(&self, id: &str) -> Result<MessageBody> {
        if let Some(body) = self.core.store.get_body(self.check()?, id)? {
            return Ok(body);
        }
        let ids = [id.to_string()];
        let ids = &ids;
        let fetched =
            self.core.with_connection_within(Some(TOOL_BUDGET), |conn| async move { conn.bodies(ids).await })?;
        let body = fetched.into_iter().next().ok_or_else(|| Error::invalid("the server has no such message"))?;
        self.core.store.put_body(self.check()?, &body)?;
        Ok(body)
    }

    fn thread(&self, thread_id: &str) -> Result<Vec<MessageHeader>> {
        self.core.store.thread_messages(self.check()?, thread_id)
    }

    fn labels(&self) -> Result<Vec<Label>> {
        self.core.label_list(self.check()?)
    }

    fn labels_of(&self, ids: &[String]) -> Result<HashMap<String, Vec<String>>> {
        self.core.store.message_keywords(self.check()?, ids)
    }

    fn calendars(&self) -> Result<Vec<Calendar>> {
        self.core.store.calendars_list(self.check()?)
    }

    fn agenda(&self, from: i64, to: i64, zone: &str) -> Result<Agenda> {
        let account_id = self.check()?;
        let zone = jmap::check_span(from, to, zone)?;
        let store = &self.core.store;
        let found = self
            .core
            .with_connection_within(Some(TOOL_BUDGET), |conn| async move { conn.agenda(from, to, zone).await });
        match found {
            Ok((calendars, entries)) => {
                let account_id = self.check()?;
                store.calendars_replace(account_id, &calendars)?;
                store.agenda_replace(account_id, from, to, &entries)?;
                Ok(Agenda { entries, from_cache: false })
            }
            Err(e @ (Error::SignInNeeded { .. } | Error::Invalid { .. })) => Err(e),
            Err(_) => {
                let mut entries = store.agenda_list(account_id, from, to)?;
                jmap::sort_agenda(&mut entries, zone);
                Ok(Agenda { entries, from_cache: true })
            }
        }
    }

    fn event(&self, id: &str, recurrence_id: Option<&str>) -> Result<EventDetail> {
        self.check()?;
        self.core
            // Who the user is on it decides who a suggested change tells: read strictly.
            .with_connection_within(Some(TOOL_BUDGET), |conn| async move {
                conn.event_detail_strict(id, recurrence_id).await
            })
    }

    fn event_is_over(
        &self,
        id: &str,
        recurrence_id: Option<&str>,
        edit: Option<(&crate::model::AiEventFields, &crate::model::AiEventFields)>,
        now: i64,
    ) -> Result<bool> {
        self.check()?;
        self.core.with_connection_within(Some(TOOL_BUDGET), |conn| async move {
            conn.event_is_over(id, recurrence_id, edit, now).await
        })
    }

    fn event_guests(&self, id: &str, recurrence_id: Option<&str>) -> Result<Vec<(String, String)>> {
        self.check()?;
        self.core
            .with_connection_within(Some(TOOL_BUDGET), |conn| async move { conn.event_guests(id, recurrence_id).await })
    }

    fn filters(&self) -> Result<FilterRules> {
        self.check()?;
        match self.core.with_connection_within(Some(TOOL_BUDGET), |conn| async move { filter_store::load(&conn).await })
        {
            Ok(loaded) => Ok(abilities::filter_rules(&loaded.view)),
            Err(Error::Invalid { .. }) => Err(abilities::no_filters()),
            Err(e) => Err(e),
        }
    }

    fn away(&self) -> Result<AwayMessage> {
        self.check()?;
        self.core.with_connection_within(Some(TOOL_BUDGET), |conn| async move {
            crate::filters::bulwark::store::away_as_it_answers(&conn).await
        })
    }

    fn unsubscribe_options(&self, message_id: &str) -> Result<crate::unsubscribe::Options> {
        self.check()?;
        self.core.unsubscribe_options_for(message_id)
    }

    fn own_addresses(&self) -> Result<Vec<String>> {
        self.check()?;
        // From the server, not the cache: an address missing here would let the user block themself.
        let identities = self
            .core
            .with_connection_within(Some(TOOL_BUDGET), |conn| async move { conn.identities().await })
            .map_err(|e| match e {
                e @ Error::SignInNeeded { .. } => e,
                _ => Error::invalid("the user's addresses could not be read"),
            })?;
        let mut own: Vec<String> = identities.iter().map(|i| i.email.trim().to_lowercase()).collect();
        if let Some(account) = self.core.account() {
            own.push(account.username.trim().to_lowercase());
        }
        Ok(own)
    }

    fn filter_scripts(&self) -> Result<crate::assistant::changes::Scripts> {
        self.check()?;
        self.core.with_connection_within(Some(TOOL_BUDGET), |conn| async move {
            let name = match filter_store::load(&conn).await {
                Ok(loaded) => Some(loaded.view.script_name),
                Err(Error::Invalid { .. }) => None,
                Err(e) => return Err(e),
            };
            let list = conn.sieve_scripts().await?;
            let away_on = filter_store::away_as_it_answers(&conn).await.map(|a| a.is_enabled).unwrap_or(false);
            Ok(crate::assistant::changes::Scripts {
                active: list.scripts.iter().find(|s| s.is_active).map(|s| s.id.clone()),
                filters: name.and_then(|n| list.scripts.iter().find(|s| s.name == n).map(|s| s.id.clone())),
                away_on,
                vacation: filter_store::server_vacation_id(&conn, &list.scripts).await?,
            })
        })
    }

    fn about_thread(&self) -> Option<String> {
        self.about.clone()
    }

    fn chat_added(&self) -> Vec<String> {
        self.added.clone()
    }

    fn is_encrypted(&self, message_id: &str) -> Result<bool> {
        self.check()?;
        let id = message_id;
        let structure = self
            .core
            .with_connection_within(Some(TOOL_BUDGET), |conn| async move { conn.message_structure(id).await })?;
        if structure.as_ref().is_some_and(|s| crate::assistant::drafts::has_encrypted_part(&s.tree)) {
            return Ok(true);
        }
        let body = self.body(message_id)?;
        Ok(crate::assistant::drafts::armored(body.text.as_deref())
            || crate::assistant::drafts::armored(body.html.as_deref()))
    }

    fn address_books(&self) -> Result<Vec<crate::model::AddressBook>> {
        self.check()?;
        self.core.with_connection_within(Some(TOOL_BUDGET), |conn| async move { conn.address_books().await })
    }

    fn contacts(&self, query: &str) -> Result<Vec<(String, crate::model::Contact)>> {
        let account_id = self.check()?.to_string();
        let rows = self.core.contacts(query.to_string())?.rows;
        let mut out = Vec::with_capacity(rows.len());
        for row in rows {
            if let Some(contact) = self.core.store.contact_card_get(&account_id, &row.id)? {
                out.push((row.id, contact));
            }
        }
        Ok(out)
    }

    fn contact(&self, id: &str) -> Result<crate::model::Contact> {
        let account_id = self.check()?.to_string();
        let entry =
            self.core.with_connection_within(Some(TOOL_BUDGET), |conn| async move { conn.contact_card(id).await })?;
        self.core.store.contact_card_put(&account_id, &entry)?;
        Ok(entry.contact)
    }

    fn scheduled_sends(&self) -> Result<Vec<crate::model::ScheduledSend>> {
        let account_id = self.check()?;
        let store = &self.core.store;
        self.core.with_connection_within(Some(TOOL_BUDGET), |conn| async move {
            crate::compose::later::scheduled_list(&conn, store, account_id).await
        })
    }

    fn trusted_senders(&self) -> Result<Vec<String>> {
        self.core.store.remote_allowed_senders(self.check()?)
    }

    fn identities(&self) -> Result<Vec<crate::model::IdentityDetail>> {
        self.check()?;
        self.core.identity_details()
    }

    fn masked_addresses(&self) -> Result<crate::model::MaskedAddresses> {
        self.check()?;
        self.core.masked_addresses()
    }
}

/// What an approved suggestion is done with. Made by `ai_apply` and `ai_undo` only. It deletes
/// mail only through `destroy_messages` (a few messages already in the Trash or Junk, from its own
/// card); of events it can add one and take that one back, and of the user's own tasks it can
/// mark, move the due time or delete one (each only through `assistant::tasks`).
struct CoreWriter<'a> {
    core: &'a Core,
    account_id: String,
}

impl CoreWriter<'_> {
    fn check(&self) -> Result<&str> {
        still_signed_in(self.core, &self.account_id)
    }

    /// The cached card of a contact the chat changed, read again (quiet on failure).
    fn refresh_card(&self, id: &str) {
        let Ok(account_id) = self.check() else { return };
        match self.core.with_connection_within(Some(TOOL_BUDGET), |conn| async move { conn.contact_card(id).await }) {
            Ok(entry) => {
                let _ = self.core.store.contact_card_put(account_id, &entry);
            }
            Err(_) => {
                let _ = self.core.store.contact_card_forget(account_id, id);
            }
        }
    }
}

impl Writer for CoreWriter<'_> {
    fn submit_all(&self, actions: &[Action]) -> Result<()> {
        let account_id = self.check()?;
        if actions.iter().any(|a| matches!(a, Action::Delete { .. } | Action::Destroy { .. })) {
            return Err(Error::invalid("the assistant does not delete mail"));
        }
        let result = actions::submit_all(&self.core.store, account_id, actions);
        self.core.poke();
        result
    }

    fn set_label(&self, ids: &[String], label_id: &str, on: bool) -> Result<()> {
        let account_id = self.check()?;
        self.core.known_label(account_id, label_id)?;
        let mut seen = HashSet::new();
        let ids: Vec<String> = ids.iter().filter(|id| seen.insert(id.as_str())).cloned().collect();
        let result = actions::submit_labels(&self.core.store, account_id, &ids, label_id, on);
        self.core.poke();
        result
    }

    fn save_event(&self, input: &EventInput) -> Result<String> {
        self.check()?;
        let saved = self
            .core
            .with_connection_within(Some(TOOL_BUDGET), |conn| async move { conn.save_event(None, input).await })?;
        self.core.store.agenda_forget_event(self.check()?, &saved)?;
        Ok(saved)
    }

    fn delete_event(&self, id: &str) -> Result<()> {
        self.check()?;
        self.core
            .with_connection_within(Some(TOOL_BUDGET), |conn| async move { conn.delete_event_silently(id).await })?;
        self.core.store.agenda_forget_event(self.check()?, id)
    }

    fn edit_filters(&self, edit: &dyn Fn(&FilterRules) -> Result<Option<Vec<Rule>>>) -> Result<Option<FiltersDone>> {
        self.check()?;
        // Read and written in one run: the write names the state read, and fails when the scripts
        // changed in between. A script the editor cannot read as rules is never written (`store::save`).
        let result = self.core.with_connection_within(Some(TOOL_BUDGET), |conn| async move {
            let loaded = filter_store::load(&conn).await?;
            let now = abilities::filter_rules(&loaded.view);
            let Some(rules) = edit(&now)? else { return Ok(None) };
            match filter_store::save(&conn, Some(&loaded.state), rules).await {
                Ok(saved) => Ok(Some((now.rules, Some(saved)))),
                Err(Error::Temporary { msg }) if msg == crate::filters::SAVED_NOT_READ => Ok(Some((now.rules, None))),
                Err(e) => Err(e),
            }
        });
        let Some((before, saved)) = result? else { return Ok(None) };
        // The filter screen reads again before its next write.
        self.core.lock().filters_state = None;
        let after = saved.map(|s| s.view.rules);
        Ok(Some(FiltersDone { before, after }))
    }

    fn set_away(&self, away: &AwayMessage, strict: bool) -> Result<()> {
        self.check()?;
        let result = self.core.with_connection_within(Some(TOOL_BUDGET), |conn| async move {
            filter_store::away_keeping_filters(&conn, away, strict).await
        });
        // The filter screen reads again before its next write.
        self.core.lock().filters_state = None;
        result.map(|_| ())
    }

    fn away(&self) -> Result<AwayMessage> {
        self.check()?;
        self.core.with_connection_within(Some(TOOL_BUDGET), |conn| async move {
            crate::filters::bulwark::store::away_as_it_answers(&conn).await
        })
    }

    fn create_label(&self, name: &str, id: &str) -> Result<String> {
        self.check()?;
        Ok(self.core.create_label_with_id(name, id)?.id)
    }

    fn remove_new_label(&self, id: &str) -> Result<()> {
        let account_id = self.check()?;
        if !self.core.store.messages_with_keyword(account_id, id, 1)?.is_empty() {
            return Err(Error::invalid("mail carries this label now, so it is kept"));
        }
        self.core.delete_label(id.to_string())
    }

    fn create_folder(&self, name: &str, parent_id: Option<&str>) -> Result<String> {
        self.check()?;
        Ok(self.core.create_mailbox(name.to_string(), parent_id.map(str::to_string))?.id)
    }

    fn set_task_done(&self, id: &str, done: bool) -> Result<()> {
        self.check()?;
        self.core
            .with_connection_within(Some(TOOL_BUDGET), |conn| async move { conn.set_task_done(id, done).await })?;
        self.core.store.agenda_forget_event(self.check()?, id)
    }

    fn change_task_due(&self, id: &str, from: (&str, bool), to: (&str, bool), field: Option<&str>) -> Result<String> {
        self.check()?;
        let used = self.core.with_connection_within(Some(TOOL_BUDGET), |conn| async move {
            conn.change_task_due(id, from, to, field).await
        })?;
        self.core.store.agenda_forget_event(self.check()?, id)?;
        Ok(used)
    }

    fn delete_task(
        &self,
        id: &str,
        check: &dyn Fn(&crate::jmap::TaskFacts) -> Result<()>,
    ) -> std::result::Result<String, (Error, Option<String>)> {
        let plain = |e: Error| (e, None);
        self.check().map_err(plain)?;
        // Read and checked first; the destroy names the state of that read, so nothing that
        // changed in between is deleted.
        let (raw, state) = self
            .core
            .with_connection_within(Some(TOOL_BUDGET), |conn| async move { conn.task_raw(id).await })
            .map_err(plain)?;
        let facts = crate::jmap::task_facts(&raw).ok_or_else(|| plain(Error::invalid("that entry is not a task")))?;
        check(&facts).map_err(plain)?;
        let state = state.as_deref();
        let destroyed = self.core.with_connection_within(Some(TOOL_BUDGET), |conn| async move {
            conn.destroy_if_unchanged(id, state).await
        });
        match destroyed {
            Ok(()) => {}
            Err(e @ (Error::Invalid { .. } | Error::SignInNeeded { .. })) => return Err((e, None)),
            // The answer was lost: the server may have done it. Gone is deleted; still there is not;
            // not known keeps the copy, so that it can be made again.
            Err(e) => {
                match self.core.with_connection_within(Some(TOOL_BUDGET), |conn| async move { conn.task_raw(id).await })
                {
                    Err(now) if crate::jmap::is_no_such_event(&now) => {}
                    Ok(_) => return Err((e, None)),
                    Err(_) => return Err((e, Some(raw.to_string()))),
                }
            }
        }
        if let Ok(account_id) = self.check() {
            let _ = self.core.store.agenda_forget_event(account_id, id);
        }
        Ok(raw.to_string())
    }

    fn recreate(&self, raw: &str) -> Result<String> {
        self.check()?;
        let raw: serde_json::Value =
            serde_json::from_str(raw).map_err(|_| Error::invalid("there is nothing to make again"))?;
        let raw = &raw;
        let id = self
            .core
            .with_connection_within(Some(TOOL_BUDGET), |conn| async move { conn.recreate_event(raw).await })?;
        self.core.store.agenda_forget_event(self.check()?, &id)?;
        Ok(id)
    }

    fn change_event_fields(
        &self,
        id: &str,
        recurrence_id: Option<&str>,
        before: &crate::model::AiEventFields,
        after: &crate::model::AiEventFields,
        role: crate::model::DeleteRole,
        guests: &[String],
    ) -> Result<()> {
        self.check()?;
        self.core.with_connection_within(Some(TOOL_BUDGET), |conn| async move {
            conn.change_event_fields(id, recurrence_id, before, after, role, guests).await
        })?;
        self.core.store.agenda_forget_event(self.check()?, id)
    }

    fn delete_event_checked(
        &self,
        id: &str,
        recurrence_id: Option<&str>,
        check: &(dyn Fn(&crate::model::AiEventFields, crate::model::DeleteRole, &[String]) -> Result<()> + Sync),
    ) -> std::result::Result<Option<String>, (Error, Option<String>)> {
        self.check().map_err(|e| (e, None))?;
        let outcome = self.core.with_connection_within(Some(TOOL_BUDGET), |conn| async move {
            Ok(conn.delete_event_checked(id, recurrence_id, check).await)
        });
        let outcome = match outcome {
            Ok(outcome) => outcome,
            // The budget ran out with the request on its way: not known, and nothing kept.
            Err(e) => Err((e, None)),
        };
        if let Ok(account_id) = self.check() {
            let _ = self.core.store.agenda_forget_event(account_id, id);
        }
        outcome
    }

    fn restore_event(&self, snapshot: &str) -> Result<()> {
        self.check()?;
        self.core
            .with_connection_within(Some(TOOL_BUDGET), |conn| async move { conn.restore_for_chat(snapshot).await })?;
        // The series whose occurrence came back is read again; an event made again has a new id.
        let value: serde_json::Value = serde_json::from_str(snapshot).unwrap_or_default();
        match value["id"].as_str() {
            Some(id) => self.core.store.agenda_forget_event(self.check()?, id),
            None => Ok(()),
        }
    }

    fn set_filters_running(&self, on: bool) -> Result<bool> {
        self.check()?;
        let result = self.core.with_connection_within(Some(TOOL_BUDGET), |conn| async move {
            let loaded = filter_store::load(&conn).await?;
            let was = loaded.view.active;
            if was != on {
                filter_store::set_enabled(&conn, Some(&loaded.state), on).await?;
            }
            Ok(was)
        });
        // The filter screen reads again before its next write.
        self.core.lock().filters_state = None;
        result
    }

    fn filter_scripts(&self) -> Result<crate::assistant::changes::Scripts> {
        self.check()?;
        self.core.with_connection_within(Some(TOOL_BUDGET), |conn| async move {
            let name = match filter_store::load(&conn).await {
                Ok(loaded) => Some(loaded.view.script_name),
                Err(Error::Invalid { .. }) => None,
                Err(e) => return Err(e),
            };
            let list = conn.sieve_scripts().await?;
            let away_on = filter_store::away_as_it_answers(&conn).await.map(|a| a.is_enabled).unwrap_or(false);
            Ok(crate::assistant::changes::Scripts {
                active: list.scripts.iter().find(|s| s.is_active).map(|s| s.id.clone()),
                filters: name.and_then(|n| list.scripts.iter().find(|s| s.name == n).map(|s| s.id.clone())),
                away_on,
                vacation: filter_store::server_vacation_id(&conn, &list.scripts).await?,
            })
        })
    }

    fn activate_script_while(&self, id: Option<&str>, while_active: &str) -> Result<bool> {
        self.check()?;
        let result = self.core.with_connection_within(Some(TOOL_BUDGET), |conn| async move {
            let list = conn.sieve_scripts().await?;
            let active = list.scripts.iter().find(|s| s.is_active).map(|s| s.id.as_str());
            if active != Some(while_active) {
                return Ok(false);
            }
            // A script deleted since cannot run again: then none does (the Undo must not fail forever).
            let id = id.filter(|id| list.scripts.iter().any(|s| s.id == *id));
            conn.sieve_activate(id, &list.state).await.map(|_| true)
        });
        self.core.lock().filters_state = None;
        result
    }

    fn report_spam(&self, ids: &[String], is_spam: bool) -> Result<()> {
        let account_id = self.check()?;
        let result = actions::submit_spam(&self.core.store, account_id, ids, is_spam);
        self.core.poke();
        result
    }

    fn move_to_trash(&self, ids: &[String]) -> Result<()> {
        let account_id = self.check()?;
        // To the Trash only: a message there already is never destroyed by this (the card refused it,
        // and it is checked again here).
        let trash = self
            .core
            .store
            .mailbox_by_role(account_id, "trash")?
            .ok_or_else(|| Error::invalid("The account has no Trash folder."))?;
        let mut moves = Vec::new();
        for id in ids {
            let message = self
                .core
                .store
                .get_message(account_id, id)?
                .ok_or_else(|| Error::invalid("one of these messages is no longer there"))?;
            if message.mailbox_ids.contains(&trash.id) {
                return Err(Error::invalid("one of these messages is in the Trash already"));
            }
            moves.push(Action::Move { message_id: id.clone(), mailbox_id: trash.id.clone() });
        }
        let result = actions::submit_all(&self.core.store, account_id, &moves);
        self.core.poke();
        result
    }

    fn mark_folder_read(&self, mailbox_id: &str) -> Result<Vec<String>> {
        let account_id = self.check()?;
        if self.core.store.get_mailbox(account_id, mailbox_id)?.is_none() {
            return Err(Error::invalid("that folder no longer exists"));
        }
        self.core.mark_all_read(vec![mailbox_id.to_string()])
    }

    fn destroy_messages(&self, ids: &[String]) -> Result<()> {
        let account_id = self.check()?;
        // Guarded here too, not only by the card: a few messages, each in the Trash or Junk alone.
        if ids.is_empty() || ids.len() > crate::assistant::mail_acts::DESTROY_MOST {
            return Err(Error::invalid("at most 20 messages are deleted for good at once"));
        }
        let folders = self.core.store.list_mailboxes(account_id)?;
        let mut destroy = Vec::with_capacity(ids.len());
        for id in ids {
            let message = self
                .core
                .store
                .get_message(account_id, id)?
                .ok_or_else(|| Error::invalid("one of these messages is no longer there"))?;
            if !crate::assistant::mail_acts::binned(&message, &folders) {
                return Err(Error::invalid("only mail in the Trash or Junk is deleted for good"));
            }
            destroy.push(Action::Destroy { message_id: id.clone() });
        }
        let result = actions::submit_all(&self.core.store, account_id, &destroy);
        self.core.poke();
        result
    }

    fn respond_to_event(&self, id: &str, answer: &str, expect: Option<&str>) -> Result<()> {
        self.check()?;
        if let Some(expect) = expect {
            // An Undo: only while the answer is still the one the change sent.
            let now = self.core.with_connection_within(Some(TOOL_BUDGET), |conn| async move {
                conn.event_detail_strict(id, None).await
            })?;
            if now.my_status.as_deref() != Some(expect) {
                return Err(Error::invalid("the answer changed since; answer it from the event"));
            }
        }
        self.core
            .with_connection_within(Some(TOOL_BUDGET), |conn| async move { conn.respond_to_event(id, answer).await })?;
        self.core.store.agenda_forget_event(self.check()?, id)
    }

    fn unsubscribe(&self, message_id: &str, expected: &crate::assistant::changes::ListWay) -> Result<()> {
        self.check()?;
        // The list must still offer exactly what the card showed.
        let options = self.core.unsubscribe_options_for(message_id)?;
        if crate::assistant::mail_acts::list_way(&options)? != *expected {
            return Err(Error::invalid("the way to leave this list changed since it was suggested"));
        }
        // Only the ways the card showed: without a mail on the card, no mail is sent.
        if expected.mail_to.is_none() {
            return self.core.unsubscribe_one_click_only(message_id);
        }
        self.core.unsubscribe(message_id.to_string())
    }

    fn remove_new_folder(&self, id: &str) -> Result<()> {
        self.check()?;
        // Without its mail: a folder that holds mail or folders now is refused by the server's check.
        self.core.delete_mailbox(id.to_string(), false)
    }

    fn rename_folder(&self, id: &str, from: &str, to: &str) -> Result<()> {
        let account_id = self.check()?;
        let folder = self.core.store.get_mailbox(account_id, id)?.ok_or_else(|| Error::invalid(FOLDER_GONE))?;
        if folder.name == to {
            return Ok(());
        }
        if folder.name != from {
            return Err(Error::invalid(FOLDER_CHANGED));
        }
        // The app's own path: a folder with a role is refused there too.
        self.core.rename_mailbox(id.to_string(), to.to_string())
    }

    fn move_folder(&self, id: &str, from: Option<&str>, to: Option<&str>) -> Result<()> {
        let account_id = self.check()?;
        let folder = self.core.store.get_mailbox(account_id, id)?.ok_or_else(|| Error::invalid(FOLDER_GONE))?;
        if folder.parent_id.as_deref() == to {
            return Ok(());
        }
        if folder.parent_id.as_deref() != from {
            return Err(Error::invalid(FOLDER_CHANGED));
        }
        self.core.move_mailbox(id.to_string(), to.map(str::to_string))
    }

    fn delete_folder(&self, id: &str) -> Result<()> {
        self.check()?;
        // Never with its mail: the core asks the server and refuses a folder that holds mail or
        // folders now, and one with a role.
        self.core.delete_mailbox(id.to_string(), false)
    }

    fn set_folder_notify(&self, id: &str, on: bool) -> Result<()> {
        self.check()?;
        // The folder bell's own path, so the notification rules hold as for the user's switch.
        self.core.set_mailbox_notify(id.to_string(), on)
    }

    fn delete_label(&self, id: &str) -> Result<()> {
        self.check()?;
        self.core.delete_label(id.to_string())
    }

    fn restore_label(&self, label: &Label) -> Result<()> {
        let account_id = self.check()?;
        let lower = label.name.to_lowercase();
        if self.core.label_list(account_id)?.iter().any(|l| l.id == label.id || l.name.to_lowercase() == lower) {
            return Err(Error::invalid("there is a label with that name again, so it is left as it is"));
        }
        let mut kept = self.core.kept_labels(account_id)?;
        if !kept.iter().any(|l| l.id == label.id) {
            kept.push(label.clone());
            self.core.write_json(account_id, crate::labels::LABELS_KEY, &kept)?;
        }
        let mut hidden = self.core.hidden_labels(account_id)?;
        if hidden.remove(&label.id) {
            self.core.write_json(account_id, crate::labels::HIDDEN_KEY, &hidden)?;
        }
        Ok(())
    }

    fn save_chat_draft(&self, spec: &crate::assistant::drafts::DraftSpec) -> Result<crate::model::Draft> {
        self.check()?;
        let kind = match &spec.reply_to {
            None => crate::model::DraftKind::New,
            Some(id) if spec.reply_all => crate::model::DraftKind::ReplyAll { message_id: id.clone() },
            Some(id) => crate::model::DraftKind::Reply { message_id: id.clone() },
        };
        let made = self.core.new_draft(kind, spec.zone.clone())?;
        let id = made.id.clone();
        let saved = (|| {
            // Never a draft that quotes decrypted text or is to be encrypted: it would go to the server.
            if made.protection.quotes_decrypted || made.protection.encrypt {
                return Err(Error::invalid(crate::assistant::drafts::ENCRYPTED));
            }
            if !made.attachments.is_empty() {
                return Err(Error::invalid("the assistant does not add files to a draft"));
            }
            let draft = crate::model::Draft {
                to: spec.to.clone(),
                cc: spec.cc.clone(),
                bcc: Vec::new(),
                subject: spec.subject.clone(),
                body: crate::assistant::drafts::with_text(&made.body, &spec.text),
                ..made.clone()
            };
            self.check()?;
            self.core.save_draft(draft)
        })();
        if let Err(e) = saved {
            // The draft made for the card must not stay behind: when it cannot be thrown away, say so.
            return match self.core.discard_draft(id) {
                Ok(()) => Err(e),
                Err(_) => Err(Error::invalid("the draft could not be finished and is left in Drafts")),
            };
        }
        saved
    }

    fn discard_chat_draft(&self, saved: &crate::model::Draft) -> Result<()> {
        let account_id = self.check()?;
        // Checked and thrown away in one write; a message being sent or held back is never touched.
        let same = |now: &crate::model::Draft| crate::assistant::drafts::unchanged(now, saved);
        self.core.store.draft_discard_if(account_id, &saved.id, &same)?;
        self.core.poke();
        Ok(())
    }

    fn add_contact(&self, contact: &crate::model::Contact, uid: &str) -> Result<String> {
        self.check()?;
        let id = self.core.with_connection_within(Some(TOOL_BUDGET), |conn| async move {
            conn.chat_add_contact(contact, uid).await
        })?;
        self.refresh_card(&id);
        Ok(id)
    }

    fn contact_with_uid(&self, uid: &str) -> Result<Option<String>> {
        self.check()?;
        let found = self
            .core
            .with_connection_within(Some(TOOL_BUDGET), |conn| async move { Ok(conn.contact_with_uid(Some(uid)).await) })
            .unwrap_or(None);
        Ok(found)
    }

    fn restore_contact(&self, id: &str, props: &str, after: &crate::model::AiContactFields) -> Result<()> {
        self.check()?;
        self.core.with_connection_within(Some(TOOL_BUDGET), |conn| async move {
            conn.chat_restore_contact(id, props, after).await
        })?;
        self.refresh_card(id);
        Ok(())
    }

    fn change_contact(
        &self,
        id: &str,
        before: &crate::model::AiContactFields,
        after: &crate::model::AiContactFields,
    ) -> std::result::Result<Option<String>, (Error, Option<String>)> {
        self.check().map_err(|e| (e, None))?;
        let done = self
            .core
            .with_connection_within(Some(TOOL_BUDGET), |conn| async move {
                Ok(conn.chat_change_contact(id, before, after).await)
            })
            .map_err(|e| (e, None))?;
        self.refresh_card(id);
        done
    }

    fn delete_contact_checked(
        &self,
        id: &str,
        check: &dyn Fn(&crate::model::Contact) -> Result<()>,
    ) -> std::result::Result<String, (Error, Option<String>)> {
        let plain = |e: Error| (e, None);
        self.check().map_err(plain)?;
        let (raw, state) = self
            .core
            .with_connection_within(Some(TOOL_BUDGET), |conn| async move { conn.contact_card_raw(id).await })
            .map_err(plain)?;
        check(&crate::jmap::contact_from_card(&raw)).map_err(plain)?;
        // Its Undo finds it again by its uid: a card without one is not deleted here.
        if raw["uid"].as_str().is_none_or(str::is_empty) {
            return Err(plain(Error::invalid(
                "that contact has no uid, so it could not be made again; the assistant does not delete it",
            )));
        }
        let state = state.as_deref();
        let destroyed = self.core.with_connection_within(Some(TOOL_BUDGET), |conn| async move {
            conn.destroy_contact_if_unchanged(id, state).await
        });
        match destroyed {
            Ok(()) => {}
            Err(e @ (Error::Invalid { .. } | Error::SignInNeeded { .. })) => return Err((e, None)),
            // The answer was lost: gone is deleted, still there is not, not known keeps the copy.
            Err(e) => {
                match self
                    .core
                    .with_connection_within(Some(TOOL_BUDGET), |conn| async move { conn.contact_card_raw(id).await })
                {
                    Err(now) if crate::jmap::is_no_such_contact(&now) => {}
                    Ok(_) => return Err((e, None)),
                    Err(_) => return Err((e, Some(raw.to_string()))),
                }
            }
        }
        if let Ok(account_id) = self.check() {
            let _ = self.core.store.contact_card_forget(account_id, id);
        }
        Ok(raw.to_string())
    }

    fn recreate_contact(&self, raw: &str) -> Result<String> {
        self.check()?;
        let made = self
            .core
            .with_connection_within(Some(TOOL_BUDGET), |conn| async move { conn.chat_recreate_contact(raw).await })?;
        self.refresh_card(&made);
        Ok(made)
    }

    fn remove_new_contact(&self, id: &str, fields: &crate::model::AiContactFields) -> Result<()> {
        self.check()?;
        self.core.with_connection_within(Some(TOOL_BUDGET), |conn| async move {
            conn.chat_remove_new_contact(id, fields).await
        })?;
        if let Ok(account_id) = self.check() {
            let _ = self.core.store.contact_card_forget(account_id, id);
        }
        Ok(())
    }

    fn cancel_scheduled(&self, id: &str) -> Result<()> {
        let account_id = self.check()?;
        let store = &self.core.store;
        // The app's own cancel, under the send lock: only a cancel the server confirmed makes it a
        // draft again, and a cancel whose answer was lost leaves a note for the next pass. Unlike
        // `Core::cancel_scheduled` it is not opened in Compose: it waits in Drafts.
        let result = self.core.with_connection_within(Some(TOOL_BUDGET), |conn| async move {
            let _sending = store.send_lock().lock().await;
            crate::compose::later::cancel_scheduled(&conn, store, account_id, id).await
        });
        self.core.poke();
        result.map(|_| ())
    }

    fn trust_sender(&self, address: &str) -> Result<()> {
        // The account's own list: a shared account and S/MIME content never use it (`reading::may_load`).
        self.core.store.remote_allow_sender(self.check()?, address)
    }

    fn untrust_sender(&self, address: &str) -> Result<()> {
        self.core.store.remote_forget_sender(self.check()?, address)
    }

    fn identities_now(&self) -> Result<Vec<crate::model::IdentityDetail>> {
        self.check()?;
        self.core.identity_details()
    }

    fn save_identity(&self, id: &str, fields: &crate::model::AiIdentityFields) -> Result<()> {
        self.check()?;
        // Only an existing address is changed: its address is never written (`email` counts only
        // when one is made).
        self.core
            .save_identity(
                Some(id.to_string()),
                fields.name.clone(),
                String::new(),
                fields.reply_to.clone(),
                fields.signature.clone(),
            )
            .map(drop)
    }

    fn masked_now(&self) -> Result<crate::model::MaskedAddresses> {
        self.check()?;
        self.core.masked_addresses()
    }

    fn create_masked_address(&self, description: &str, for_domain: &str) -> Result<String> {
        self.check()?;
        Ok(self.core.create_masked_address(description.to_string(), for_domain.to_string(), String::new())?.email)
    }

    fn update_masked_address(&self, id: &str, enabled: bool, description: Option<&str>) -> Result<()> {
        self.check()?;
        self.core.update_masked_address(id.to_string(), enabled, description.map(str::to_string))
    }

    fn delete_masked_address(&self, id: &str) -> Result<()> {
        self.check()?;
        self.core.delete_masked_address(id.to_string())
    }
}

/// The service as the loop sees it: one request per turn, always to the one endpoint of this
/// send, given up at once when the run is stopped. The only `block_on` of a send's model side.
struct Live<'a> {
    core: &'a Core,
    endpoint: &'a Endpoint,
    running: &'a Running<'a>,
    /// Wire-only: prepended to the first user turn in each request, never kept in history.
    instructions: &'a str,
}

impl Model for Live<'_> {
    fn preferences(&self) -> &str {
        self.instructions
    }

    fn turn(
        &mut self,
        system: &str,
        turns: &[Turn],
        tools: &[ToolSpec],
        on_text: &mut (dyn FnMut(&str) + Send),
    ) -> Result<(Reply, ToolsRefused)> {
        if self.running.is_cancelled() {
            return Err(cancelled());
        }
        let (reply, refused, usage) = self.core.rt.block_on(async {
            tokio::select! {
                biased;
                () = self.running.cancel.notified() => Err(cancelled()),
                reply = provider::converse_with_usage(self.endpoint, system, turns, tools, provider::TIMEOUTS, on_text, true) => reply,
            }
        })?;
        self.running.note_usage(usage);
        Ok((reply, refused))
    }

    fn cancelled(&self) -> bool {
        self.running.is_cancelled()
    }
}

/// "YYYY-MM-DD, Weekday" of `at` (Unix seconds) in `zone`.
pub(super) fn today_in(zone: chrono_tz::Tz, at: i64) -> String {
    let utc = chrono::DateTime::from_timestamp(at, 0).unwrap_or_default();
    zone.from_utc_datetime(&utc.naive_utc()).format("%Y-%m-%d, %A").to_string()
}

/// The name of a chat in the list: the first line of its first message, at most 60 characters.
pub(super) fn chat_title(text: &str) -> String {
    let line = text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
    let line: String = line.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let mut chars = line.chars();
    let head: String = chars.by_ref().take(60).collect();
    match chars.next() {
        Some(_) => format!("{}\u{2026}", head.trim_end()),
        None => head,
    }
}

/// `host` or `host:port` of a service's address, for the list; the address itself when it cannot be read.
fn service_label(base_url: &str) -> String {
    assistant::settings::check_base_url(base_url)
        .map(|u| assistant::settings::host_label(&u))
        .unwrap_or_else(|_| base_url.to_string())
}

pub(super) fn origin_of(settings: &AiSettings) -> Origin {
    Origin {
        service_id: settings.service_id.clone(),
        base_url: settings.base_url.clone(),
        model: settings.model.clone(),
    }
}

/// Whether a kept chat, which remembers the address and model it was held with, was held with the
/// service and model in use now.
fn held_here(current: Option<&Origin>, base_url: &str, model: &str) -> bool {
    current.is_some_and(|o| !o.service_id.is_empty() && o.base_url == base_url && o.model == model)
}

/// Hears one chat send. Called on a core thread; must not call a blocking Core fn.
#[uniffi::export(with_foreign)]
pub trait AiChatListener: Send + Sync {
    /// The next piece of the text being written.
    fn text(&self, piece: String);
    /// A tool is about to be used. Text heard before it was interim: the host clears it.
    fn step(&self, step: AiStep);
}

/// The ideas in a ReplyIdeas answer, at most 3. Pure.
#[uniffi::export]
pub fn ai_parse_ideas(answer: String) -> Vec<String> {
    assistant::insights::ideas(&answer)
}

/// The findings in an Extract answer, at most 20; lines that do not fit are dropped. Pure.
#[uniffi::export]
pub fn ai_parse_findings(answer: String) -> Vec<AiFinding> {
    assistant::insights::findings(&answer)
}

#[uniffi::export]
impl Core {
    /// Gives or takes back the yes for the chat, for the service in use. Giving it needs `consented`
    /// (else Invalid "you have not yet agreed to send mail to this service"). Local, sends nothing.
    pub fn ai_chat_consent(&self, agree: bool) -> Result<AiSettings> {
        assistant::chat_consent(&self.store, &*self.secrets, &self.account_id()?, agree)
    }

    /// Starts a new conversation `chat_id` (made up by the host, a UUID) for the signed-in account and
    /// drops the previous one with its suggestions and undo records. Memory only. Sends nothing.
    pub fn ai_chat_new(&self, chat_id: String) -> Result<()> {
        let account_id = self.account_id()?;
        if chat_id.trim().is_empty() || chat_id.chars().count() > 100 || chat_id.starts_with(RUN_CARD) {
            return Err(Error::invalid("the conversation needs a name"));
        }
        *self.chat_lock() = Some(Chat::new(&chat_id, &account_id));
        Ok(())
    }

    /// Drops the conversation if `chat_id` is the current one. Never fails, does not block.
    pub fn ai_chat_close(&self, chat_id: String) {
        let mut chat = self.chat_lock();
        if chat.as_ref().is_some_and(|c| c.id == chat_id) {
            *chat = None;
        }
    }

    /// One user message. Blocks until the answer is complete; one run at a time (the stage 1 slot);
    /// `ai_cancel(run_id)` stops it. `time_zone`: the phone's IANA zone. Errors as `ai_run`
    /// ("cancelled", "the assistant is already working on something"), plus Invalid
    /// "this conversation is over" (unknown chat, other account, or the service or model changed),
    /// "the chat is switched off in the settings",
    /// "you have not yet agreed to let the chat read your mail and calendar",
    /// "write something first" / "that message is too long". Every refusal happens before anything is
    /// sent. On any Err the conversation is exactly as before the call.
    pub fn ai_chat_send(
        &self,
        chat_id: String,
        text: String,
        time_zone: String,
        run_id: String,
        listener: Arc<dyn AiChatListener>,
    ) -> Result<AiChatTurn> {
        // The slot first, as in `ai_run`: from here on `ai_cancel` and `sign_out` see this run.
        let running = self.ai.begin(&run_id)?;
        let account_id = self.account_id()?;
        let settings = assistant::load(&self.store, &*self.secrets, &account_id)?;
        assistant::check_chat(&settings)?;
        chat::check_text(&text)?;
        let zone = jmap::check_span(0, 1, &time_zone)?;
        // The one endpoint of this send: every turn, and a retry without tools, goes there.
        let endpoint = self.ai_endpoint(&settings)?;
        let origin = origin_of(&settings);
        // The run works on a copy. How many tap outcomes the copy holds (they are told to the
        // model and cleared) is noted, so that the commit keeps the ones that come meanwhile.
        let (mut copy, told) = match &*self.chat_lock() {
            Some(c)
                if c.id == chat_id
                    && c.account_id == account_id
                    && (c.origin.is_none() || c.origin.as_ref() == Some(&origin)) =>
            {
                (c.clone(), c.events.len())
            }
            _ => return Err(over()),
        };
        // Automatic changes were switched on for one service and model; for another they are off.
        if copy.auto.is_some() && copy.auto.as_ref() != Some(&origin) {
            copy.auto = None;
        }
        copy.origin = Some(origin);

        let about_subject = copy.about.as_ref().map(|a| a.subject.clone());
        let at = now();
        let env = Env {
            zone: &time_zone,
            now: at,
            actions: settings.actions,
            limits: assistant::request::Limits::of(settings.context_size),
        };
        let today = today_in(zone, at);
        let added = copy
            .entries
            .iter()
            .filter(|e| matches!(e.state, State::Applied(_)))
            .filter_map(|e| match &e.proposal.change {
                AiChange::AddContact { fields, .. } => Some(fields.email.clone()),
                AiChange::ChangeContact { before, after, .. } if after.email != before.email => {
                    Some(after.email.clone())
                }
                _ => None,
            })
            .collect();
        let reader = CoreReader {
            core: self,
            account_id: account_id.clone(),
            about: copy.about.as_ref().map(|a| a.thread_id.clone()),
            added,
        };
        let mut model =
            Live { core: self, endpoint: &endpoint, running: &running, instructions: &settings.instructions };
        let mut on_text = |piece: &str| listener.text(piece.to_string());
        let mut on_step = |step: AiStep| listener.step(step);
        let sent = chat::send(&mut copy, &text, &env, &today, &mut model, &reader, &mut on_text, &mut on_step);
        // What the service said about tools is remembered for this address and model, so that the
        // settings can say so. A failure to remember it does not fail the send.
        let tools = match &sent {
            Err(Error::ToolsUnsupported) => Some(true),
            Ok(turn) if turn.tools_off => Some(true),
            Ok(turn) if turn.end == AiChatEnd::Answered || turn.steps > 0 => Some(false),
            Ok(_) | Err(_) => None,
        };
        if let (Some(unsupported), Some(origin)) = (tools, &copy.origin) {
            assistant::note_tools(&self.store, &*self.secrets, &account_id, origin, unsupported).ok();
        }
        let mut turn = sent?;

        // Commit, and only into the conversation the run began in.
        let mut stored = self.chat_lock();
        match stored.as_mut() {
            Some(c) if c.id == chat_id && c.account_id == account_id => {
                // Where a suggestion stands is what the stored conversation says (a tap may have
                // come meanwhile); the run itself only ever withdraws one that still waits.
                for entry in &mut copy.entries {
                    match c.entries.iter().find(|e| e.proposal.id == entry.proposal.id) {
                        Some(tapped) if tapped.state == State::Pending && entry.state == State::Declined => {}
                        Some(tapped) => entry.state = tapped.state.clone(),
                        None => {}
                    }
                }
                copy.events.extend(c.events.iter().skip(told).cloned());
                // The switch is the user's, made through `ai_chat_auto` only; a send keeps what is
                // stored now, or switches it off when this send saw another service or model.
                copy.auto = if copy.auto.is_some() { c.auto.clone() } else { None };
                *c = copy;
            }
            _ => return Err(over()),
        }
        drop(stored);
        // What the user wrote and the answer are kept for the list of earlier chats. Only a finished
        // answer is; a failure to keep it never fails the send.
        if turn.end == AiChatEnd::Answered && !turn.text.trim().is_empty() {
            self.keep_chat(&account_id, &chat_id, text.trim(), &turn.text, &settings, about_subject.as_deref());
        }

        // Automatic changes: the loop only proposed. What the user allowed is applied here, through
        // the same path and checks as a tap, one at a time, and shown as done cards. Stop ends it,
        // and what is left waits for a tap.
        let itself: Vec<bool> = {
            let chat = self.chat_lock();
            let chat = chat.as_ref().filter(|c| c.id == chat_id);
            turn.proposals.iter().map(|p| chat.is_some_and(|c| c.applies_itself(p))).collect()
        };
        let by_itself: Vec<_> = turn.proposals.iter().zip(&itself).filter(|(_, itself)| **itself).collect();
        for (proposal, _) in by_itself.into_iter().take(chat::AUTO_PER_RUN) {
            if running.is_cancelled() {
                break;
            }
            let (result, left_open) = self.apply_entry(&proposal.id, true, None);
            turn.automatic.push(match result {
                Ok(applied) => AiAutoResult {
                    proposal_id: proposal.id.clone(),
                    applied: true,
                    can_undo: applied.can_undo,
                    left_open: false,
                    message: String::new(),
                },
                Err(e) => AiAutoResult {
                    proposal_id: proposal.id.clone(),
                    applied: false,
                    can_undo: false,
                    left_open,
                    message: e.to_string(),
                },
            });
        }
        Ok(turn)
    }

    /// The chats kept for this account, the most recently used first. Reads the device only.
    pub fn ai_chats(&self) -> Result<Vec<AiChatSummary>> {
        let account_id = self.account_id()?;
        let current = assistant::load(&self.store, &*self.secrets, &account_id).ok().map(|s| origin_of(&s));
        Ok(self
            .store
            .chat_list(&account_id)?
            .into_iter()
            .map(|c| AiChatSummary {
                current_service: held_here(current.as_ref(), &c.base_url, &c.model),
                id: c.id,
                title: c.title,
                updated_at: c.updated_at,
                service: service_label(&c.base_url),
                model: c.model,
                about_subject: c.about_subject,
            })
            .collect())
    }

    /// Makes the kept chat `chat_id` the current conversation (as `ai_chat_new` makes a new one, and
    /// dropping the previous one with its suggestions) and returns its words for the screen. What is
    /// carried over is the words only: automatic changes are off (the user switches them on again
    /// for this chat) and, since what the model read earlier is not known, no change is made without
    /// a tap in it. The next message goes to the service and model set now, which may not be those
    /// the chat was held with (`service_changed`): it needs their own consent, as any chat does.
    /// Invalid "this chat is no longer kept" for an id that is not there. Sends nothing.
    pub fn ai_chat_open(&self, chat_id: String) -> Result<AiChatOpened> {
        let account_id = self.account_id()?;
        let stored = self
            .store
            .chat_load(&account_id, &chat_id)?
            .ok_or_else(|| Error::invalid("this chat is no longer kept"))?;
        let current = assistant::load(&self.store, &*self.secrets, &account_id).ok().map(|s| origin_of(&s));
        let (held_url, held_model) = (stored.info.base_url.clone(), stored.info.model.clone());
        let mut chat = Chat::new(&chat_id, &account_id);
        let mut shown = Vec::new();
        for message in stored.messages {
            // Exchanges only: a user message, then the answer. Anything else in the row is skipped.
            match (message.user, chat.turns.last()) {
                (true, None | Some(Turn::Assistant { .. })) => {
                    let (escaped, _) = prompts::escape_cut(&message.text, chat::USER_CHARS * 4);
                    chat.turns.push(Turn::User(format!("{}{escaped}{}", chat::USER_OPEN, chat::USER_CLOSE)));
                }
                (false, Some(Turn::User(_))) => {
                    chat.turns.push(Turn::Assistant { text: message.text.clone(), calls: Vec::new(), raw: None })
                }
                _ => continue,
            }
            shown.push(AiChatMessage { from_user: message.user, text: message.text });
        }
        // A row that ended on a question with no answer shows no dangling turn.
        if matches!(chat.turns.last(), Some(Turn::User(_))) {
            chat.turns.pop();
            shown.pop();
        }
        // Text of mail may have reached the model in this chat: see `Chat::in_view`.
        chat.mail_seen = true;
        let changed = !held_here(current.as_ref(), &held_url, &held_model);
        *self.chat_lock() = Some(chat);
        Ok(AiChatOpened {
            messages: shown,
            about_subject: stored.info.about_subject,
            service: service_label(&held_url),
            model: held_model,
            service_changed: changed,
        })
    }

    /// What the user typed in earlier chats, the latest first, each text once, at most 30, to pick
    /// from again in the input. Reads the device only; the texts are the user's own and are never
    /// logged. Empty after the chats are deleted, the assistant reset or sign-out.
    pub fn ai_prompt_history(&self) -> Result<Vec<String>> {
        let account_id = self.account_id()?;
        self.store.chat_prompts(&account_id, PROMPT_HISTORY)
    }

    /// Removes the kept chat; the current conversation too when it is that one (its next send is then
    /// "this conversation is over"). Never fails for an id that is not there.
    pub fn ai_chat_delete(&self, chat_id: String) -> Result<()> {
        let account_id = self.account_id()?;
        self.store.chat_delete(&account_id, &chat_id)?;
        self.ai_chat_close(chat_id);
        Ok(())
    }

    /// Removes every kept chat of the account and the current conversation. Returns how many were kept.
    pub fn ai_chats_delete_all(&self) -> Result<u32> {
        let account_id = self.account_id()?;
        let count = self.store.chat_delete_all(&account_id)?;
        *self.chat_lock() = None;
        Ok(count as u32)
    }

    /// Tells the chat which conversation it is about (`Some(thread id)`), or takes that back
    /// (`None`). Only before the first message: the text goes to the service with it, once, and
    /// what has been sent cannot be taken back (Invalid "start a new conversation..."). Reads the
    /// cache (a body it lacks from the server) and sends nothing. The text is the one a thread
    /// summary sends, within its limits, framed as data. Refused like a send when the chat is off
    /// or not agreed to. Only the signed-in account's own mail can be named.
    pub fn ai_chat_about(&self, chat_id: String, thread_id: Option<String>) -> Result<Option<AiAbout>> {
        let account_id = self.account_id()?;
        let settings = assistant::load(&self.store, &*self.secrets, &account_id)?;
        assistant::check_chat(&settings)?;
        let still_empty = |chat: &Option<Chat>| match chat {
            Some(c) if c.id == chat_id && c.account_id == account_id => match c.turns.is_empty() {
                true => Ok(()),
                false => Err(Error::invalid("start a new conversation to ask about another mail")),
            },
            _ => Err(over()),
        };
        still_empty(&self.chat_lock())?;
        let about = match thread_id {
            None => None,
            Some(thread_id) => {
                let ((mails, earlier), subject) = self.thread_mails(&account_id, &thread_id)?;
                let (block, messages, is_cut) = assistant::request::about_block(
                    mails,
                    earlier,
                    assistant::request::Limits::of(settings.context_size),
                )?;
                Some(chat::About { thread_id, subject, messages, is_cut, block })
            }
        };
        let mut stored = self.chat_lock();
        still_empty(&stored)?;
        let shown = about.as_ref().map(|a| AiAbout {
            thread_id: a.thread_id.clone(),
            subject: a.subject.clone(),
            messages: a.messages,
            is_cut: a.is_cut,
        });
        if let Some(c) = stored.as_mut() {
            c.about = about;
        }
        Ok(shown)
    }

    /// Switches automatic changes on or off for this chat. Its own call: nothing the model or a
    /// mail says can reach it. On: suggestions to mark, star, tag, archive or move mail and to add
    /// an entry to the user's own calendar are applied right away, each shown as done with an Undo;
    /// anything else still asks. It holds for the service and model in use now, ends when either
    /// changes, and with `ai_chat_new`, `ai_chat_close`, a reset and sign-out. Refused (Invalid)
    /// unless the chat is on and agreed to, and actions are on ("ask first").
    pub fn ai_chat_auto(&self, chat_id: String, on: bool) -> Result<()> {
        let account_id = self.account_id()?;
        let settings = assistant::load(&self.store, &*self.secrets, &account_id)?;
        assistant::check_chat(&settings)?;
        if on && settings.actions != AiActionMode::AskFirst {
            return Err(Error::invalid("actions are switched off in the settings"));
        }
        let mut stored = self.chat_lock();
        match stored.as_mut() {
            Some(c) if c.id == chat_id && c.account_id == account_id => {
                c.auto = on.then(|| origin_of(&settings));
                Ok(())
            }
            _ => Err(over()),
        }
    }

    /// Does what the suggestion shows, once. Blocking (an event is saved over the network). Invalid
    /// "this suggestion is no longer there" (unknown, used, declined, other account, chat closed) and
    /// "actions are switched off in the settings"; the chat gates are checked again. A failed event save
    /// leaves the suggestion open; a failed mail change closes it and keeps an Undo for what was done.
    pub fn ai_apply(&self, proposal_id: String) -> Result<AiApplied> {
        self.apply_entry(&proposal_id, false, None).0
    }

    /// Saves the draft card `proposal_id` as the user edited it on the card: recipients only taken
    /// off, a new subject and text. The edit is checked against the card before anything is done
    /// (a refusal leaves the card open), then it goes the way of [Self::ai_apply], with the same
    /// gates and checks; the card holds the edited draft from then on. Never sends. Blocking.
    pub fn ai_apply_draft(&self, proposal_id: String, edit: AiDraftEdit) -> Result<AiApplied> {
        self.apply_entry(&proposal_id, false, Some(&edit)).0
    }

    /// Marks it declined. Never fails, does not block.
    pub fn ai_decline(&self, proposal_id: String) {
        let mut chat = self.book_lock(&proposal_id);
        let Some(chat) = chat.as_mut() else { return };
        let entry = chat.entries.iter_mut().find(|e| e.proposal.id == proposal_id && e.state == State::Pending);
        if let Some(entry) = entry {
            entry.state = State::Declined;
            chat.events.push(format!("suggestion {}: declined", chat::number_of(&proposal_id)));
        }
    }

    /// Takes an applied suggestion back, once. Blocking. Invalid "this can no longer be undone".
    pub fn ai_undo(&self, proposal_id: String) -> Result<()> {
        let past = || Error::invalid("this can no longer be undone");
        let signed_in = self.account_id().ok();
        let (account_id, undo) = {
            let mut chat = self.book_lock(&proposal_id);
            let chat = chat.as_mut().filter(|c| Some(&c.account_id) == signed_in.as_ref()).ok_or_else(past)?;
            let account_id = chat.account_id.clone();
            let entry = chat.entries.iter_mut().find(|e| e.proposal.id == proposal_id).ok_or_else(past)?;
            // Single use: the record is taken out here, so a second tap finds none.
            let undo = match &mut entry.state {
                State::Applied(undo) | State::Failed(undo) => undo.take().ok_or_else(past)?,
                _ => return Err(past()),
            };
            (account_id, undo)
        };
        let writer = CoreWriter { core: self, account_id };
        match changes::undo(&writer, &undo) {
            Ok(()) => {
                self.settle(&proposal_id, State::Undone, Some("taken back by the user"));
                Ok(())
            }
            Err(e) => {
                // An event that could not be deleted is still there and nothing else was done, so
                // that one can be tried again. Mail that was partly moved back cannot.
                if changes::may_retry(&undo) {
                    let mut chat = self.book_lock(&proposal_id);
                    let entry = chat.as_mut().and_then(|c| c.entries.iter_mut().find(|e| e.proposal.id == proposal_id));
                    if let Some(State::Applied(record) | State::Failed(record)) = entry.map(|e| &mut e.state) {
                        *record = Some(undo);
                    }
                }
                Err(e)
            }
        }
    }
}

/// The most earlier prompts offered for picking again.
const PROMPT_HISTORY: usize = 30;

impl Core {
    /// Keeps one exchange of a chat for the list of earlier chats. Quiet on failure; nothing of the
    /// text goes into an error or a log.
    fn keep_chat(
        &self,
        account_id: &str,
        chat_id: &str,
        user_text: &str,
        answer: &str,
        settings: &AiSettings,
        about_subject: Option<&str>,
    ) {
        let _ = self.store.chat_append(
            account_id,
            chat_id,
            &chat_title(user_text),
            now(),
            &settings.base_url,
            &settings.model,
            about_subject,
            user_text,
            answer,
        );
    }

    /// The one way a suggestion is applied: a tap (`automatic` false) and the automatic changes
    /// of a send (true) both come here, with the same gates. For an automatic one the chat must
    /// still have automatic changes on for this service and model and the kind must be in
    /// [`changes::automatic`] and be in view (`Chat::in_view`), else it is left as it is (it waits for a tap) and the second value
    /// says so (true: still open).
    pub(super) fn apply_entry(
        &self,
        proposal_id: &str,
        automatic: bool,
        edit: Option<&AiDraftEdit>,
    ) -> (Result<AiApplied>, bool) {
        // Asked before the chat is locked, so the two locks are never held together.
        let signed_in = self.account_id().ok();
        let claimed = (|| {
            let mut chat = self.book_lock(proposal_id);
            let chat = chat.as_mut().filter(|c| Some(&c.account_id) == signed_in.as_ref()).ok_or_else(gone)?;
            let (account_id, origin) = (chat.account_id.clone(), chat.origin.clone());
            let proposal = chat
                .entries
                .iter()
                .find(|e| e.proposal.id == proposal_id && e.state == State::Pending)
                .map(|e| e.proposal.clone())
                .ok_or_else(gone)?;
            let allowed = chat.applies_itself(&proposal);
            let entry = chat
                .entries
                .iter_mut()
                .find(|e| e.proposal.id == proposal_id && e.state == State::Pending)
                .ok_or_else(gone)?;
            if automatic && !allowed {
                return Err(Error::invalid("this suggestion waits for the user"));
            }
            // Only the user's own edit of a draft card, never an automatic one; a wrong edit leaves the card open.
            let edited = match edit {
                Some(_) if automatic => return Err(Error::invalid("this suggestion waits for the user")),
                Some(edit) => Some(crate::assistant::drafts::edited(&entry.proposal.change, edit)?),
                None => None,
            };
            // Single use: a second tap finds it no longer pending.
            entry.state = State::Applying;
            Ok((account_id, origin, entry.proposal.change.clone(), edited))
        })();
        let (account_id, origin, change, edited) = match claimed {
            Ok(claimed) => claimed,
            Err(e) => return (Err(e), automatic),
        };
        let result = self.apply_claimed(proposal_id, account_id, origin, change, edit.zip(edited), automatic);
        let open = self
            .book_lock(proposal_id)
            .as_ref()
            .is_some_and(|c| c.entries.iter().any(|e| e.proposal.id == proposal_id && e.state == State::Pending));
        (result, open)
    }

    fn apply_claimed(
        &self,
        proposal_id: &str,
        account_id: String,
        origin: Option<Origin>,
        change: AiChange,
        edit: Option<(&AiDraftEdit, AiChange)>,
        automatic: bool,
    ) -> Result<AiApplied> {
        // Outside the lock, the gates again: what was allowed when it was suggested may not be now.
        let of_a_run = proposal_id.starts_with(RUN_CARD);
        let allowed = assistant::load(&self.store, &*self.secrets, &account_id).and_then(|settings| {
            // A card of a sparkle run was asked for with the yes of its own kind of action; the tap on
            // it needs the assistant on and agreed to, and changes allowed. A chat's card needs the chat's yes.
            match of_a_run {
                true => assistant::sparkle::check_apply(&settings)?,
                false => assistant::check_chat(&settings)?,
            }
            if settings.actions != AiActionMode::AskFirst {
                return Err(Error::invalid("actions are switched off in the settings"));
            }
            // A suggestion belongs to the service and model it was made with.
            match origin == Some(origin_of(&settings)) {
                true => Ok(()),
                false => Err(gone()),
            }
        });
        if let Err(e) = allowed {
            self.settle(proposal_id, State::Pending, None);
            if automatic {
                // The user's yes was for something that no longer holds.
                if let Some(chat) = self.chat_lock().as_mut() {
                    chat.auto = None;
                }
            }
            return Err(e);
        }
        let reader = CoreReader { core: self, account_id: account_id.clone(), about: None, added: Vec::new() };
        let writer = CoreWriter { core: self, account_id };
        let applied = match &edit {
            Some((edit, _)) => changes::apply_edited(&reader, &writer, &change, edit),
            None => changes::apply(&reader, &writer, &change),
        };
        let done = match (automatic, &edit) {
            (true, _) => "done automatically, as the user allowed",
            (false, Some(_)) => "done, as the user edited it on the card",
            (false, None) => "done",
        };
        // From now on the card is the draft that was saved, as the user edited it.
        if let (Ok(_), Some((_, edited))) = (&applied.result, edit) {
            let mut chat = self.book_lock(proposal_id);
            let entry = chat.as_mut().and_then(|c| c.entries.iter_mut().find(|e| e.proposal.id == proposal_id));
            if let Some(entry) = entry {
                entry.proposal.change = edited;
            }
        }
        let (state, line) = match (&applied.result, &change) {
            (Ok(_), _) => (State::Applied(applied.undo), Some(done)),
            // Nothing was saved: the suggestion stays open and can be tried again.
            (Err(_), AiChange::AddEvent { .. }) => (State::Pending, None),
            // A new masked address whose answer did not come may have been made: never tried again
            // from this card, so that a second one is not made.
            (Err(Error::Temporary { .. }), AiChange::CreateMaskedAddress { .. }) => {
                (State::Failed(None), Some("may have been done"))
            }
            // One write that did not go through: nothing changed, so it can be tried again.
            // A task: a refusal closes the card, as the app shows it; a delete whose outcome is not
            // known keeps its copy to make it again; anything else can be tried again.
            (Err(Error::Invalid { .. }), change)
                if calendar_change(change) || crate::assistant::mail_acts::is_own(change) =>
            {
                (State::Failed(None), Some("could not be done"))
            }
            // A reply, a request or a move whose answer did not come may have been done.
            (Err(_), change) if crate::assistant::mail_acts::is_own(change) => {
                (State::Failed(applied.undo), Some("may have been done"))
            }
            (Err(_), change) if calendar_change(change) && applied.undo.is_some() => {
                (State::Failed(applied.undo), Some("may not have been done"))
            }
            (Err(_), change) if abilities::is_own(change) || calendar_change(change) => (State::Pending, None),
            (Err(_), _) => (State::Failed(applied.undo), Some("could not be done")),
        };
        self.settle(proposal_id, state, line);
        applied.result
    }

    fn chat_lock(&self) -> MutexGuard<'_, Option<Chat>> {
        self.chat.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The list of cards that holds `proposal_id`: a sparkle run's, or the chat's.
    fn book_lock(&self, proposal_id: &str) -> MutexGuard<'_, Option<Chat>> {
        match proposal_id.starts_with(RUN_CARD) {
            true => self.runs_lock(),
            false => self.chat_lock(),
        }
    }

    pub(super) fn runs_lock(&self) -> MutexGuard<'_, Option<Chat>> {
        self.runs.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Writes down where a suggestion stands now and, with `line`, tells the model with the next
    /// message. A suggestion of a conversation that is gone meanwhile is not found: nothing is kept.
    fn settle(&self, proposal_id: &str, state: State, line: Option<&str>) {
        let mut chat = self.book_lock(proposal_id);
        let Some(chat) = chat.as_mut() else { return };
        if let Some(entry) = chat.entries.iter_mut().find(|e| e.proposal.id == proposal_id) {
            entry.state = state;
            if let Some(line) = line {
                chat.events.push(format!("suggestion {}: {line}", chat::number_of(proposal_id)));
            }
        }
    }

    /// Sign-out: the conversation, its suggestions and undo records go.
    pub(super) fn ai_chat_forget(&self) {
        *self.chat_lock() = None;
        *self.runs_lock() = None;
        *self.batches.lock().unwrap_or_else(|e| e.into_inner()) = Default::default();
    }

    /// The service `service_id` was removed: a conversation held with it goes (its next send would
    /// be "this conversation is over" anyway, and no suggestion of it can be applied any more).
    pub(super) fn ai_chat_forget_service(&self, service_id: &str) {
        let mut chat = self.chat_lock();
        if chat.as_ref().is_some_and(|c| c.origin.as_ref().is_some_and(|o| o.service_id == service_id)) {
            *chat = None;
        }
    }
}

/// A change of the user's calendar (a task or an event), a draft, a contact, a scheduled message
/// taken back, a trusted sender, a sending address or a masked address: one write each, whose
/// refusal closes its card.
fn calendar_change(change: &AiChange) -> bool {
    crate::assistant::tasks::is_own(change)
        || crate::assistant::events::is_own(change)
        || crate::assistant::drafts::is_own(change)
        || crate::assistant::people::is_own(change)
        || crate::assistant::scheduled::is_own(change)
        || crate::assistant::pictures::is_own(change)
        || crate::assistant::senders::is_own(change)
}
