//! Changing one occurrence of a repeating event from the calendar's editor: title, start, length,
//! place and description, never the calendar, the repeat rule, all-day or the reminders.
//!
//! The write itself is the assistant's (`chat_events::occurrence_patch`); here is what the editor
//! needs around it: the occurrence must still be what the form was opened with, and the guests
//! named to the user must be exactly the guests told.
//!
//! Reminders stay the series': Stalwart 1.3.2 takes an override of `alerts` without an error and
//! gives the occurrence back without it. `calendarIds` and `recurrenceRule` are refused there.

use serde_json::{json, Value};

use super::{
    calendars::GUESTS_CHANGED,
    chat_events::{fields_of, occurrence_patch},
    devcal::apply_patch,
    jscal, Connection,
};
use crate::{
    model::{AiEventFields, Calendar, DeleteRole, EventInput, UpdateGuest},
    Error, Result,
};

pub(crate) const OCCURRENCE_CHANGED: &str =
    "This occurrence was changed, moved or removed in the meantime. Open it again to change it.";
const SERIES_ONLY: &str =
    "The calendar, the repeat, the reminders, the time zone and all-day can only be changed for the whole series.";
const NOT_ORGANISER: &str = "Someone else organises this event. Only they can change it.";
const A_TASK: &str = "One occurrence of a repeating task cannot be changed on its own.";

/// What a save would do: the patch (empty: nothing to write) and who is told of it.
struct Plan {
    patch: Value,
    guests: Vec<(String, String)>,
}

/// The user's addresses, or why they could not be read: that only matters when others are on the event.
type Me = Result<Vec<String>>;

impl Connection {
    /// Who would get an update if the user saved `after` for this occurrence now: empty unless the user organises the
    /// event with guests and something they see changed. `before`: the occurrence as the form was opened with it.
    pub async fn occurrence_update_guests(
        &self,
        id: &str,
        recurrence_id: &str,
        before: &EventInput,
        after: &EventInput,
    ) -> Result<Vec<UpdateGuest>> {
        let account = self.calendar_account_id();
        let (calendars, me) = (self.calendars_in(&account).await?, self.occurrence_me().await?);
        let (event, _) = self.event_get_in(&account, id).await?;
        let plan = plan(&event, recurrence_id, before, after, &calendars, &me)?;
        Ok(plan.guests.into_iter().map(|(name, address)| UpdateGuest { name, address }).collect())
    }

    /// Changes one occurrence from `before` to `after`, writing only what differs, as of the state it was read at.
    /// An occurrence that is no longer `before` is refused with [`OCCURRENCE_CHANGED`]; one that is `after` already is
    /// left alone. `told`: the addresses from [`Connection::occurrence_update_guests`] the user agreed to. When they
    /// are not exactly the guests to be told (also: none given and there are some), nothing is written and the error
    /// is [`GUESTS_CHANGED`].
    pub async fn save_occurrence(
        &self,
        id: &str,
        recurrence_id: &str,
        before: &EventInput,
        after: &EventInput,
        told: &[String],
    ) -> Result<()> {
        let account = self.calendar_account_id();
        let mut told: Vec<String> = told.iter().map(|a| a.trim().to_lowercase()).collect();
        told.sort();
        told.dedup();
        let (calendars, me) = (self.calendars_in(&account).await?, self.occurrence_me().await?);
        self.change(&account, id, !told.is_empty(), |event| {
            let plan = plan(event, recurrence_id, before, after, &calendars, &me)?;
            if plan.patch != json!({}) && !plan.guests.iter().map(|(_, address)| address).eq(told.iter()) {
                return Err(Error::invalid(GUESTS_CHANGED));
            }
            Ok(plan.patch)
        })
        .await
    }

    /// A sign-in that ended is an error at once; any other failure waits until it is known whether others are invited.
    async fn occurrence_me(&self) -> Result<Me> {
        match self.my_addresses_strict().await {
            Err(e @ Error::SignInNeeded { .. }) => Err(e),
            me => Ok(me),
        }
    }
}

