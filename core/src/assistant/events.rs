//! Changes of the chat to events that are already there: change the title, time, place or
//! description of an event, of a whole repeating series or of one occurrence, and delete an event
//! or one occurrence. Each is a card that shows exactly that change and is done only on the user's
//! tap: none is automatic, and deleting is also never done in a batch.
//!
//! Who is told is the core's choice, by the user's role on the event (as the app's own delete
//! decides it): an event the user organises with guests is changed with an update to them, and
//! deleting it sends them a cancellation (which cannot be undone, so its card says so); an
//! invitation the user only attends is never changed, and deleting it takes it off the user's own
//! calendar without telling anyone. Own calendars only. No network code, no `Store`, no `Core`.

use chrono::NaiveDateTime;
use serde_json::Value;

use super::{
    changes::{parse_start, Applied, Undo, Writer, LOCAL_FORMAT},
    tasks::{in_task_zone, other_zone, shown},
    tools::{id_arg, int_arg, optional_id, text_arg, zone_of, Env, Look},
};
use crate::{
    model::{AiApplied, AiChange, AiEventFields, AiRisk, AiToolKind, DeleteRole, EventDetail},
    Error, Result,
};

const NOT_AN_EVENT: &str = "there is no such calendar entry; use an id from list_events";
const A_TASK: &str = "that entry is a task; use the task tools";
const READ_ONLY: &str = "that entry is in a calendar the user cannot change";
const INVITATION: &str = "that event is an invitation from someone else; only its organiser can change it";
const WHICH: &str = "that event repeats: say which with 'which': \"this\" (with its recurrence_id from list_events) \
     or \"all\"";
const NO_OCCURRENCE: &str = "'which' \"this\" needs the recurrence_id of the occurrence, from list_events";
const NOT_REPEATING: &str = "that event does not repeat; leave out 'which' and 'recurrence_id'";
const SAME: &str = "nothing would change";
const SERIES_DATE: &str =
    "for the whole series only the time of day can change; its first date stays. A date alone makes it \
     all day only on its first date; to move one day, change that occurrence (which \"this\")";
const BAD_START: &str = "the argument 'start' must be a local date or date and time such as 2026-11-12T10:00:00";
const CHANGED: &str = "the event changed since it was suggested";
const TITLE_CHARS: usize = 300;
const LOCATION_CHARS: usize = 500;
const DESCRIPTION_CHARS: usize = 4_000;

fn refuse<T>(sentence: &str) -> Result<T> {
    Err(Error::invalid(sentence))
}

/// Whether a change is one of this file's.
pub fn is_own(change: &AiChange) -> bool {
    matches!(change, AiChange::ChangeEvent { .. } | AiChange::DeleteEvent { .. })
}

/// Deleting, and changing a meeting the guests hear about, ask for a confirmation on the card.
pub fn risk(change: &AiChange) -> AiRisk {
    match change {
        AiChange::DeleteEvent { .. } | AiChange::ChangeEvent { guests_told: true, .. } => AiRisk::Confirm,
        _ => AiRisk::Change,
    }
}

/// Done only by its own tap: never in a batch.
pub fn one_at_a_time(change: &AiChange) -> bool {
    matches!(change, AiChange::DeleteEvent { .. } | AiChange::ChangeEvent { guests_told: true, .. })
}

/// The user's role on an event as its detail shows it (as `jscal::delete_role_at` reads the object): someone who is
/// only on an occurrence makes it a meeting too.
fn role_of(look: &Look<'_>, detail: &EventDetail, id: &str, recurrence_id: Option<&str>) -> Result<DeleteRole> {
    let Some(me) = detail.participants.iter().find(|p| p.is_me) else { return Ok(DeleteRole::Alone) };
    Ok(if detail.participants.len() <= 1 && look.event_guests(id, recurrence_id)?.is_empty() {
        DeleteRole::Alone
    } else if me.is_organizer {
        DeleteRole::Organiser
    } else {
        DeleteRole::Guest
    })
}

fn fields_of(detail: &EventDetail) -> AiEventFields {
    let input = &detail.input;
    AiEventFields {
        title: input.title.clone(),
        start: input.start.clone(),
        duration_secs: input.duration_secs,
        all_day: input.all_day,
        location: input.location.clone(),
        description: input.description.clone(),
    }
}

