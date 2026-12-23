//! Deleting several events or occurrences at once, keeping what is needed to put each back.
//!
//! The snapshot of an undo is an opaque JSON string: the whole event as the server had it (a
//! deleted event is made again with the same `uid`) or, for one occurrence of a series, what the
//! series' overrides said for it. It lives only in memory of the caller and is never logged.

use serde_json::{json, Map, Value};

use super::{
    clock::now_unix,
    errors::is_state_mismatch,
    jscal,
    send::{created_id, destroyed, response, CREATE_ID},
    Connection,
};
use crate::{
    model::{DeleteRole, DeletedEvents, EventDeletion, EventRole},
    Error, Result,
};

/// What the server sets itself: not sent when an event is made again.
const SERVER_SET: [&str; 8] = ["id", "baseEventId", "isOrigin", "utcStart", "utcEnd", "created", "updated", "blobId"];

impl Connection {
    /// Who is on each event. One the server cannot be asked about is `Unknown`, and does not stop the others.
    pub async fn delete_roles(&self, ids: &[String]) -> Result<Vec<EventRole>> {
        let account = self.calendar_account_id();
        let me = self.my_addresses().await?;
        let now = now_unix();
        let mut out = Vec::new();
        for id in ids {
            let role = match self.event_get_in(&account, id).await {
                Ok((event, _)) => jscal::delete_role_at(&event, &me, None, now),
                Err(Error::Invalid { .. }) => DeleteRole::Alone,
                Err(e @ Error::SignInNeeded { .. }) => return Err(e),
                Err(_) => DeleteRole::Unknown,
            };
            out.push(EventRole { event_id: id.clone(), role });
        }
        Ok(out)
    }

    /// Deletes `items` one after the other and stops at the first that fails: what was done stays done (with its
    /// snapshot) and the rest is counted as not done. An item is deleted with `sendSchedulingMessages` (the guests
    /// get a cancellation) only when `notify_guests` is set *and* the event, as read just now, is one the user
    /// organises with guests; nothing is kept to undo that, as the guests were told. One already gone counts as done.
    pub async fn delete_events_keeping(&self, items: &[EventDeletion]) -> Result<DeletedEvents> {
        let account = self.calendar_account_id();
        let me = self.my_addresses().await?;
        let mut out = DeletedEvents { undo: Vec::new(), deleted: 0, deleted_ids: Vec::new(), not_done: 0 };
        for (at, item) in items.iter().enumerate() {
            match self.delete_one_keeping(&account, &me, item).await {
                Ok(snapshot) => {
                    out.deleted += 1;
                    if !out.deleted_ids.contains(&item.event_id) {
                        out.deleted_ids.push(item.event_id.clone());
                    }
                    out.undo.extend(snapshot);
                }
                Err(e @ Error::SignInNeeded { .. }) => return Err(e),
                Err(_) => {
                    out.not_done = (items.len() - at) as u32;
                    break;
                }
            }
        }
        Ok(out)
    }

    async fn delete_one_keeping(&self, account: &str, me: &[String], item: &EventDeletion) -> Result<Option<String>> {
        let id = item.event_id.as_str();
        // The event is read again when someone changed it in between, once.
        for _ in 0..2 {
            let (event, state) = match self.event_get_in(account, id).await {
                Ok(read) => read,
                Err(Error::Invalid { .. }) => return Ok(None),
                Err(e) => return Err(e),
            };
            let notify = item.notify_guests
                && jscal::organises_with_guests(&event, me, item.recurrence_id.as_deref(), now_unix());
            if let Some(rid) = item.recurrence_id.as_deref() {
                let previous = event["recurrenceOverrides"].get(rid).cloned().unwrap_or(Value::Null);
                self.change(account, id, notify, |event| jscal::exclude_patch(event, rid)).await?;
                let snapshot = json!({ "kind": "occurrence", "id": id, "recurrenceId": rid, "previous": previous });
                return Ok((!notify).then(|| snapshot.to_string()));
            }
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
                    return Ok((!notify).then(|| json!({ "kind": "event", "event": event }).to_string()));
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

    async fn restore_one(&self, account: &str, snapshot: &str) -> Result<()> {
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
                    let mut overrides = event["recurrenceOverrides"].as_object().cloned().unwrap_or_default();
                    if previous.is_null() {
                        overrides.remove(rid);
                    } else {
                        overrides.insert(rid.to_string(), previous.clone());
                    }
                    // The whole map is set (see `exclude_patch`); an empty one is no map.
                    Ok(if overrides.is_empty() {
                        json!({ "recurrenceOverrides": null })
                    } else {
                        json!({ "recurrenceOverrides": overrides })
                    })
                };
                self.change(account, id, false, build).await
            }
            _ => Err(Error::invalid("nothing to put back")),
        }
    }
}
