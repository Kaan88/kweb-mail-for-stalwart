//! Calendars, events and tasks over plain JMAP requests (jmap-client has no calendar support).
//!
//! What Stalwart 1.1.0 does that the drafts do not say, found against the real server; the
//! code follows the server:
//!
//! - `CalendarEvent/query` filters by `inCalendar` (one id); `inCalendars` is `unsupportedFilter`.
//! - A repeat is the object `recurrenceRule` (and `excludedRecurrenceRule`), never a plural: a
//!   `recurrenceRules` array is kept as an unknown property (it comes back only when `properties`
//!   is left out), the server does not follow it, and the `.ics` has no RRULE. Checked on the local
//!   server 2026-11-16; earlier builds of the app wrote the plural, so this core reads it as a
//!   fallback and repairs it on the next save. (The old note here said the server does not
//!   expand repeating events: that was this bug. With the real name it does.)
//! - `CalendarEvent/query` with `expandRecurrences` needs both `after` and `before`
//!   (`invalidArguments` otherwise) and then answers one synthetic id per occurrence. The core
//!   does not use it: it fetches the events whole and works the occurrences out in `jscal`, which
//!   also covers the overrides and the zone. Without `expandRecurrences` a series is found when
//!   any of its occurrences is in the span.
//! - `recurrenceOverrides` cannot be asked together with `utcStart`. Events are therefore
//!   fetched whole, and times are worked out here from the local time and the zone.
//! - A patch into a map the event does not have yet (`alerts/x`, `recurrenceOverrides/x`) is
//!   `invalidPatch`; whole maps are set instead.
//! - Nothing is validated on write (a start of "nonsense" or a zone that does not exist is
//!   stored), so `jscal::validate` does it.
//! - A task's alert that is relative to a start the task does not have is dropped silently;
//!   relative to `end` (the due time) it is kept.
//!
//! The longest span an agenda may cover is the session's `maxExpandedQueryDuration`. The typed
//! session of jmap-client drops that value, so the session is read once more as JSON.

use std::collections::BTreeSet;

use chrono_tz::Tz;
use serde_json::{json, Value};

use super::{
    clock::{now_unix, parse_duration},
    errors::{is_state_mismatch, unauthorized},
    is_unauthorized, jscal,
    send::{created_id, destroyed, response, updated, CREATE_ID},
    Connection,
};
use crate::{
    model::{Calendar, DeleteInfo, DeleteOutcome, DeleteRole, EventDetail, EventInput, Occurrence, UpdateGuest},
    Error, Result,
};

pub(super) const CALENDARS_CAPABILITY: &str = "urn:ietf:params:jmap:calendars";
/// The span an agenda may cover when the server does not say.
const FALLBACK_SPAN_SECS: u64 = 366 * 86_400;
/// The message of the refusal when the guests of a meeting are not the ones the user was asked about.
pub const GUESTS_CHANGED: &str = "the guests of this meeting changed; check who is told and save again";
pub(super) const NO_SUCH_EVENT: &str = "the event no longer exists on the server";

/// Whether a read failed because the server does not have the event. A refused request is `Invalid` too, and says
/// nothing about the event.
pub(crate) fn is_gone(e: &Error) -> bool {
    matches!(e, Error::Invalid { msg } if msg == NO_SUCH_EVENT)
}

const TASK_CHANGED: &str = "the task changed since it was suggested";
/// What the server sets on an entry itself and refuses or ignores on a create.
const SERVER_SET: &[&str] = &[
    "id",
    "blobId",
    "baseEventId",
    "isDraft",
    "isOrigin",
    "utcStart",
    "utcEnd",
    "mayInviteSelf",
    "mayInviteOthers",
    "hideAttendees",
];

impl Connection {
    pub(super) fn calendar_account_id(&self) -> String {
        self.account_for(CALENDARS_CAPABILITY)
    }

    pub(super) async fn calendar_call(&self, calls: &[(&str, Value)]) -> Result<Vec<(String, Value)>> {
        self.call(&[CALENDARS_CAPABILITY], calls).await
    }

    /// The user's calendars, in the server's order (by `sortOrder`).
    pub async fn calendars(&self) -> Result<Vec<Calendar>> {
        self.calendars_in(&self.calendar_account_id()).await
    }