/// The guests a meeting's update or cancellation goes to: each one's name and address.
fn guests_of(look: &Look<'_>, id: &str, recurrence_id: Option<&str>) -> Result<Vec<String>> {
    let guests = look.event_guests(id, recurrence_id)?.into_iter();
    Ok(guests
        .map(|(name, address)| match name.trim() {
            "" => address,
            name => format!("{name} <{address}>"),
        })
        .collect())
}

/// The event (or the occurrence) the arguments name, and whether that is a whole series.
fn target(look: &Look<'_>, args: &Value) -> Result<(String, Option<String>, bool, EventDetail)> {
    let id = id_arg(args, "event_id")?;
    let series = look.event(&id, None).map_err(|e| match e {
        Error::Invalid { .. } => Error::invalid(NOT_AN_EVENT),
        other => other,
    })?;
    if series.input.is_task {
        return refuse(A_TASK);
    }
    let own = look.calendars()?.iter().any(|c| c.id == series.input.calendar_id && c.may_write);
    if !series.may_write || !own {
        return refuse(READ_ONLY);
    }
    let repeats = series.input.repeat.is_some() || series.has_complex_repeat;
    let which = text_arg(args, "which")?.map(|w| w.trim().to_ascii_lowercase()).filter(|w| !w.is_empty());
    let recurrence = optional_id(args, "recurrence_id")?;
    match (repeats, which.as_deref(), recurrence) {
        (false, None, None) => Ok((id, None, false, series)),
        (false, _, _) => refuse(NOT_REPEATING),
        (true, Some("all"), _) => Ok((id, None, true, series)),
        (true, Some("this"), Some(rid)) => {
            // The occurrence as the app names it everywhere: one form only, or none at all.
            let rid = NaiveDateTime::parse_from_str(rid.trim(), LOCAL_FORMAT)
                .map(|at| at.format(LOCAL_FORMAT).to_string())
                .map_err(|_| {
                    Error::invalid("the recurrence_id must be one list_events gave, such as 2026-11-18T09:00:00")
                })?;
            let one = look.event(&id, Some(&rid)).map_err(|e| match e {
                Error::Invalid { .. } => {
                    Error::invalid("there is no such occurrence; use a recurrence_id from list_events")
                }
                other => other,
            })?;
            Ok((id, Some(rid), false, one))
        }
        (true, Some("this"), None) => refuse(NO_OCCURRENCE),
        (true, _, _) => refuse(WHICH),
    }
}

fn bounded(args: &Value, key: &str, most: usize, now: &str) -> Result<String> {
    match text_arg(args, key)? {
        None => Ok(now.to_string()),
        Some(text) if text.chars().count() > most => Err(Error::invalid(format!("the {key} is too long"))),
        Some(text) => Ok(text.trim().to_string()),
    }
}