fn plan(
    event: &Value,
    rid: &str,
    before: &EventInput,
    after: &EventInput,
    calendars: &[Calendar],
    me: &Me,
) -> Result<Plan> {
    if jscal::is_task(event) || after.is_task {
        return Err(Error::invalid(A_TASK));
    }
    let fixed = |i: &EventInput| {
        let i = i.clone();
        (i.calendar_id, i.all_day, i.time_zone, i.repeat, i.alert_minutes)
    };
    if fixed(before) != fixed(after) {
        return Err(Error::invalid(SERIES_ONLY));
    }
    let people = people(event, rid);
    let alone = |p: &Value| p["participants"].as_object().is_none_or(|all| all.len() <= 1);
    let me: &[String] = match me {
        Ok(me) => me,
        Err(_) if alone(event) && alone(&people) => &[],
        Err(_) => return Err(Error::temporary("who is invited could not be read; try again")),
    };
    if [event, &people].iter().any(|e| jscal::delete_role(e, me) == DeleteRole::Guest) {
        return Err(Error::invalid(NOT_ORGANISER));
    }
    let current = jscal::detail_at(event, calendars, me, Some(rid)).map_err(|e| match e {
        Error::Invalid { .. } => Error::invalid(OCCURRENCE_CHANGED),
        other => other,
    })?;
    let now = current.input;
    let nothing = Plan { patch: json!({}), guests: Vec::new() };
    // Also a save whose answer was lost and that is made again.
    if same(before, after) || same(&now, after) {
        return Ok(nothing);
    }
    if !same(&now, before) {
        return Err(Error::invalid(OCCURRENCE_CHANGED));
    }
    let series = fields_of(event, me, None)?;
    let wanted = merged(rid, &now, before, after, &series);
    jscal::validate(&wanted, calendars, Some(&now))?;
    let guests = jscal::update_guests(&people, me);
    let patch = occurrence_patch(event, rid, &fields(&now), &fields(&wanted), &series, !guests.is_empty())?;
    Ok(Plan { patch, guests })
}

fn fields(input: &EventInput) -> AiEventFields {
    AiEventFields {
        title: input.title.clone(),
        start: input.start.clone(),
        duration_secs: input.duration_secs,
        all_day: input.all_day,
        location: input.location.clone(),
        description: input.description.clone(),
    }
}

/// The start as the form knows it: an all-day entry has only a day.
fn start_of(input: &EventInput) -> &str {
    let day = |start: &str| start.find('T').unwrap_or(start.len());
    if input.all_day {
        &input.start[..day(&input.start)]
    } else {
        &input.start
    }
}

/// The same occurrence to the user. The form trims its texts.
fn same(a: &EventInput, b: &EventInput) -> bool {
    a.title.trim() == b.title.trim()
        && a.location.trim() == b.location.trim()
        && a.description.trim() == b.description.trim()
        && (a.all_day, start_of(a), a.duration_secs, &a.time_zone)
            == (b.all_day, start_of(b), b.duration_secs, &b.time_zone)
}

/// The occurrence as it is now with what the user changed. A text or day that is the series' own again takes the
/// series' exact value, so that its override goes.
fn merged(rid: &str, now: &EventInput, before: &EventInput, after: &EventInput, series: &AiEventFields) -> EventInput {
    let text = |now: &str, before: &str, after: &str, series: &str| {
        let after = after.trim();
        let kept = [now, series].into_iter().zip([before.trim(), series.trim()]).find(|(_, same)| *same == after);
        kept.map_or(after, |(value, _)| value).to_string()
    };
    let own_day = EventInput { start: rid.to_string(), ..now.clone() };
    let start = if start_of(after) == start_of(before) {
        &now.start
    } else if start_of(after) == start_of(&own_day) {
        &own_day.start
    } else {
        &after.start
    };
    EventInput {
        title: text(&now.title, &before.title, &after.title, &series.title),
        location: text(&now.location, &before.location, &after.location, &series.location),
        description: text(&now.description, &before.description, &after.description, &series.description),
        start: start.clone(),
        duration_secs: after.duration_secs,
        ..now.clone()
    }
}

/// An event with only the people of this occurrence: the series' with the occurrence's own changes to them. The
/// series' organiser stays the organiser.
fn people(event: &Value, rid: &str) -> Value {
    let series = json!({ "participants": event["participants"] });
    let own = event["recurrenceOverrides"][rid].as_object().into_iter().flatten();
    let own = own.filter(|(key, _)| *key == "participants" || key.starts_with("participants/"));
    let mut people = apply_patch(&series, &Value::Object(own.map(|(k, v)| (k.clone(), v.clone())).collect()));
    let owners = event["participants"].as_object().into_iter().flatten().filter(|(_, p)| p["roles"]["owner"] == true);
    for (id, owner) in owners {
        if !people["participants"].is_object() {
            people["participants"] = json!({});
        }
        people["participants"][id] = owner.clone();
    }
    people
}