    /// The calendars of the account `account`: the user's own or another user's. Of another
    /// user's, every calendar the server gives is the user's to see: `isSubscribed` is a choice
    /// of the viewer's that starts out false, and nothing here sets it, so it is not read.
    pub(super) async fn calendars_in(&self, account: &str) -> Result<Vec<Calendar>> {
        let args = json!({
            "accountId": account,
            "properties": ["name", "color", "sortOrder", "isDefault", "isSubscribed", "isVisible", "myRights"],
        });
        let responses = self.calendar_call(&[("Calendar/get", args)]).await?;
        let mut get = response(&responses, "Calendar/get")?.clone();
        if account != self.calendar_account_id() {
            for calendar in get["list"].as_array_mut().into_iter().flatten() {
                calendar["isSubscribed"] = json!(true);
            }
        }
        Ok(calendars_from(&get))
    }

    /// The addresses that are the user: those of the participant identities, and the sign-in
    /// name. Lower case. A server that has no identities leaves the sign-in name.
    pub async fn my_addresses(&self) -> Result<Vec<String>> {
        let mut out = vec![self.username().to_lowercase()];
        let args = json!({ "accountId": self.calendar_account_id() });
        match self.calendar_call(&[("ParticipantIdentity/get", args)]).await {
            Ok(responses) => out.extend(identity_addresses(response(&responses, "ParticipantIdentity/get")?)),
            Err(e) if is_unauthorized(&e) => return Err(e),
            Err(_) => {}
        }
        Ok(out)
    }

    /// Like [`Connection::my_addresses`], but a server that cannot be asked is an error: who the
    /// user is on an event decides who the assistant's change tells.
    pub async fn my_addresses_strict(&self) -> Result<Vec<String>> {
        let mut out = vec![self.username().to_lowercase()];
        let args = json!({ "accountId": self.calendar_account_id() });
        let responses = self.calendar_call(&[("ParticipantIdentity/get", args)]).await?;
        out.extend(identity_addresses(response(&responses, "ParticipantIdentity/get")?));
        Ok(out)
    }

    /// Like [`Connection::event_detail`], with the user's addresses read strictly.
    pub async fn event_detail_strict(&self, id: &str, recurrence_id: Option<&str>) -> Result<EventDetail> {
        let account = self.calendar_account_id();
        let (event, _) = self.event_get_in(&account, id).await?;
        let (calendars, me) = (self.calendars_in(&account).await?, self.my_addresses_strict().await?);
        jscal::detail_at(&event, &calendars, &me, recurrence_id)
    }

    /// The agenda of `[from, to)`: the calendars as the server has them now, and the entries of
    /// the visible ones. A span longer than the server expands is `Error::Invalid`.
    pub async fn agenda(&self, from: i64, to: i64, zone: Tz) -> Result<(Vec<Calendar>, Vec<Occurrence>)> {
        self.agenda_in(&self.calendar_account_id(), from, to, zone).await
    }

    /// Like [`Connection::agenda`], for the calendars of the account `account`. The user's own
    /// addresses mark the answers that are theirs, also in another user's calendar.
    pub(super) async fn agenda_in(
        &self,
        account: &str,
        from: i64,
        to: i64,
        zone: Tz,
    ) -> Result<(Vec<Calendar>, Vec<Occurrence>)> {
        let span = self.calendar_span.get_or_try_init(|| self.read_span()).await.copied().unwrap_or(FALLBACK_SPAN_SECS);
        if to - from > span as i64 {
            return Err(Error::invalid(format!("the server shows at most {} days at a time", span / 86_400)));
        }
        let calendars = self.calendars_in(account).await?;
        let visible: BTreeSet<String> = calendars.iter().filter(|c| c.is_visible).map(|c| c.id.clone()).collect();
        let me = self.my_addresses().await?;
        let events = self.events_in(account, &visible).await?;
        let view = jscal::View { zone, visible: &visible, me: &me };
        let mut entries: Vec<Occurrence> = events.iter().flat_map(|e| jscal::occurrences(e, from, to, &view)).collect();
        jscal::sort(&mut entries, zone);
        Ok((calendars, entries))
    }