pub(super) fn propose(look: &Look<'_>, env: &Env<'_>, kind: AiToolKind, args: &Value) -> Result<AiChange> {
    zone_of(env.zone)?;
    let (event_id, recurrence_id, series, detail) = target(look, args)?;
    let calendar_name =
        look.calendars()?.into_iter().find(|c| c.id == detail.input.calendar_id).map(|c| c.name).unwrap_or_default();
    let zone = other_zone(&detail.input, env);
    let before = fields_of(&detail);
    match kind {
        AiToolKind::ChangeEvent => {
            // Without the occurrence: a change of one can reach the guests of the others.
            let role = role_of(look, &detail, &event_id, None)?;
            if role == DeleteRole::Guest {
                return refuse(INVITATION);
            }
            let mut after = before.clone();
            after.title = bounded(args, "title", TITLE_CHARS, &before.title)?;
            if after.title.is_empty() {
                return refuse("the title cannot be empty");
            }
            after.location = bounded(args, "location", LOCATION_CHARS, &before.location)?;
            after.description = bounded(args, "description", DESCRIPTION_CHARS, &before.description)?;
            if let Some(text) = text_arg(args, "start")?.map(str::trim).filter(|t| !t.is_empty()) {
                let (at, only_date) = parse_start(text).ok_or_else(|| Error::invalid(BAD_START))?;
                let mut at = in_task_zone(at, only_date, detail.input.time_zone.as_deref(), env)?;
                if series {
                    // The whole series keeps its first date: only the time of day is taken.
                    let first = NaiveDateTime::parse_from_str(&before.start, LOCAL_FORMAT)
                        .map(|f| f.date())
                        .unwrap_or_else(|_| at.date());
                    if only_date && at.date() != first {
                        return refuse(SERIES_DATE);
                    }
                    at = first.and_time(at.time());
                }
                after.start = at.format(LOCAL_FORMAT).to_string();
                after.all_day = only_date;
            }
            let minutes = int_arg(args, "duration_minutes")?;
            if let Some(minutes) = minutes {
                if !(1..=7 * 24 * 60).contains(&minutes) {
                    return refuse("'duration_minutes' must be between 1 and 10080");
                }
                after.duration_secs = minutes * 60;
            }
            // A switch between all day and a time of day gets a length that fits it, unless one was given.
            if after.all_day != before.all_day && minutes.is_none() {
                after.duration_secs = if after.all_day { 86_400 } else { 3_600 };
            }
            // The shape the app's own editor allows (all day from midnight, whole days, a start it reads).
            let mut input = detail.input.clone();
            input.title = after.title.clone();
            input.start = after.start.clone();
            input.duration_secs = after.duration_secs;
            input.all_day = after.all_day;
            input.location = after.location.clone();
            input.description = after.description.clone();
            crate::jmap::validate_event(&input, &look.calendars()?, Some(&detail.input))?;
            if after == before {
                return refuse(SAME);
            }
            if recurrence_id.is_some() && after.all_day != before.all_day {
                return refuse("one occurrence cannot be made all-day or timed; change the series");
            }
            let guests_told = role == DeleteRole::Organiser
                && !look.event_is_over(&event_id, recurrence_id.as_deref(), Some((&before, &after)), env.now)?;
            let guests = if guests_told { guests_of(look, &event_id, None)? } else { Vec::new() };
            Ok(AiChange::ChangeEvent {
                event_id,
                recurrence_id,
                series,
                calendar_name,
                before: AiEventFields { title: shown(&before.title), ..before },
                after: AiEventFields { title: shown(&after.title), ..after },
                guests_told,
                guests,
                zone,
            })
        }
        AiToolKind::DeleteEvent => {
            let role = role_of(look, &detail, &event_id, recurrence_id.as_deref())?;
            let role = if role == DeleteRole::Organiser
                && look.event_is_over(&event_id, recurrence_id.as_deref(), None, env.now)?
            {
                DeleteRole::OrganiserPast
            } else {
                role
            };
            let guests = match role {
                DeleteRole::Organiser => guests_of(look, &event_id, recurrence_id.as_deref())?,
                _ => Vec::new(),
            };
            Ok(AiChange::DeleteEvent {
                event_id,
                recurrence_id,
                series,
                calendar_name,
                fields: AiEventFields { title: shown(&before.title), ..before },
                guests,
                role,
                zone,
            })
        }
        _ => refuse("that tool suggests no change"),
    }
}

