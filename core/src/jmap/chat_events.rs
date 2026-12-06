//! Changing and deleting one event of the user's own calendar for the assistant's chat, each as
//! of the state it was read at and only while it is still what the card showed.
//!
//! Who is told follows the role (`jscal::delete_role`): an event the user organises with guests
//! is changed or cancelled with `sendSchedulingMessages`, so the guests get an update or a
//! cancellation (and a cancellation cannot be undone); an invitation the user only attends is
//! never changed, and deleting it takes it off the user's own calendar without telling anyone.

use serde_json::{json, Map, Value};

use super::{
    clock::format_duration,
    errors::is_state_mismatch,
    jscal,
    send::{destroyed, response},
    Connection,
};
use crate::{
    model::{AiEventFields, DeleteRole},
    Error, Result,
};

pub(crate) const EVENT_CHANGED: &str = "the event changed since it was suggested";
pub(crate) const INVITATION: &str = "that event is an invitation from someone else; only its organiser can change it";
const NOT_KNOWN: &str = "who is on that event could not be read; it is left alone";

/// The fields of an event as a card shows them: the series (or the one event), or one occurrence.
pub fn fields_of(event: &Value, me: &[String], recurrence_id: Option<&str>) -> Result<AiEventFields> {
    let detail = jscal::detail_at(event, &[], me, recurrence_id)?;
    let input = detail.input;
    Ok(AiEventFields {
        title: input.title,
        start: input.start,
        duration_secs: input.duration_secs,
        all_day: input.all_day,
        location: input.location,
        description: input.description,
    })
}

impl Connection {
    /// The event as the server has it, its fields at `recurrence_id`, and the user's role on it.
    pub async fn event_for_chat(&self, id: &str, recurrence_id: Option<&str>) -> Result<(AiEventFields, DeleteRole)> {
        let (event, _) = self.event_get_in(&self.calendar_account_id(), id).await?;
        let me = self.my_addresses().await?;
        Ok((fields_of(&event, &me, recurrence_id)?, jscal::delete_role(&event, &me)))
    }

    /// Changes the event (or one occurrence) from `before` to `after`, writing only the fields
    /// that differ. Already `after`: nothing is written. Anything else than `before`: refused.
    /// An event the user organises with guests is changed with an update to them.
    pub async fn change_event_fields(
        &self,
        id: &str,
        recurrence_id: Option<&str>,
        before: &AiEventFields,
        after: &AiEventFields,
    ) -> Result<()> {
        let account = self.calendar_account_id();
        let me = self.my_addresses().await?;
        let (event, _) = self.event_get_in(&account, id).await?;
        let notify = match jscal::delete_role(&event, &me) {
            DeleteRole::Guest => return Err(Error::invalid(INVITATION)),
            DeleteRole::Unknown => return Err(Error::invalid(NOT_KNOWN)),
            role => role == DeleteRole::Organiser,
        };
        self.change(&account, id, notify, |event| {
            if jscal::delete_role(event, &me) == DeleteRole::Guest {
                return Err(Error::invalid(INVITATION));
            }
            let now = fields_of(event, &me, recurrence_id)?;
            if now == *after {
                return Ok(json!({}));
            }
            if now != *before {
                return Err(Error::invalid(EVENT_CHANGED));
            }
            match recurrence_id {
                None => {
                    let mut input = jscal::current_input(event).ok_or_else(|| Error::invalid(EVENT_CHANGED))?;
                    input.title = after.title.clone();
                    input.start = after.start.clone();
                    input.duration_secs = after.duration_secs;
                    input.all_day = after.all_day;
                    input.location = after.location.clone();
                    input.description = after.description.clone();
                    jscal::update_patch(event, &input)
                }
                Some(rid) => occurrence_patch(event, rid, &now, after, &fields_of(event, &me, None)?),
            }
        })
        .await
    }

