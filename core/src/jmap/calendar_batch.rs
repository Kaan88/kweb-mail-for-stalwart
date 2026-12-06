//! Deleting several events or occurrences at once, keeping what is needed to put each back.
//!
//! The snapshot of an undo is an opaque JSON string: the whole event as the server had it (a
//! deleted event is made again with the same `uid`) or, for one occurrence of a series, what the
//! series' overrides said for it. It lives only in memory of the caller and is never logged.

use serde_json::{json, Map, Value};

use super::{
    jscal,
    send::{created_id, destroyed, response, CREATE_ID},
    Connection,
};
use crate::{
    model::{DeletedEvents, EventDeletion},
    Error, Result,
};

/// What the server sets itself: not sent when an event is made again.
const SERVER_SET: [&str; 8] = ["id", "baseEventId", "isOrigin", "utcStart", "utcEnd", "created", "updated", "blobId"];

impl Connection {
    /// Deletes each of `items` on its own (one that fails does not stop the rest). An item with
    /// `notify_guests` is deleted with `sendSchedulingMessages`, so the guests of an event the user
    /// organises get a cancellation; nothing is kept to undo it, as the guests were told. Any other
    /// gets a snapshot in [`DeletedEvents::undo`].
    pub async fn delete_events_keeping(&self, items: &[EventDeletion]) -> Result<DeletedEvents> {
        let account = self.calendar_account_id();
        let (mut undo, mut failed) = (Vec::new(), 0u32);
        for item in items {
            match self.delete_one_keeping(&account, item).await {
                Ok(Some(snapshot)) => undo.push(snapshot),
                Ok(None) => {}
                Err(e @ Error::SignInNeeded { .. }) => return Err(e),
                Err(_) => failed += 1,
            }
        }
        Ok(DeletedEvents { undo, failed })
    }

    async fn delete_one_keeping(&self, account: &str, item: &EventDeletion) -> Result<Option<String>> {
        let id = item.event_id.as_str();
        let (event, _) = self.event_get_in(account, id).await?;
        if let Some(rid) = item.recurrence_id.as_deref() {
            let previous = event["recurrenceOverrides"].get(rid).cloned().unwrap_or(Value::Null);
            self.change(account, id, item.notify_guests, |event| jscal::exclude_patch(event, rid)).await?;
            let snapshot = json!({ "kind": "occurrence", "id": id, "recurrenceId": rid, "previous": previous });
            return Ok((!item.notify_guests).then(|| snapshot.to_string()));
        }
        let mut args = json!({ "accountId": account, "destroy": [id] });
        if item.notify_guests {
            args["sendSchedulingMessages"] = json!(true);
        }
        let responses = self.calendar_call(&[("CalendarEvent/set", args)]).await?;
        destroyed(response(&responses, "CalendarEvent/set")?, id)?;
        Ok((!item.notify_guests).then(|| json!({ "kind": "event", "event": event }).to_string()))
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

    async fn restore_one(&self, account: &str, snapshot: &str) -> Result<()> {
        let value: Value = serde_json::from_str(snapshot).map_err(|_| Error::invalid("nothing to put back"))?;
        match value["kind"].as_str() {
            Some("event") => {
                let mut object: Map<String, Value> = value["event"].as_object().cloned().unwrap_or_default();
                for key in SERVER_SET {
                    object.remove(key);
                }
                let args = json!({ "accountId": account, "create": { CREATE_ID: Value::Object(object) } });
                let responses = self.calendar_call(&[("CalendarEvent/set", args)]).await?;
                created_id(response(&responses, "CalendarEvent/set")?).map(|_| ())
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