/// Acts once, checked again by the writer on the copy it reads.
pub(super) fn apply(writer: &dyn Writer, change: &AiChange) -> Applied {
    let done = |undo: Option<Undo>| Applied {
        result: Ok(AiApplied { can_undo: undo.is_some(), event_id: None, notice: String::new(), draft_id: None }),
        undo,
    };
    match change {
        AiChange::ChangeEvent { event_id, recurrence_id, before, after, guests_told, guests, .. } => {
            let role = if *guests_told { DeleteRole::Organiser } else { DeleteRole::Alone };
            match writer.change_event_fields(event_id, recurrence_id.as_deref(), before, after, role, guests) {
                Ok(()) => done(Some(Undo::EventFields {
                    id: event_id.clone(),
                    recurrence_id: recurrence_id.clone(),
                    from: after.clone(),
                    to: before.clone(),
                    role,
                    guests: guests.clone(),
                })),
                Err(e) => Applied { result: Err(e), undo: None },
            }
        }
        AiChange::DeleteEvent { event_id, recurrence_id, fields, role, guests, .. } => {
            let card_guests = crate::jmap::card_addresses(guests);
            let check = |now: &AiEventFields, now_role: DeleteRole, now_guests: &[String]| {
                let same = AiEventFields { title: shown(&now.title), ..now.clone() } == *fields;
                let role_ok =
                    now_role == *role || (*role == DeleteRole::Organiser && now_role == DeleteRole::OrganiserPast);
                let guests_ok = now_role != DeleteRole::Organiser || now_guests == card_guests.as_slice();
                if same && role_ok && guests_ok {
                    Ok(())
                } else {
                    refuse(CHANGED)
                }
            };
            match writer.delete_event_checked(event_id, recurrence_id.as_deref(), &check) {
                Ok(snapshot) => done(snapshot.map(|snapshot| Undo::RestoreEvent { snapshot })),
                Err((e, snapshot)) => {
                    Applied { result: Err(e), undo: snapshot.map(|snapshot| Undo::RestoreEvent { snapshot }) }
                }
            }
        }
        _ => Applied { result: Err(Error::invalid("that is no change of an event")), undo: None },
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{
        super::{
            changes::{self, automatic},
            tools::fake::{Call, Fake},
        },
        *,
    };
    use crate::model::{AiActionMode, Occurrence};

    const ENV: Env<'static> = Env {
        zone: "Europe/Istanbul",
        now: 1_794_000_000,
        actions: AiActionMode::AskFirst,
        limits: crate::assistant::request::Limits::SMALL,
    };

    fn with_event(id: &str, calendar: &str, repeats: bool) -> Fake {
        let fake = Fake::new();
        fake.entries.borrow_mut().push(Occurrence {
            event_id: id.into(),
            recurrence_id: None,
            calendar_id: calendar.into(),
            title: "Dentist".into(),
            location: String::new(),
            starts_at: 1_794_000_000,
            ends_at: 1_794_003_600,
            all_day: false,
            is_task: false,
            is_done: false,
            is_recurring: repeats,
            my_status: None,
        });
        fake
    }

    fn suggest(fake: &Fake, kind: AiToolKind, args: Value) -> Result<AiChange> {
        changes::propose(fake, &ENV, kind, &args)
    }

    #[test]
    fn a_change_shows_before_and_after_asks_and_is_undone() {
        let fake = with_event("e1", "home", false);
        let change =
            suggest(&fake, AiToolKind::ChangeEvent, json!({ "event_id": "e1", "title": "Dentist (moved)" })).unwrap();
        let AiChange::ChangeEvent { before, after, series, recurrence_id, guests_told, .. } = &change else { panic!() };
        assert_eq!((before.title.as_str(), after.title.as_str()), ("Dentist", "Dentist (moved)"));
        assert!(!series && recurrence_id.is_none() && !guests_told);
        assert_eq!(before.start, after.start, "what was left out stays");
        assert!(!automatic(&change, changes::risk(&change)));
        let applied = changes::apply(&fake, &fake, &change);
        applied.result.unwrap();
        assert_eq!(fake.entries.borrow()[0].title, "Dentist (moved)");
        changes::undo(&fake, &applied.undo.unwrap()).unwrap();
        assert_eq!(fake.entries.borrow()[0].title, "Dentist");
        assert_eq!(
            suggest(&fake, AiToolKind::ChangeEvent, json!({ "event_id": "e1", "title": "Dentist" }))
                .unwrap_err()
                .to_string(),
            SAME
        );
    }

    #[test]
    fn a_repeating_event_needs_which_and_a_delete_is_tap_only_and_undone() {
        let series = with_event("e1", "home", true);
        let said = |args: Value| suggest(&series, AiToolKind::DeleteEvent, args).unwrap_err().to_string();
        assert_eq!(said(json!({ "event_id": "e1" })), WHICH);
        assert_eq!(said(json!({ "event_id": "e1", "which": "this" })), NO_OCCURRENCE);
        let all = suggest(&series, AiToolKind::DeleteEvent, json!({ "event_id": "e1", "which": "all" })).unwrap();
        assert!(matches!(all, AiChange::DeleteEvent { series: true, recurrence_id: None, .. }));
        assert_eq!(said(json!({ "event_id": "nope" })), NOT_AN_EVENT);

        let fake = with_event("e2", "home", false);
        let delete = suggest(&fake, AiToolKind::DeleteEvent, json!({ "event_id": "e2" })).unwrap();
        assert_eq!(changes::risk(&delete), AiRisk::Confirm);
        assert!(one_at_a_time(&delete) && !automatic(&delete, changes::risk(&delete)));
        let applied = changes::apply(&fake, &fake, &delete);
        applied.result.unwrap();
        assert!(fake.entries.borrow().is_empty());
        changes::undo(&fake, &applied.undo.unwrap()).unwrap();
        assert!(matches!(fake.calls.borrow().last(), Some(Call::Restore(_))));
        assert_eq!(fake.entries.borrow().len(), 1);
        assert_eq!(said_on(&with_event("e3", "hol", false)), READ_ONLY);
    }

    fn said_on(fake: &Fake) -> String {
        suggest(fake, AiToolKind::DeleteEvent, json!({ "event_id": "e3" })).unwrap_err().to_string()
    }
}
