//! Deleting several events or occurrences at once, keeping what is needed to put each back.
//!
//! The snapshot of an undo is an opaque JSON string: the whole event as the server had it (a
//! deleted event is made again with the same `uid`) or, for one occurrence of a series, what the
//! series' overrides said for it. It lives only in memory of the caller and is never logged.

use std::collections::HashMap;

use serde_json::{json, Map, Value};

use super::{
    calendars::{has_multiple_participants, normalize_agreed, role_and_guests, NO_SUCH_EVENT},
    clock::now_unix,
    errors::is_state_mismatch,
    jscal,
    send::{created_id, destroyed, response, updated, CREATE_ID},
    Connection,
};
use crate::{
    model::{DeleteRole, DeleteTarget, DeletedEvents, EventDeletion, EventRole},
    Error, Result,
};

/// What the server sets itself: not sent when an event is made again.
const SERVER_SET: [&str; 8] = ["id", "baseEventId", "isOrigin", "utcStart", "utcEnd", "created", "updated", "blobId"];

enum BatchOne {
    Deleted(Option<String>),
    /// Someone would be told who was not among the agreed addresses: left alone and counted as not done.
    GuestsChanged,
}

impl Connection {
    /// Who is on each target (whole event or one occurrence), with the guests who would be told.
    /// Each distinct event id is fetched at most once; one the server cannot be asked about is
    /// `Unknown`, and does not stop the others.
    pub async fn delete_roles(&self, targets: &[DeleteTarget]) -> Result<Vec<EventRole>> {
        let account = self.calendar_account_id();
        let now = now_unix();
        let mut events: HashMap<String, std::result::Result<Value, DeleteRole>> = HashMap::new();
        let mut me: Option<std::result::Result<Vec<String>, ()>> = None;
        let mut out = Vec::with_capacity(targets.len());
        for target in targets {
            if !events.contains_key(&target.event_id) {
                let fetched = match self.event_get_in(&account, &target.event_id).await {
                    Ok((event, _)) => Ok(event),
                    Err(Error::Invalid { .. }) => Err(DeleteRole::Alone),
                    Err(e @ Error::SignInNeeded { .. }) => return Err(e),
                    Err(_) => Err(DeleteRole::Unknown),
                };
                events.insert(target.event_id.clone(), fetched);
            }
            let (role, guests) = match events.get(&target.event_id) {
                Some(Ok(event)) if !has_multiple_participants(event) => (DeleteRole::Alone, Vec::new()),
                Some(Ok(event)) => {
                    if me.is_none() {
                        me = Some(match self.my_addresses_strict().await {
                            Ok(addrs) => Ok(addrs),
                            Err(e @ Error::SignInNeeded { .. }) => return Err(e),
                            Err(_) => Err(()),
                        });
                    }
                    match me.as_ref() {
                        Some(Ok(addrs)) => role_and_guests(event, addrs, target.recurrence_id.as_deref(), now),
                        _ => (DeleteRole::Unknown, Vec::new()),
                    }
                }
                Some(Err(role)) => (*role, Vec::new()),
                None => (DeleteRole::Unknown, Vec::new()),
            };
            out.push(EventRole {
                event_id: target.event_id.clone(),
                recurrence_id: target.recurrence_id.clone(),
                role,
                guests,
            });
        }
        Ok(out)
    }

    /// Deletes `items` one after the other. An entry whose guests include someone not in
    /// `agreed_guests` is left alone and counted in `not_done` without stopping the rest; a server
    /// failure stops the batch and counts that entry and those after it in `not_done`. What was
    /// done without telling guests keeps its undo snapshot. One already gone counts as done.
    pub async fn delete_events_keeping(&self, items: &[EventDeletion]) -> Result<DeletedEvents> {
        let account = self.calendar_account_id();
        let mut me: Option<Vec<String>> = None;
        let mut out = DeletedEvents { undo: Vec::new(), deleted: 0, deleted_ids: Vec::new(), not_done: 0 };
        for (at, item) in items.iter().enumerate() {
            match self.delete_one_keeping(&account, &mut me, item).await {
                Ok(BatchOne::Deleted(snapshot)) => {
                    out.deleted += 1;
                    if !out.deleted_ids.contains(&item.event_id) {
                        out.deleted_ids.push(item.event_id.clone());
                    }
                    out.undo.extend(snapshot);
                }
                Ok(BatchOne::GuestsChanged) => {
                    out.not_done += 1;
                }
                Err(e @ Error::SignInNeeded { .. }) => return Err(e),
                Err(_) => {
                    out.not_done += (items.len() - at) as u32;
                    break;
                }
            }
        }
        Ok(out)
    }