    /// Every event and task of these calendars, whole. Each page is one request: the ids and,
    /// by reference, the events.
    pub(super) async fn events_in(&self, account: &str, calendars: &BTreeSet<String>) -> Result<Vec<Value>> {
        let limit = self.get_batch();
        let (mut out, mut seen) = (Vec::new(), BTreeSet::new());
        for calendar in calendars {
            let mut position = 0;
            loop {
                let query = json!({
                    "accountId": account, "filter": { "inCalendar": calendar }, "position": position, "limit": limit,
                });
                let get = json!({
                    "accountId": account,
                    "#ids": { "resultOf": "c0", "name": "CalendarEvent/query", "path": "/ids" },
                });
                let responses =
                    self.calendar_call(&[("CalendarEvent/query", query), ("CalendarEvent/get", get)]).await?;
                let found = response(&responses, "CalendarEvent/query")?["ids"].as_array().map_or(0, Vec::len);
                for event in response(&responses, "CalendarEvent/get")?["list"].as_array().into_iter().flatten() {
                    // An event in two of the calendars is one event.
                    if event["id"].as_str().is_some_and(|id| seen.insert(id.to_string())) {
                        out.push(event.clone());
                    }
                }
                if found < limit {
                    break;
                }
                position += found;
            }
        }
        Ok(out)
    }

    /// One event or task, whole, with the state of the calendar events it was read at. One the
    /// server does not have is `Error::Invalid`.
    pub(super) async fn event_get_in(&self, account: &str, id: &str) -> Result<(Value, Option<String>)> {
        let args = json!({ "accountId": account, "ids": [id] });
        let responses = self.calendar_call(&[("CalendarEvent/get", args)]).await?;
        let answer = response(&responses, "CalendarEvent/get")?;
        let event = answer["list"].get(0).cloned().ok_or_else(|| Error::invalid(NO_SUCH_EVENT))?;
        Ok((event, answer["state"].as_str().map(str::to_string)))
    }

    /// An event or task in full, for its own screen; with `recurrence_id` one occurrence of it.
    pub async fn event_detail(&self, id: &str, recurrence_id: Option<&str>) -> Result<EventDetail> {
        self.event_detail_in(&self.calendar_account_id(), id, recurrence_id).await
    }

    /// Like [`Connection::event_detail`], for an event of the account `account`.
    pub(super) async fn event_detail_in(
        &self,
        account: &str,
        id: &str,
        recurrence_id: Option<&str>,
    ) -> Result<EventDetail> {
        let (event, _) = self.event_get_in(account, id).await?;
        let (calendars, me) = (self.calendars_in(account).await?, self.my_addresses().await?);
        jscal::detail_at(&event, &calendars, &me, recurrence_id)
    }

    /// Creates an event or task (`id` is `None`) or changes one. Returns its id. Only what the
    /// app owns is written; an update that changes nothing sends nothing.
    pub async fn save_event(&self, id: Option<&str>, input: &EventInput) -> Result<String> {
        self.save_event_in(&self.calendar_account_id(), id, input).await
    }

    /// Like [`Connection::save_event`], but the guests of a meeting the user organises also get an update
    /// (`sendSchedulingMessages`), and only the guests the user was asked about: `told` is their addresses from
    /// [`Connection::event_update_guests`]. Empty `told` never tells anybody (a plain save). When the event's guests
    /// are not exactly `told` as read just before the write (also on the retry after a clash), nothing is written
    /// and the error is `Error::Invalid` with [`GUESTS_CHANGED`].
    pub async fn save_event_telling(&self, id: &str, input: &EventInput, told: &[String]) -> Result<String> {
        let account = self.calendar_account_id();
        if told.is_empty() {
            return self.save_event_in(&account, Some(id), input).await;
        }
        let mut told: Vec<String> = told.iter().map(|a| a.trim().to_lowercase()).collect();
        told.sort();
        told.dedup();
        let me = self.my_addresses_strict().await?;
        self.save_event_with(&account, Some(id), input, Some((&told, &me))).await
    }

    /// Who would get an update if the user saved `input` as a change to this event now: empty unless the user
    /// organises it with guests, `input` changes something the guests see, and the meeting is not already over.
    /// Reads the user's addresses strictly (only when others are on the event), so a server that cannot say who the
    /// user is stops the save.
    pub async fn event_update_guests(&self, id: &str, input: &EventInput) -> Result<Vec<UpdateGuest>> {
        let (event, _) = self.event_get_in(&self.calendar_account_id(), id).await?;
        if !has_multiple_participants(&event) {
            return Ok(Vec::new());
        }
        if jscal::current_input(&event).is_some_and(|old| !jscal::guest_visible_change(&old, input)) {
            return Ok(Vec::new());
        }
        let patch = jscal::update_patch(&event, input)?;
        if jscal::edit_is_over(&event, &patch, None, now_unix()) {
            return Ok(Vec::new());
        }
        let me = self.my_addresses_strict().await?;
        Ok(jscal::update_guests(&event, &me).into_iter().map(|(name, address)| UpdateGuest { name, address }).collect())
    }

