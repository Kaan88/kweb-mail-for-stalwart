//! Changing and deleting one event of the user's own calendar for the assistant's chat, each as
//! of the state it was read at and only while it is still what the card showed.
//!
//! Who is told follows the role (`jscal::delete_role`): an event the user organises with guests
//! is changed or cancelled with `sendSchedulingMessages`, so the guests get an update or a
//! cancellation (and a cancellation cannot be undone); an invitation the user only attends is
//! never changed, and deleting it takes it off the user's own calendar without telling anyone.

use serde_json::{json, Map, Value};

use super::{
    calendar::effective_locations,
    calendars::is_gone,
    clock::{format_duration, now_unix},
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

/// The fields as a card shows them: the title one line and at most 300 characters.
fn as_card(fields: &AiEventFields) -> AiEventFields {
    AiEventFields { title: crate::assistant::tasks::shown(&fields.title), ..fields.clone() }
}

/// The user's addresses; one that cannot be read leaves the role unknown, so nothing is done.
async fn me_of(conn: &Connection) -> Result<Vec<String>> {
    conn.my_addresses_strict().await.map_err(|e| match e {
        e @ Error::SignInNeeded { .. } => e,
        _ => Error::invalid(NOT_KNOWN),
    })
}

/// The addresses a card names for its guests ("Name <address>" or a bare address), lower case
/// and sorted, to compare with [`jscal::guest_addresses`] of a fresh read.
pub fn card_addresses(guests: &[String]) -> Vec<String> {
    let mut out: Vec<String> = guests
        .iter()
        .map(|g| match (g.rfind('<'), g.rfind('>')) {
            (Some(open), Some(close)) if open < close => g[open + 1..close].trim().to_lowercase(),
            _ => g.trim().to_lowercase(),
        })
        .collect();
    out.sort();
    out.dedup();
    out
}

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

/// Builds the patch that changes `event` (or `recurrence_id`) from `now` to `after`. `told`: the
/// guests are told of it (see [`occurrence_patch`]).
fn fields_patch(
    event: &Value,
    me: &[String],
    recurrence_id: Option<&str>,
    now: &AiEventFields,
    after: &AiEventFields,
    told: bool,
) -> Result<Value> {
    match recurrence_id {
        None => {
            let mut input = jscal::current_input(event).ok_or_else(|| Error::invalid(EVENT_CHANGED))?;
            // A title the card shows shortened is kept whole when it is not changed.
            if after.title != now.title {
                input.title = after.title.clone();
            }
            input.start = after.start.clone();
            input.duration_secs = after.duration_secs;
            input.all_day = after.all_day;
            input.location = after.location.clone();
            input.description = after.description.clone();
            jscal::update_patch(event, &input)
        }
        Some(rid) => occurrence_patch(event, rid, now, after, &as_card(&fields_of(event, me, None)?), told),
    }
}

impl Connection {
    /// Whether `id` (or `recurrence_id`) is already over at `now`; with `edit`, whether both the
    /// existing event and the edited event are over at `now`.
    pub async fn event_is_over(
        &self,
        id: &str,
        recurrence_id: Option<&str>,
        edit: Option<(&AiEventFields, &AiEventFields)>,
        now: i64,
    ) -> Result<bool> {
        let account = self.calendar_account_id();
        let (event, _) = self.event_get_in(&account, id).await?;
        let Some((_before, after)) = edit else {
            return Ok(jscal::is_over(&event, recurrence_id, now));
        };
        let me = me_of(self).await?;
        let current = as_card(&fields_of(&event, &me, recurrence_id)?);
        let patch = fields_patch(&event, &me, recurrence_id, &current, after, false)?;
        Ok(jscal::edit_is_over(&event, &patch, recurrence_id, now))
    }

    /// Who may hear of a change of the event, or of deleting it (or one occurrence), as `(name, address)`: the same list
    /// the change is checked against when it is made. A change of one occurrence is asked for without it.
    pub async fn event_guests(&self, id: &str, recurrence_id: Option<&str>) -> Result<Vec<(String, String)>> {
        let me = me_of(self).await?;
        let (event, _) = self.event_get_in(&self.calendar_account_id(), id).await?;
        Ok(jscal::guests_named(&event, &me, recurrence_id))
    }

    /// Changes the event (or one occurrence) from `before` to `after`, writing only the fields
    /// that differ. Already `after`: nothing is written. Anything else than `before`, or a role
    /// other than `role` (the card's): refused. An event the user organises with guests is
    /// changed with an update to them unless it is already over.
    pub async fn change_event_fields(
        &self,
        id: &str,
        recurrence_id: Option<&str>,
        before: &AiEventFields,
        after: &AiEventFields,
        role: DeleteRole,
        guests: &[String],
    ) -> Result<()> {
        let guests = card_addresses(guests);
        let account = self.calendar_account_id();
        let me = me_of(self).await?;
        match role {
            DeleteRole::Guest => return Err(Error::invalid(INVITATION)),
            DeleteRole::Unknown => return Err(Error::invalid(NOT_KNOWN)),
            _ => {}
        }
        self.change_deciding(&account, id, |event| {
            let raw_role = jscal::delete_role(event, &me);
            if raw_role == DeleteRole::Guest {
                return Err(Error::invalid(INVITATION));
            }
            let full = fields_of(event, &me, recurrence_id)?;
            let now = as_card(&full);
            if now == *after {
                return Ok((json!({}), false));
            }
            if now != *before {
                return Err(Error::invalid(EVENT_CHANGED));
            }
            let quiet = fields_patch(event, &me, recurrence_id, &now, after, false)?;
            let over = jscal::edit_is_over(event, &quiet, recurrence_id, now_unix());
            let now_role = if raw_role == DeleteRole::Organiser && over { DeleteRole::OrganiserPast } else { raw_role };
            let notify = match role {
                DeleteRole::Organiser => match now_role {
                    DeleteRole::Organiser => {
                        // Others added or taken off since the card: it no longer says who hears of it. Those of
                        // every occurrence count, for Stalwart 1.4 may write to them about a change of one.
                        if jscal::guest_addresses(event, &me, None) != guests {
                            return Err(Error::invalid(EVENT_CHANGED));
                        }
                        true
                    }
                    // The meeting ended between the card and the tap: save quietly without telling guests.
                    DeleteRole::OrganiserPast => {
                        if jscal::guest_addresses(event, &me, None) != guests {
                            return Err(Error::invalid(EVENT_CHANGED));
                        }
                        false
                    }
                    _ => return Err(Error::invalid(EVENT_CHANGED)),
                },
                DeleteRole::Alone | DeleteRole::OrganiserPast => {
                    if now_role == DeleteRole::Organiser {
                        return Err(Error::invalid(EVENT_CHANGED));
                    }
                    false
                }
                DeleteRole::Guest => return Err(Error::invalid(INVITATION)),
                DeleteRole::Unknown => return Err(Error::invalid(NOT_KNOWN)),
            };
            let patch = if notify { fields_patch(event, &me, recurrence_id, &now, after, true)? } else { quiet };
            Ok((patch, notify))
        })
        .await
    }

    /// Reads the event, lets `check` refuse it (its fields at `recurrence_id` and the role), and
    /// deletes it (or excludes the occurrence) as of that read; a change in between is read and
    /// checked once more. One that is gone (or an occurrence already excluded) counts as done.
    /// Returns what puts it back, or None when the guests were told (a cancellation cannot be
    /// taken back) or nothing was there. When it is not known whether it was deleted, the error
    /// comes with the snapshot.
    #[allow(clippy::type_complexity)]
    pub async fn delete_event_checked(
        &self,
        id: &str,
        recurrence_id: Option<&str>,
        check: &(dyn Fn(&AiEventFields, DeleteRole, &[String]) -> Result<()> + Sync),
    ) -> std::result::Result<Option<String>, (Error, Option<String>)> {
        let plain = |e: Error| (e, None);
        let account = self.calendar_account_id();
        let me = me_of(self).await.map_err(plain)?;
        for _ in 0..2 {
            let (event, state) = match self.event_get_in(&account, id).await {
                Ok(read) => read,
                Err(e) if is_gone(&e) => return Ok(None),
                Err(e) => return Err(plain(e)),
            };
            let role = jscal::delete_role_at(&event, &me, recurrence_id, now_unix());
            let fields = match fields_of(&event, &me, recurrence_id) {
                Ok(fields) => fields,
                // The occurrence is excluded already: done.
                Err(Error::Invalid { .. }) if recurrence_id.is_some() => return Ok(None),
                Err(e) => return Err(plain(e)),
            };
            let guests = jscal::guest_addresses(&event, &me, recurrence_id);
            check(&as_card(&fields), role, &guests).map_err(plain)?;
            let notify = role == DeleteRole::Organiser;
            if let Some(rid) = recurrence_id {
                let previous =
                    std::sync::Mutex::new(event["recurrenceOverrides"].get(rid).cloned().unwrap_or(Value::Null));
                let read = (as_card(&fields), role, guests.clone());
                let told = std::sync::atomic::AtomicBool::new(notify);
                let done = self
                    .change_deciding(&account, id, |now| {
                        let fields_now = fields_of(now, &me, Some(rid)).map(|f| as_card(&f));
                        let role_now = jscal::delete_role_at(now, &me, Some(rid), now_unix());
                        let role_ok = role_now == read.1
                            || (read.1 == DeleteRole::Organiser && role_now == DeleteRole::OrganiserPast);
                        if fields_now.ok() != Some(read.0.clone())
                            || !role_ok
                            || jscal::guest_addresses(now, &me, Some(rid)) != read.2
                        {
                            return Err(Error::invalid(EVENT_CHANGED));
                        }
                        let send = role_now == DeleteRole::Organiser;
                        told.store(send, std::sync::atomic::Ordering::Relaxed);
                        *previous.lock().unwrap_or_else(|e| e.into_inner()) =
                            now["recurrenceOverrides"].get(rid).cloned().unwrap_or(Value::Null);
                        Ok((jscal::exclude_patch(now, rid)?, send))
                    })
                    .await;
                let prev = previous.into_inner().unwrap_or_else(|e| e.into_inner());
                let snapshot = json!({ "kind": "occurrence", "id": id, "recurrenceId": rid, "previous": prev });
                let keep = (!told.load(std::sync::atomic::Ordering::Relaxed)).then(|| snapshot.to_string());
                return match done {
                    Ok(()) => Ok(keep),
                    Err(e @ (Error::Invalid { .. } | Error::SignInNeeded { .. })) => Err((e, None)),
                    // The answer was lost: read once more. Excluded is done; still there is not.
                    Err(e) => match self.event_get_in(&account, id).await {
                        Ok((now, _)) => match fields_of(&now, &me, Some(rid)) {
                            Err(Error::Invalid { .. }) => Ok(keep),
                            _ => Err((e, None)),
                        },
                        Err(now) if is_gone(&now) => Ok(keep),
                        Err(_) => Err((e, keep)),
                    },
                };
            }
            let keep = (!notify).then(|| json!({ "kind": "event", "event": event }).to_string());
            let mut args = json!({ "accountId": account, "destroy": [id] });
            if let Some(state) = state {
                args["ifInState"] = json!(state);
            }
            if notify {
                args["sendSchedulingMessages"] = json!(true);
            }
            return match self.calendar_call(&[("CalendarEvent/set", args)]).await {
                // Changed since the read: read and check once more.
                Err(e) if is_state_mismatch(&e) => continue,
                Err(e) => match self.event_get_in(&account, id).await {
                    Err(now) if is_gone(&now) => Ok(keep),
                    Ok(_) => Err((e, None)),
                    Err(_) => Err((e, keep)),
                },
                Ok(responses) => {
                    response(&responses, "CalendarEvent/set").and_then(|set| destroyed(set, id)).map_err(plain)?;
                    Ok(keep)
                }
            };
        }
        Err((Error::invalid(EVENT_CHANGED), None))
    }

    /// Puts back what [`Connection::delete_event_checked`] kept: the event made again with its uid
    /// (found by uid when an earlier try made it), or the occurrence let back into its series (only
    /// while it is still the deletion being undone).
    pub async fn restore_for_chat(&self, snapshot: &str) -> Result<()> {
        let value: Value = serde_json::from_str(snapshot).map_err(|_| Error::invalid("nothing to put back"))?;
        match value["kind"].as_str() {
            Some("event") => self.recreate_event(&value["event"]).await.map(|_| ()),
            Some("occurrence") => self.restore_one(&self.calendar_account_id(), snapshot).await,
            _ => Err(Error::invalid("nothing to put back")),
        }
    }
}

/// The patch that gives one occurrence the fields of `after` that differ from `now`. A key this
/// change writes whose value is the series' own again is taken out of the override; keys it did
/// not write are left as they were, and so is every other occurrence ([`jscal::override_patch`]).
///
/// `told`: the guests are told of this change. An override that would then hold nothing any more
/// is kept with the occurrence's own start: Stalwart tells the guests of an override that is gone
/// with a cancellation, and they would lose an occurrence that still takes place.
fn occurrence_patch(
    event: &Value,
    rid: &str,
    now: &AiEventFields,
    after: &AiEventFields,
    series: &AiEventFields,
    told: bool,
) -> Result<Value> {
    if now.all_day != after.all_day {
        return Err(Error::invalid("one occurrence cannot be made all-day or timed; change the series"));
    }
    let old = event["recurrenceOverrides"].get(rid).cloned();
    let mut entry: Map<String, Value> = old.as_ref().and_then(Value::as_object).cloned().unwrap_or_default();
    // (key, value, whether it is the series' own again)
    let mut written: Vec<(&str, Value, bool)> = Vec::new();
    if now.title != after.title {
        written.push(("title", json!(after.title), after.title == series.title));
    }
    if now.start != after.start {
        written.push(("start", json!(after.start), after.start == rid));
    }
    if now.duration_secs != after.duration_secs {
        written.push((
            "duration",
            json!(format_duration(after.duration_secs)),
            after.duration_secs == series.duration_secs,
        ));
    }
    if now.description != after.description {
        let series_again = after.description == series.description;
        written.push(("description", json!(after.description), series_again));
        // The occurrence's text in place of an HTML description says it is plain text (named,
        // not null: an override is a whole object here, not a patch); back to the series' own
        // description, the occurrence takes the series' type again.
        if series_again || jscal::writes_plain_type(event, old.as_ref()) {
            written.push(("descriptionContentType", json!("text/plain"), series_again));
        }
    }
    if now.location != after.location {
        // The occurrence's own places, with only the first named one renamed (or taken out).
        let mut places = effective_locations(event, old.as_ref());
        let first =
            places.iter().find(|(_, l)| l["name"].as_str().is_some_and(|n| !n.is_empty())).map(|(k, _)| k.clone());
        let place = after.location.trim();
        match (first, place.is_empty()) {
            (Some(key), true) => {
                places.remove(&key);
            }
            (Some(key), false) => {
                if let Some(l) = places.get_mut(&key) {
                    l["name"] = json!(place);
                }
            }
            (None, true) => {}
            (None, false) => {
                // A key no place uses yet, as the editor's own save picks one.
                let key = (1..).map(|n| format!("l{n}")).find(|k| !places.contains_key(k)).unwrap_or_default();
                places.insert(key, json!({ "@type": "Location", "name": place }));
            }
        }
        entry.retain(|k, _| !k.starts_with("locations/"));
        let map: Map<String, Value> = places.into_iter().collect();
        written.push(("locations", Value::Object(map), after.location == series.location));
    }
    for (key, value, series_again) in written {
        if series_again {
            entry.remove(key);
        } else {
            entry.insert(key.to_string(), value);
        }
    }
    if entry.is_empty() && told {
        entry.insert("start".into(), json!(rid));
    }
    Ok(match old.as_ref().and_then(Value::as_object) {
        // Only what differs is named, so that what Stalwart does not show of this override stays too.
        Some(old) if !entry.is_empty() => {
            let gone = old.keys().filter(|key| !entry.contains_key(*key)).map(|key| (key, Value::Null));
            let set = entry.iter().filter(|(key, value)| old.get(*key) != Some(*value)).map(|(k, v)| (k, v.clone()));
            let path = jscal::override_path(rid);
            Value::Object(gone.chain(set).map(|(k, v)| (format!("{path}/{}", jscal::escaped(k)), v)).collect())
        }
        _ => jscal::override_patch(event, rid, (!entry.is_empty()).then_some(Value::Object(entry))),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn html_series() -> Value {
        json!({"@type": "Event", "id": "d", "calendarIds": {"b": true}, "title": "Daily",
            "start": "2026-11-16T08:00:00", "timeZone": "Europe/Istanbul", "duration": "PT30M",
            "description": "<p>Room <b>4</b></p>", "descriptionContentType": "text/html",
            "recurrenceRule": {"@type": "RecurrenceRule", "count": 5, "frequency": "daily"}})
    }

    #[test]
    fn an_occurrence_given_text_over_an_html_series_says_it_is_plain() {
        let event = html_series();
        let rid = "2026-11-17T08:00:00";
        let series = fields_of(&event, &[], None).unwrap();
        let now = fields_of(&event, &[], Some(rid)).unwrap();
        assert_eq!(now.description, "Room 4");
        let after = AiEventFields { description: "Room 5".into(), ..now.clone() };
        let written = occurrence_patch(&event, rid, &now, &after, &series, false).unwrap();
        assert_eq!(
            written,
            json!({"recurrenceOverrides": {rid: {"description": "Room 5", "descriptionContentType": "text/plain"}}})
        );
        // Back to the series' own text: the occurrence keeps nothing of its own.
        let mut changed = event.clone();
        changed["recurrenceOverrides"] = written["recurrenceOverrides"].clone();
        let now = fields_of(&changed, &[], Some(rid)).unwrap();
        assert_eq!(now.description, "Room 5");
        let back = AiEventFields { description: series.description.clone(), ..now.clone() };
        assert_eq!(
            occurrence_patch(&changed, rid, &now, &back, &series, false).unwrap(),
            json!({"recurrenceOverrides": null})
        );
    }

    /// The patch for a change of one occurrence, from its fields as they are now.
    fn patch(event: &Value, rid: &str, told: bool, change: impl Fn(&mut AiEventFields)) -> Value {
        let now = fields_of(event, &[], Some(rid)).unwrap();
        let mut after = now.clone();
        change(&mut after);
        occurrence_patch(event, rid, &now, &after, &fields_of(event, &[], None).unwrap(), told).unwrap()
    }

    #[test]
    fn a_change_of_one_occurrence_names_only_that_occurrence_and_what_differs() {
        let (one, two) = ("2026-11-17T08:00:00", "2026-11-18T08:00:00");
        let path = |rest: &str| format!("recurrenceOverrides/{rest}");
        let mut event = html_series();
        assert_eq!(
            patch(&event, one, false, |f| f.title = "A".into()),
            json!({"recurrenceOverrides": {one: {"title": "A"}}})
        );
        event["recurrenceOverrides"] = json!({ one: {"title": "A", "locations/l1/name": "Room"} });
        assert_eq!(patch(&event, two, false, |f| f.title = "B".into()), json!({path(two): {"title": "B"}}));
        let later = |f: &mut AiEventFields| f.start = "2026-11-17T09:00:00".into();
        assert_eq!(patch(&event, one, false, later), json!({path(one) + "/start": "2026-11-17T09:00:00"}));
        // Back to the series: only the key goes, and its name is escaped where it is a path itself.
        assert_eq!(patch(&event, one, false, |f| f.title = "Daily".into()), json!({path(one) + "/title": null}));
        event["locations"] = json!({ "l1": {"name": "Hall"} });
        assert_eq!(
            patch(&event, one, false, |f| f.location = "Hall".into()),
            json!({path(one) + "/locations~1l1~1name": null})
        );
        // The last key goes with its entry, the last entry with the map.
        event["recurrenceOverrides"] = json!({ one: {"title": "A"}, two: {"excluded": true} });
        assert_eq!(patch(&event, one, false, |f| f.title = "Daily".into()), json!({path(one): null}));
        event["recurrenceOverrides"] = json!({ one: {"title": "A"} });
        assert_eq!(patch(&event, one, false, |f| f.title = "Daily".into()), json!({"recurrenceOverrides": null}));
        // When the guests are told the entry stays, with the occurrence's own start.
        assert_eq!(
            patch(&event, one, true, |f| f.title = "Daily".into()),
            json!({path(one) + "/start": one, path(one) + "/title": null})
        );
    }
}