    async fn delete_one_keeping(
        &self,
        account: &str,
        me: &mut Option<Vec<String>>,
        item: &EventDeletion,
    ) -> Result<BatchOne> {
        let id = item.event_id.as_str();
        let agreed = normalize_agreed(&item.agreed_guests);
        // The event is read again when someone changed it in between, once.
        for _ in 0..2 {
            let (event, state) = match self.event_get_in(account, id).await {
                Ok(read) => read,
                Err(Error::Invalid { .. }) => return Ok(BatchOne::Deleted(None)),
                Err(e) => return Err(e),
            };
            let rid = item.recurrence_id.as_deref();
            if let Some(rid) = rid {
                let patch = jscal::exclude_patch(&event, rid)?;
                if jscal::is_excluded_only(event["recurrenceOverrides"].get(rid)) {
                    return Ok(BatchOne::Deleted(None));
                }
                let now_guests = self.delete_guests_strict(&event, me, Some(rid), now_unix()).await?;
                if now_guests.iter().any(|(_, addr)| !agreed.contains(addr)) {
                    return Ok(BatchOne::GuestsChanged);
                }
                let notify = !now_guests.is_empty();
                let previous = event["recurrenceOverrides"].get(rid).cloned().unwrap_or(Value::Null);
                let mut args = json!({ "accountId": account, "update": { id: patch } });
                if let Some(state) = state {
                    args["ifInState"] = json!(state);
                }
                if notify {
                    args["sendSchedulingMessages"] = json!(true);
                }
                match self.calendar_call(&[("CalendarEvent/set", args)]).await {
                    Err(e) if is_state_mismatch(&e) => continue,
                    Err(e) => return Err(e),
                    Ok(responses) => {
                        updated(response(&responses, "CalendarEvent/set")?, id, NO_SUCH_EVENT)?;
                        let snapshot =
                            json!({ "kind": "occurrence", "id": id, "recurrenceId": rid, "previous": previous });
                        return Ok(BatchOne::Deleted((!notify).then(|| snapshot.to_string())));
                    }
                }
            }
            let now_guests = self.delete_guests_strict(&event, me, None, now_unix()).await?;
            if now_guests.iter().any(|(_, addr)| !agreed.contains(addr)) {
                return Ok(BatchOne::GuestsChanged);
            }
            let notify = !now_guests.is_empty();
            let mut args = json!({ "accountId": account, "destroy": [id] });
            if let Some(state) = state {
                args["ifInState"] = json!(state);
            }
            if notify {
                args["sendSchedulingMessages"] = json!(true);
            }
            match self.calendar_call(&[("CalendarEvent/set", args)]).await {
                Err(e) if is_state_mismatch(&e) => continue,
                Err(e) => return Err(e),
                Ok(responses) => {
                    destroyed(response(&responses, "CalendarEvent/set")?, id)?;
                    return Ok(BatchOne::Deleted(
                        (!notify).then(|| json!({ "kind": "event", "event": event }).to_string()),
                    ));
                }
            }
        }
        Err(Error::temporary("the event was changed elsewhere while it was being deleted; try again"))
    }

    /// Puts back what [`Connection::delete_events_keeping`] kept. Returns how many could not be.
    pub async fn restore_events(&self, snapshots: &[String]) -> Result<u32> {
        let account = self.calendar_account_id();
        let mut failed = 0;
        for snapshot in snapshots {
            match self.restore_one(&account, snapshot).await {
                Ok(()) => {}
                Err(e @ Error::SignInNeeded { .. }) => return Err(e),
                Err(_) => failed += 1,
            }
        }
        Ok(failed)
    }

    /// Makes the event again. A property the server names as invalid is left out and the create is tried once more.
    async fn create_again(&self, account: &str, mut object: Map<String, Value>) -> Result<()> {
        for attempt in 0..2 {
            let args = json!({ "accountId": account, "create": { CREATE_ID: Value::Object(object.clone()) } });
            let responses = self.calendar_call(&[("CalendarEvent/set", args)]).await?;
            let set = response(&responses, "CalendarEvent/set")?;
            let refused = &set["notCreated"][CREATE_ID];
            if attempt == 0 && refused["type"] == "invalidProperties" {
                let named: Vec<String> = refused["properties"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|p| p.as_str())
                    .map(|p| p.split('/').next().unwrap_or(p).to_string())
                    .collect();
                if named.iter().any(|p| object.remove(p).is_some()) {
                    continue;
                }
            }
            return created_id(set).map(|_| ());
        }
        Err(Error::temporary("the server would not make the event again"))
    }

    pub(super) async fn restore_one(&self, account: &str, snapshot: &str) -> Result<()> {
        let value: Value = serde_json::from_str(snapshot).map_err(|_| Error::invalid("nothing to put back"))?;
        match value["kind"].as_str() {
            Some("event") => {
                let mut object: Map<String, Value> = value["event"].as_object().cloned().unwrap_or_default();
                for key in SERVER_SET {
                    object.remove(key);
                }
                self.create_again(account, object).await
            }
            Some("occurrence") => {
                let id = value["id"].as_str().unwrap_or_default();
                let rid = value["recurrenceId"].as_str().unwrap_or_default();
                let previous = value["previous"].clone();
                let build = |event: &Value| {
                    if !jscal::is_excluded_only(event["recurrenceOverrides"].get(rid)) {
                        return Err(Error::invalid("the occurrence changed since it was deleted"));
                    }
                    Ok(jscal::override_patch(event, rid, Some(previous.clone()).filter(|p| !p.is_null())))
                };
                self.change(account, id, false, build).await
            }
            _ => Err(Error::invalid("nothing to put back")),
        }
    }
}