    /// Like [`Connection::save_event`], in the calendars of the account `account`.
    pub(super) async fn save_event_in(&self, account: &str, id: Option<&str>, input: &EventInput) -> Result<String> {
        self.save_event_with(account, id, input, None).await
    }

    /// `tell`: the addresses the user confirmed and the user's own addresses; `None` tells nobody.
    async fn save_event_with(
        &self,
        account: &str,
        id: Option<&str>,
        input: &EventInput,
        tell: Option<(&[String], &[String])>,
    ) -> Result<String> {
        let calendars = self.calendars_in(account).await?;
        let Some(id) = id else {
            jscal::validate(input, &calendars, None)?;
            let args = json!({
                "accountId": account,
                "create": { CREATE_ID: jscal::create_object(input) },
            });
            let responses = self.calendar_call(&[("CalendarEvent/set", args)]).await?;
            return created_id(response(&responses, "CalendarEvent/set")?);
        };
        self.change_deciding(account, id, |event| {
            if let Some((told, me)) = tell {
                let now_guests: Vec<String> = jscal::update_guests(event, me).into_iter().map(|(_, a)| a).collect();
                if now_guests != told {
                    return Err(Error::invalid(GUESTS_CHANGED));
                }
            }
            jscal::validate(input, &calendars, jscal::current_input(event).as_ref())?;
            let patch = jscal::update_patch(event, input)?;
            let notify = tell.is_some() && !jscal::edit_is_over(event, &patch, None, now_unix());
            Ok((patch, notify))
        })
        .await?;
        Ok(id.to_string())
    }

    /// How the user stands to one event (and optionally one occurrence of a repeating event) when
    /// deleting it, together with the guests who would be told. Reads the user's addresses strictly
    /// when others are on the event; a non-auth lookup failure returns `Unknown`.
    pub async fn delete_role(&self, id: &str, recurrence_id: Option<&str>) -> Result<DeleteInfo> {
        let unknown = || DeleteInfo {
            role: DeleteRole::Unknown,
            guests: Vec::new(),
            occurrence_role: recurrence_id.map(|_| DeleteRole::Unknown),
            occurrence_guests: Vec::new(),
        };
        let alone = || DeleteInfo {
            role: DeleteRole::Alone,
            guests: Vec::new(),
            occurrence_role: recurrence_id.map(|_| DeleteRole::Alone),
            occurrence_guests: Vec::new(),
        };
        let account = self.calendar_account_id();
        let event = match self.event_get_in(&account, id).await {
            Ok((event, _)) => event,
            Err(e) if is_gone(&e) => return Ok(alone()),
            Err(e @ Error::SignInNeeded { .. }) => return Err(e),
            Err(_) => return Ok(unknown()),
        };
        if !has_multiple_participants(&event) {
            return Ok(alone());
        }
        let me = match self.my_addresses_strict().await {
            Ok(me) => me,
            Err(e @ Error::SignInNeeded { .. }) => return Err(e),
            Err(_) => return Ok(unknown()),
        };
        let now = now_unix();
        let (role, guests) = role_and_guests(&event, &me, None, now);
        let (occurrence_role, occurrence_guests) = match recurrence_id {
            Some(rid) => {
                let (r, g) = role_and_guests(&event, &me, Some(rid), now);
                (Some(r), g)
            }
            None => (None, Vec::new()),
        };
        Ok(DeleteInfo { role, guests, occurrence_role, occurrence_guests })
    }