    /// Reads the event, lets `check` refuse it (its fields at `recurrence_id` and the role), and
    /// deletes it (or excludes the occurrence) as of that read. Returns what puts it back, or None
    /// when the guests were told (a cancellation cannot be taken back). When the answer to the
    /// delete is lost the event is read again: gone counts as deleted; when that fails too, the
    /// error comes with the snapshot.
    pub async fn delete_event_checked(
        &self,
        id: &str,
        recurrence_id: Option<&str>,
        check: &(dyn Fn(&AiEventFields, DeleteRole) -> Result<()> + Sync),
    ) -> std::result::Result<Option<String>, (Error, Option<String>)> {
        let plain = |e: Error| (e, None);
        let account = self.calendar_account_id();
        let me = self.my_addresses().await.map_err(plain)?;
        let (event, state) = self.event_get_in(&account, id).await.map_err(plain)?;
        let role = jscal::delete_role(&event, &me);
        check(&fields_of(&event, &me, recurrence_id).map_err(plain)?, role).map_err(plain)?;
        let notify = role == DeleteRole::Organiser;
        if let Some(rid) = recurrence_id {
            let previous = event["recurrenceOverrides"].get(rid).cloned().unwrap_or(Value::Null);
            let snapshot = json!({ "kind": "occurrence", "id": id, "recurrenceId": rid, "previous": previous });
            let keep = (!notify).then(|| snapshot.to_string());
            // `change` reads again and builds the exclusion from that read, with its state.
            self.change(&account, id, notify, |now| {
                if fields_of(now, &me, Some(rid)).ok().as_ref() != fields_of(&event, &me, Some(rid)).ok().as_ref() {
                    return Err(Error::invalid(EVENT_CHANGED));
                }
                jscal::exclude_patch(now, rid)
            })
            .await
            .map_err(plain)?;
            return Ok(keep);
        }
        let keep = (!notify).then(|| json!({ "kind": "event", "event": event }).to_string());
        let mut args = json!({ "accountId": account, "destroy": [id] });
        if let Some(state) = state {
            args["ifInState"] = json!(state);
        }
        if notify {
            args["sendSchedulingMessages"] = json!(true);
        }
        match self.calendar_call(&[("CalendarEvent/set", args)]).await {
            Err(e) if is_state_mismatch(&e) => Err((Error::invalid(EVENT_CHANGED), None)),
            Err(e) => match self.event_get_in(&account, id).await {
                Err(Error::Invalid { .. }) => Ok(keep),
                Ok(_) => Err((e, None)),
                Err(_) => Err((e, keep)),
            },
            Ok(responses) => {
                response(&responses, "CalendarEvent/set").and_then(|set| destroyed(set, id)).map_err(plain)?;
                Ok(keep)
            }
        }
    }

    /// Puts back what [`Connection::delete_event_checked`] kept: the event made again with its uid
    /// (found by uid when an earlier try made it), or the occurrence let back into its series.
    pub async fn restore_for_chat(&self, snapshot: &str) -> Result<()> {
        let value: Value = serde_json::from_str(snapshot).map_err(|_| Error::invalid("nothing to put back"))?;
        match value["kind"].as_str() {
            Some("event") => self.recreate_event(&value["event"]).await.map(|_| ()),
            Some("occurrence") => match self.restore_events(&[snapshot.to_string()]).await? {
                0 => Ok(()),
                _ => Err(Error::temporary("the occurrence could not be put back")),
            },
            _ => Err(Error::invalid("nothing to put back")),
        }
    }
}

/// The override of one occurrence with the fields of `after` that differ from `now`. The whole
/// overrides map is set (Stalwart refuses a patch into a map the event does not have yet).
fn occurrence_patch(
    event: &Value,
    rid: &str,
    now: &AiEventFields,
    after: &AiEventFields,
    series: &AiEventFields,
) -> Result<Value> {
    if now.all_day != after.all_day {
        return Err(Error::invalid("one occurrence cannot be made all-day or timed; change the series"));
    }
    let mut overrides = event["recurrenceOverrides"].as_object().cloned().unwrap_or_default();
    let mut entry: Map<String, Value> = overrides.get(rid).and_then(Value::as_object).cloned().unwrap_or_default();
    if now.title != after.title {
        entry.insert("title".into(), json!(after.title));
    }
    if now.start != after.start {
        entry.insert("start".into(), json!(after.start));
    }
    if now.duration_secs != after.duration_secs {
        entry.insert("duration".into(), json!(format_duration(after.duration_secs)));
    }
    if now.description != after.description {
        entry.insert("description".into(), json!(after.description));
    }
    if now.location != after.location {
        let place = after.location.trim();
        entry.insert(
            "locations".into(),
            if place.is_empty() { json!({}) } else { json!({ "l1": { "@type": "Location", "name": place } }) },
        );
    }
    // What is now the series' own again is no longer overridden (an Undo leaves no trace).
    let same = [
        ("title", after.title == series.title),
        ("start", after.start == rid),
        ("duration", after.duration_secs == series.duration_secs),
        ("description", after.description == series.description),
        ("locations", after.location == series.location),
    ];
    for (key, back) in same {
        if back {
            entry.remove(key);
        }
    }
    if entry.is_empty() {
        overrides.remove(rid);
    } else {
        overrides.insert(rid.to_string(), Value::Object(entry));
    }
    Ok(if overrides.is_empty() {
        json!({ "recurrenceOverrides": null })
    } else {
        json!({ "recurrenceOverrides": overrides })
    })
}