    /// Deletes an event or task, or one occurrence of a repeating event. Re-reads the event (and
    /// retries once on `ifInState` mismatch): if anyone would be told who is not in `agreed_guests`,
    /// nothing is deleted, nobody is told, and [`DeleteOutcome::GuestsChanged`] returns the current
    /// guests. A guest removed meanwhile does not block the delete; an event nobody is told about
    /// deletes without `sendSchedulingMessages`.
    pub async fn delete_event(
        &self,
        id: &str,
        recurrence_id: Option<&str>,
        agreed_guests: &[String],
    ) -> Result<DeleteOutcome> {
        let account = self.calendar_account_id();
        let agreed = normalize_agreed(agreed_guests);
        let mut me: Option<Vec<String>> = None;
        for _ in 0..2 {
            let (event, state) = match self.event_get_in(&account, id).await {
                Ok(read) => read,
                Err(e) if is_gone(&e) => return Ok(DeleteOutcome::Deleted),
                Err(e) => return Err(e),
            };
            if let Some(rid) = recurrence_id {
                let patch = jscal::exclude_patch(&event, rid)?;
                if jscal::is_excluded(event["recurrenceOverrides"].get(rid)) {
                    return Ok(DeleteOutcome::Deleted);
                }
                let now_guests = self.delete_guests_strict(&event, &mut me, Some(rid), now_unix()).await?;
                if now_guests.iter().any(|(_, addr)| !agreed.contains(addr)) {
                    return Ok(DeleteOutcome::GuestsChanged { guests: to_update_guests(now_guests) });
                }
                let notify = !now_guests.is_empty();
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
                        return Ok(DeleteOutcome::Deleted);
                    }
                }
            }
            let now_guests = self.delete_guests_strict(&event, &mut me, None, now_unix()).await?;
            if now_guests.iter().any(|(_, addr)| !agreed.contains(addr)) {
                return Ok(DeleteOutcome::GuestsChanged { guests: to_update_guests(now_guests) });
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
                    return Ok(DeleteOutcome::Deleted);
                }
            }
        }
        Err(Error::temporary("the event was changed elsewhere while it was being deleted; try again"))
    }

    /// Reads the guests who would be told on delete, fetching the user's identities strictly only
    /// when more than one participant is on the event.
    pub(super) async fn delete_guests_strict(
        &self,
        event: &Value,
        cached_me: &mut Option<Vec<String>>,
        recurrence_id: Option<&str>,
        now: i64,
    ) -> Result<Vec<(String, String)>> {
        if !has_multiple_participants(event) {
            return Ok(Vec::new());
        }
        if cached_me.is_none() {
            *cached_me = Some(self.my_addresses_strict().await?);
        }
        let me = cached_me.as_deref().unwrap_or(&[]);
        Ok(jscal::delete_guests(event, me, recurrence_id, now))
    }

    /// Like [`Connection::delete_event`], in the calendars of the account `account`, and nobody is told.
    pub(super) async fn delete_event_in(&self, account: &str, id: &str, recurrence_id: Option<&str>) -> Result<()> {
        self.delete_event_notifying(account, id, recurrence_id, false).await
    }

    /// Deletes an event of the user's own, telling nobody: the Undo of an entry the assistant made.
    pub async fn delete_event_silently(&self, id: &str) -> Result<()> {
        self.delete_event_in(&self.calendar_account_id(), id, None).await
    }

    async fn delete_event_notifying(
        &self,
        account: &str,
        id: &str,
        recurrence_id: Option<&str>,
        notify: bool,
    ) -> Result<()> {
        if let Some(recurrence_id) = recurrence_id {
            return self.change(account, id, notify, |event| jscal::exclude_patch(event, recurrence_id)).await;
        }
        let mut args = json!({ "accountId": account, "destroy": [id] });
        if notify {
            args["sendSchedulingMessages"] = json!(true);
        }
        let responses = self.calendar_call(&[("CalendarEvent/set", args)]).await?;
        destroyed(response(&responses, "CalendarEvent/set")?, id)
    }

    /// Answers an invitation; the server tells the organizer.
    pub async fn respond_to_event(&self, id: &str, status: &str) -> Result<()> {
        let me = self.my_addresses().await?;
        self.change(&self.calendar_account_id(), id, true, |event| jscal::respond_patch(event, &me, status)).await
    }

    /// Moves a task to the due time `due`, keeping the span to its start when it has one.
    pub async fn move_task_due(&self, id: &str, due: &str) -> Result<()> {
        self.change(&self.calendar_account_id(), id, false, |event| jscal::move_due_patch(event, due)).await
    }

    /// Moves the due time of a task from `from` to `to` (each the local date-time text and
    /// whether it has no time of day; empty text: no due time), patching only that property and
    /// `showWithoutTime`, as of the state it was read at. The property is `field` when given, else
    /// `due` (or `start` for a task that has only a start), so an Undo writes back the same one.
    /// Returns the property written. A task whose due time is no longer `from`, or an entry that is
    /// no task, is `Error::Invalid` and nothing is written.
    pub async fn change_task_due(
        &self,
        id: &str,
        from: (&str, bool),
        to: (&str, bool),
        field: Option<&str>,
    ) -> Result<String> {
        let used = std::sync::Mutex::new(String::new());
        self.change(&self.calendar_account_id(), id, false, |event| {
            if event["@type"] != "Task" {
                return Err(Error::invalid(TASK_CHANGED));
            }
            let key = match field {
                Some(key) if key == "due" || key == "start" => key,
                Some(_) => return Err(Error::invalid(TASK_CHANGED)),
                None if event.get("due").is_none() && event.get("start").is_some() => "start",
                None => "due",
            };
            // The due time as the app reads it everywhere else; the object only picks the property.
            let input = jscal::current_input(event).ok_or_else(|| Error::invalid(TASK_CHANGED))?;
            let plain =
                |(at, day): (&str, bool)| if at.is_empty() { (String::new(), false) } else { (at.to_string(), day) };
            let now = plain((input.start.as_str(), input.all_day));
            *used.lock().unwrap_or_else(|e| e.into_inner()) = key.to_string();
            // Already where it is to go (an answer that was lost the first time): nothing to write.
            if now == plain(to) {
                return Ok(json!({}));
            }
            if now != plain(from) {
                return Err(Error::invalid(TASK_CHANGED));
            }
            let value = if to.0.is_empty() { Value::Null } else { json!(to.0) };
            Ok(json!({ key: value, "showWithoutTime": !to.0.is_empty() && to.1 }))
        })
        .await?;
        let key = used.into_inner().unwrap_or_else(|e| e.into_inner());
        Ok(key)
    }

    /// A task as the server has it, whole, with the state it was read at.
    pub async fn task_raw(&self, id: &str) -> Result<(Value, Option<String>)> {
        self.event_get_in(&self.calendar_account_id(), id).await
    }

    /// Destroys an entry only while the calendar is still in `state` (nothing changed since it was
    /// read). A changed calendar is `Error::Invalid` ("the task changed since it was suggested").
    pub async fn destroy_if_unchanged(&self, id: &str, state: Option<&str>) -> Result<()> {
        let account = self.calendar_account_id();
        let mut args = json!({ "accountId": account, "destroy": [id] });
        if let Some(state) = state {
            args["ifInState"] = json!(state);
        }
        match self.calendar_call(&[("CalendarEvent/set", args)]).await {
            Err(e) if is_state_mismatch(&e) => Err(Error::invalid(TASK_CHANGED)),
            Err(e) => Err(e),
            Ok(responses) => destroyed(response(&responses, "CalendarEvent/set")?, id),
        }
    }

    /// Makes an entry again from what the server gave for it (`CalendarEvent/get`), without the
    /// properties the server sets itself. Its `uid` is kept (the local Stalwart accepts it, see
    /// `dev/notes/stalwart-calendar-recreate.md`). Returns the new id.
    ///
    /// An entry with the same uid that is there already (made by an earlier try whose answer was
    /// lost) counts as made: Stalwart refuses a second entry with a uid it has (`invalidProperties`,
    /// see the note), and it is looked up by uid after any failure that is not a plain refusal.
    pub async fn recreate_event(&self, raw: &Value) -> Result<String> {
        let mut object = raw.as_object().cloned().ok_or_else(|| Error::invalid("there is nothing to make again"))?;
        for key in SERVER_SET {
            object.remove(*key);
        }
        let uid = object.get("uid").and_then(Value::as_str).map(str::to_string);
        if let Some(found) = self.find_uid(uid.as_deref()).await? {
            return Ok(found);
        }
        let args = json!({ "accountId": self.calendar_account_id(), "create": { CREATE_ID: Value::Object(object) } });
        let made = match self.calendar_call(&[("CalendarEvent/set", args)]).await {
            Ok(responses) => created_id(response(&responses, "CalendarEvent/set")?),
            Err(e) => Err(e),
        };
        match made {
            Ok(id) => Ok(id),
            Err(e) => match self.find_uid(uid.as_deref()).await {
                Ok(Some(found)) => Ok(found),
                _ => Err(e),
            },
        }
    }

    /// The id of the entry with this uid in the user's calendars, if there is one.
    async fn find_uid(&self, uid: Option<&str>) -> Result<Option<String>> {
        let Some(uid) = uid.filter(|u| !u.is_empty()) else { return Ok(None) };
        let args = json!({ "accountId": self.calendar_account_id(), "filter": { "uid": uid } });
        let responses = self.calendar_call(&[("CalendarEvent/query", args)]).await?;
        Ok(response(&responses, "CalendarEvent/query")?["ids"].get(0).and_then(Value::as_str).map(str::to_string))
    }

    pub async fn set_task_done(&self, id: &str, done: bool) -> Result<()> {
        self.change(&self.calendar_account_id(), id, false, |event| jscal::progress_patch(event, done)).await
    }

    /// Reads the event, builds a patch from it and sends it as of the state it was read at. The
    /// patches set whole maps, so an event someone else changed in between must not be written
    /// over: then it is read again and the patch rebuilt, once. An empty patch sends nothing.
    /// With `notify` the server also sends the scheduling messages the change calls for.
    pub(super) async fn change(
        &self,
        account: &str,
        id: &str,
        notify: bool,
        build: impl Fn(&Value) -> Result<Value>,
    ) -> Result<()> {
        self.change_deciding(account, id, |event| Ok((build(event)?, notify))).await
    }

    /// Like [`Connection::change`], with both the patch and `notify` decided from the event as read for this try.
    pub(super) async fn change_deciding(
        &self,
        account: &str,
        id: &str,
        build: impl Fn(&Value) -> Result<(Value, bool)>,
    ) -> Result<()> {
        for _ in 0..2 {
            let (event, state) = self.event_get_in(account, id).await?;
            let (patch, notify) = build(&event)?;
            if patch.as_object().is_some_and(|fields| fields.is_empty()) {
                return Ok(());
            }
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
                Ok(responses) => return updated(response(&responses, "CalendarEvent/set")?, id, NO_SUCH_EVENT),
            }
        }
        Err(Error::temporary("the event was changed elsewhere while it was being saved; try again"))
    }

    /// The longest span in seconds the server expands, from the session.
    async fn read_span(&self) -> Result<u64> {
        let session = self.session_json().await?;
        let capability =
            |scope: &Value| scope[CALENDARS_CAPABILITY]["maxExpandedQueryDuration"].as_str().and_then(parse_duration);
        let own = &session["accounts"][self.calendar_account_id()]["accountCapabilities"];
        Ok(capability(own).or_else(|| capability(&session["capabilities"])).unwrap_or(FALLBACK_SPAN_SECS))
    }

    /// The session as JSON. Stalwart answers the well-known URL with a redirect, which is
    /// followed only within the same server, so the token goes nowhere else.
    pub(super) async fn session_json(&self) -> Result<Value> {
        let failed = |e: &dyn std::fmt::Display| Error::temporary(format!("session: {e}"));
        let mut url = url::Url::parse(self.client.session_url()).map_err(|e| failed(&e))?;
        for _ in 0..4 {
            let answer = self
                .http
                .get(url.clone())
                .headers(self.client.headers().clone())
                .send()
                .await
                .map_err(|e| failed(&e))?;
            let status = answer.status();
            if status.is_redirection() {
                let location = answer.headers().get(reqwest::header::LOCATION).and_then(|l| l.to_str().ok());
                let next = location.and_then(|l| url.join(l).ok());
                let place = |u: &url::Url| {
                    (u.scheme().to_string(), u.host_str().map(str::to_string), u.port_or_known_default())
                };
                match next {
                    Some(next) if place(&next) == place(&url) => url = next,
                    _ => return Err(failed(&"the session moved to another server")),
                }
                continue;
            }
            if status.as_u16() == 401 {
                return Err(unauthorized("session: HTTP 401"));
            }
            if !status.is_success() {
                return Err(failed(&format!("HTTP {status}")));
            }
            let bytes = answer.bytes().await.map_err(|e| failed(&e))?;
            return serde_json::from_slice(&bytes).map_err(|e| failed(&format!("the answer is not JSON: {e}")));
        }
        Err(failed(&"too many redirects"))
    }
}

/// The calendars of a `Calendar/get` answer. A calendar the user is not subscribed to or has
/// hidden is not visible; one with no rights stated is read-only.
fn calendars_from(get: &Value) -> Vec<Calendar> {
    let mut out: Vec<(i64, Calendar)> = Vec::new();
    for c in get["list"].as_array().into_iter().flatten() {
        let Some(id) = c["id"].as_str() else { continue };
        let rights = &c["myRights"];
        out.push((
            c["sortOrder"].as_i64().unwrap_or(0),
            Calendar {
                id: id.to_string(),
                name: c["name"].as_str().unwrap_or_default().to_string(),
                color: c["color"].as_str().filter(|s| !s.is_empty()).map(str::to_string),
                is_default: c["isDefault"] == true,
                is_visible: c["isSubscribed"] != false && c["isVisible"] != false,
                may_write: rights["mayWriteAll"] == true || rights["mayWriteOwn"] == true,
            },
        ));
    }
    out.sort_by_key(|(order, _)| *order);
    out.into_iter().map(|(_, calendar)| calendar).collect()
}

/// The `calendarAddress` of each participant identity, without `mailto:`, in lower case.
fn identity_addresses(get: &Value) -> Vec<String> {
    let addresses = get["list"].as_array().into_iter().flatten().filter_map(|i| i["calendarAddress"].as_str());
    addresses.map(|a| jscal::strip_mailto(a).to_lowercase()).filter(|a| !a.is_empty()).collect()
}

/// Whether more than one person is on the event, those on a single occurrence among them.
pub(super) fn has_multiple_participants(event: &Value) -> bool {
    event["participants"].as_object().map_or(0, serde_json::Map::len) > 1
        || jscal::guests_named(event, &[], None).len() > 1
}

pub(super) fn normalize_agreed(agreed: &[String]) -> BTreeSet<String> {
    agreed.iter().map(|a| a.trim().to_lowercase()).filter(|a| !a.is_empty()).collect()
}

pub(super) fn to_update_guests(guests: Vec<(String, String)>) -> Vec<UpdateGuest> {
    guests.into_iter().map(|(name, address)| UpdateGuest { name, address }).collect()
}

pub(super) fn role_and_guests(
    event: &Value,
    me: &[String],
    recurrence_id: Option<&str>,
    now: i64,
) -> (DeleteRole, Vec<UpdateGuest>) {
    let raw = jscal::delete_role_at(event, me, recurrence_id, now);
    let guests = to_update_guests(jscal::delete_guests(event, me, recurrence_id, now));
    let role = if raw == DeleteRole::Organiser && guests.is_empty() { DeleteRole::Alone } else { raw };
    (role, guests)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calendars_as_stalwart_gives_them() {
        let get = json!({"list": [
            {"id": "b", "name": "Stalwart Calendar", "color": null, "sortOrder": 0, "isDefault": true,
             "isSubscribed": true, "isVisible": true,
             "myRights": {"mayWriteAll": true, "mayWriteOwn": true, "mayReadItems": true}},
            {"id": "w", "name": "Work", "color": "#3a7bd5", "sortOrder": -1, "isVisible": false,
             "myRights": {"mayWriteAll": false, "mayWriteOwn": true}},
            {"id": "s", "name": "Shared", "color": "", "isSubscribed": false, "myRights": {"mayReadItems": true}},
            {"name": "no id"}
        ]});
        let found = calendars_from(&get);
        let flags = |c: &Calendar| (c.id.clone(), c.color.clone(), c.is_default, c.is_visible, c.may_write);
        assert_eq!(
            found.iter().map(flags).collect::<Vec<_>>(),
            [
                ("w".into(), Some("#3a7bd5".into()), false, false, true),
                ("b".into(), None, true, true, true),
                ("s".into(), None, false, false, false),
            ]
        );
        assert_eq!(found[1].name, "Stalwart Calendar");
    }

    #[test]
    fn identity_addresses_lose_mailto_and_case() {
        let get = json!({"list": [
            {"id": "a", "calendarAddress": "mailto:Tester@KWeb.test"},
            {"id": "b", "calendarAddress": "alias@kweb.test"},
            {"id": "c", "calendarAddress": null}
        ]});
        assert_eq!(identity_addresses(&get), ["tester@kweb.test", "alias@kweb.test"]);
    }
}

/// What a delete of the assistant checks on a task, read from the server's object.
#[derive(Debug, Clone, PartialEq)]
pub struct TaskFacts {
    pub input: EventInput,
    pub done: bool,
    pub has_participants: bool,
    /// It repeats (a rule of its own, or occurrences changed).
    pub repeats: bool,
}

/// The facts of an entry as the server gave it; None when it cannot be read as one.
pub fn task_facts(raw: &Value) -> Option<TaskFacts> {
    let input = jscal::current_input(raw)?;
    Some(TaskFacts {
        input,
        done: raw["progress"] == "completed",
        has_participants: raw["participants"].as_object().is_some_and(|p| !p.is_empty()),
        repeats: ["recurrenceRule", "recurrenceRules", "recurrenceOverrides"].iter().any(|k| !raw[*k].is_null()),
    })
}
