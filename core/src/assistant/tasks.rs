//! Changes of the chat to tasks that are already there: done or not done, a new due date, and
//! deleting one. Each is a card that shows exactly that change and is done only on the user's tap:
//! none of them is automatic (task titles can come from invitations), and deleting is also never
//! done in a batch (`ai_apply_all`), and its card says what is deleted.
//!
//! Only tasks of the signed-in account's own calendars that the user may change, that do not
//! repeat (a repeating task is a later stage) and that have no participants. Each apply reads the
//! task again and refuses when it is no longer what the card showed. No network code, no `Store`
//! and no `Core` in this file.

use chrono::{NaiveDateTime, TimeZone};
use chrono_tz::Tz;
use serde_json::Value;

use super::{
    changes::{parse_start, Applied, Undo, Writer, LOCAL_FORMAT},
    prompts,
    tools::{bool_arg, id_arg, text_arg, zone_of, Env, Look},
};
use crate::{
    jmap::TaskFacts,
    model::{AiApplied, AiChange, AiRisk, AiToolKind, EventDetail, EventInput},
    Error, Result,
};

const NOT_A_TASK: &str = "that entry is not a task; use an id from list_tasks";
const REPEATS: &str = "the assistant cannot change a repeating task yet";
const READ_ONLY: &str = "that task is in a calendar the user cannot change";
const INVITED: &str = "that task has participants; the assistant does not change it";
const CHANGED: &str = "the task changed since it was suggested";
const BAD_DUE: &str = "the argument 'due' must be a local date or date and time such as 2026-11-12T10:00:00, \
     or empty for no due date";
const NO_SUCH_TIME: &str = "that time does not exist on that day (the clocks change then); choose another time";
const BAD_ZONE: &str = "the task's time zone is not known, so its due time cannot be changed";
/// The longest title a card shows (characters).
const TITLE_CHARS: usize = 300;

fn refuse<T>(sentence: &str) -> Result<T> {
    Err(Error::invalid(sentence))
}

/// Whether a change is one of this file's.
pub fn is_own(change: &AiChange) -> bool {
    matches!(change, AiChange::TaskDone { .. } | AiChange::TaskDue { .. } | AiChange::DeleteTask { .. })
}

/// Deleting asks for a confirmation on its card; the others are ordinary changes.
pub fn risk(change: &AiChange) -> AiRisk {
    match change {
        AiChange::DeleteTask { .. } => AiRisk::Confirm,
        _ => AiRisk::Change,
    }
}

/// A change that is done only by its own tap: never in a batch.
pub fn one_at_a_time(change: &AiChange) -> bool {
    matches!(change, AiChange::DeleteTask { .. })
}

/// A title as a card shows it: one line, at most [`TITLE_CHARS`] characters. The checks compare
/// the same form, so a card never stands for a task it does not show.
pub(crate) fn shown(title: &str) -> String {
    let cut: String = prompts::flatten(title).trim().chars().take(TITLE_CHARS).collect();
    // Trimmed after the cut too, so that showing a shown title changes nothing.
    cut.trim_end().to_string()
}

/// The task's own zone when it is not the phone's; None for the phone's zone or a floating time.
pub(super) fn other_zone(input: &EventInput, env: &Env<'_>) -> Option<String> {
    input.time_zone.clone().filter(|z| z != env.zone)
}

/// The task as it is now, if the assistant may change it. Only a refusal of the server means "not
/// a task"; offline and sign-in stay their own errors.
fn task(look: &Look<'_>, id: &str) -> Result<EventDetail> {
    let detail = look.event(id, None).map_err(|e| match e {
        Error::Invalid { .. } => Error::invalid(NOT_A_TASK),
        other => other,
    })?;
    if !detail.input.is_task {
        return refuse(NOT_A_TASK);
    }
    if detail.input.repeat.is_some() || detail.has_complex_repeat {
        return refuse(REPEATS);
    }
    if !detail.participants.is_empty() {
        return refuse(INVITED);
    }
    let own = look.calendars()?.iter().any(|c| c.id == detail.input.calendar_id && c.may_write);
    if !detail.may_write || !own {
        return refuse(READ_ONLY);
    }
    Ok(detail)
}

/// A due time the model gave in the phone's zone, as the task's own zone has it (a floating task
/// and a date without a time of day stay as they are).
pub(super) fn in_task_zone(
    at: NaiveDateTime,
    only_date: bool,
    task_zone: Option<&str>,
    env: &Env<'_>,
) -> Result<NaiveDateTime> {
    let Some(task_zone) = task_zone.filter(|z| *z != env.zone && !only_date) else { return Ok(at) };
    let (phone, task): (Tz, Tz) = (zone_of(env.zone)?, task_zone.parse().map_err(|_| Error::invalid(BAD_ZONE))?);
    let moment = phone.from_local_datetime(&at).earliest().ok_or_else(|| Error::invalid(NO_SUCH_TIME))?;
    Ok(moment.with_timezone(&task).naive_local())
}

pub(super) fn propose(look: &Look<'_>, env: &Env<'_>, kind: AiToolKind, args: &Value) -> Result<AiChange> {
    let id = id_arg(args, "task_id")?;
    let detail = task(look, &id)?;
    let input = &detail.input;
    let (title, due, all_day, zone) = (shown(&input.title), input.start.clone(), input.all_day, other_zone(input, env));
    match kind {
        AiToolKind::MarkTask => {
            let done = bool_arg(args, "done")?.ok_or_else(|| Error::invalid("the argument 'done' is missing"))?;
            if detail.is_done == done {
                return refuse(if done { "that task is done already" } else { "that task is not done" });
            }
            Ok(AiChange::TaskDone { event_id: id, title, due, all_day, zone, done })
        }
        AiToolKind::ChangeTaskDue => {
            zone_of(env.zone)?;
            let (new_due, new_all_day) = match text_arg(args, "due")?.map(str::trim) {
                None => return refuse("the argument 'due' is missing"),
                Some("") => (String::new(), false),
                Some(text) => match parse_start(text) {
                    Some((at, only_date)) => {
                        let at = in_task_zone(at, only_date, input.time_zone.as_deref(), env)?;
                        (at.format(LOCAL_FORMAT).to_string(), only_date)
                    }
                    None => return refuse(BAD_DUE),
                },
            };
            if (new_due.as_str(), new_all_day) == (due.as_str(), all_day) {
                return refuse("the task is due then already");
            }
            Ok(AiChange::TaskDue {
                event_id: id,
                title,
                before: due,
                before_all_day: all_day,
                due: new_due,
                all_day: new_all_day,
                zone,
            })
        }
        AiToolKind::DeleteTask => {
            let calendar_name =
                look.calendars()?.into_iter().find(|c| c.id == input.calendar_id).map(|c| c.name).unwrap_or_default();
            Ok(AiChange::DeleteTask { event_id: id, title, due, all_day, zone, done: detail.is_done, calendar_name })
        }
        _ => refuse("that tool suggests no change"),
    }
}

/// Reads the task again, checks that it is still what the card showed, acts once.
pub(super) fn apply(look: &Look<'_>, writer: &dyn Writer, change: &AiChange) -> Applied {
    let done = |undo: Option<Undo>| Applied {
        result: Ok(AiApplied { can_undo: undo.is_some(), event_id: None, notice: String::new(), draft_id: None }),
        undo,
    };
    let failed = |e: Error, undo: Option<Undo>| Applied { result: Err(e), undo };
    if let AiChange::DeleteTask { .. } = change {
        return match delete(look, writer, change) {
            Ok(raw) => done(Some(Undo::Recreate { raw })),
            // Not known whether it was deleted: the copy is kept, so that it can be made again.
            Err((e, raw)) => failed(e, raw.map(|raw| Undo::Recreate { raw })),
        };
    }
    match act(look, writer, change) {
        Ok(undo) => done(undo),
        Err(e) => failed(e, None),
    }
}

fn act(look: &Look<'_>, writer: &dyn Writer, change: &AiChange) -> Result<Option<Undo>> {
    match change {
        AiChange::TaskDone { event_id, title, done, .. } => {
            let now = task(look, event_id)?;
            if shown(&now.input.title) != *title {
                return refuse(CHANGED);
            }
            if now.is_done == *done {
                return Ok(None);
            }
            writer.set_task_done(event_id, *done)?;
            Ok(Some(Undo::TaskDone { id: event_id.clone(), done: !*done }))
        }
        AiChange::TaskDue { event_id, title, before, before_all_day, due, all_day, .. } => {
            let now = task(look, event_id)?;
            if shown(&now.input.title) != *title {
                return refuse(CHANGED);
            }
            let (from, to) = ((before.clone(), *before_all_day), (due.clone(), *all_day));
            if (now.input.start.as_str(), now.input.all_day) == (due.as_str(), *all_day) {
                return Ok(None);
            }
            let field = writer.change_task_due(event_id, (&from.0, from.1), (&to.0, to.1), None)?;
            Ok(Some(Undo::TaskDue { id: event_id.clone(), from: to, to: from, field }))
        }
        _ => refuse("that is no change of a task"),
    }
}

/// Deletes the task the card shows, checked again on the very copy that is deleted. The error
/// comes with that copy when it is not known whether the server deleted it.
fn delete(
    look: &Look<'_>,
    writer: &dyn Writer,
    change: &AiChange,
) -> std::result::Result<String, (Error, Option<String>)> {
    let AiChange::DeleteTask { event_id, title, due, all_day, done, .. } = change else {
        return Err((Error::invalid("that is no change of a task"), None));
    };
    let now = task(look, event_id).map_err(|e| (e, None))?;
    let calendar_id = now.input.calendar_id.clone();
    let check = |facts: &TaskFacts| {
        let same = facts.input.is_task
            && shown(&facts.input.title) == *title
            && (facts.input.start.as_str(), facts.input.all_day) == (due.as_str(), *all_day)
            && facts.input.calendar_id == calendar_id
            && facts.done == *done;
        match (same, facts.has_participants, facts.repeats) {
            (_, true, _) => refuse(INVITED),
            (_, _, true) => refuse(REPEATS),
            (false, _, _) => refuse(CHANGED),
            (true, false, false) => Ok(()),
        }
    };
    writer.delete_task(event_id, &check)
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

    fn with_task(id: &str, calendar: &str, done: bool, repeats: bool) -> Fake {
        let fake = Fake::new();
        fake.entries.borrow_mut().push(Occurrence {
            event_id: id.into(),
            recurrence_id: None,
            calendar_id: calendar.into(),
            title: "Pay rent".into(),
            location: String::new(),
            starts_at: 1_794_000_000,
            ends_at: 1_794_000_000,
            all_day: false,
            is_task: true,
            is_done: done,
            is_recurring: repeats,
            my_status: None,
        });
        fake
    }

    fn suggest(fake: &Fake, kind: AiToolKind, args: Value) -> Result<AiChange> {
        changes::propose(fake, &ENV, kind, &args)
    }

    #[test]
    fn done_and_undone_ask_and_are_taken_back() {
        let fake = with_task("t1", "home", false, false);
        let change = suggest(&fake, AiToolKind::MarkTask, json!({ "task_id": "t1", "done": true })).unwrap();
        assert!(matches!(&change, AiChange::TaskDone { done: true, title, zone: None, .. } if title == "Pay rent"));
        assert_eq!(changes::risk(&change), AiRisk::Change);
        assert!(!automatic(&change, changes::risk(&change)), "a task's title can come from an invitation");
        let applied = changes::apply(&fake, &fake, &change);
        assert!(applied.result.unwrap().can_undo);
        assert!(fake.entries.borrow()[0].is_done);
        let undo = applied.undo.unwrap();
        assert!(changes::may_retry(&undo));
        changes::undo(&fake, &undo).unwrap();
        assert!(!fake.entries.borrow()[0].is_done);
        assert_eq!(
            suggest(&fake, AiToolKind::MarkTask, json!({ "task_id": "t1", "done": false })).unwrap_err().to_string(),
            "that task is not done"
        );
    }

    #[test]
    fn a_new_due_date_patches_only_the_due_time_and_never_on_its_own() {
        let fake = with_task("t1", "home", false, false);
        let change =
            suggest(&fake, AiToolKind::ChangeTaskDue, json!({ "task_id": "t1", "due": "2026-11-20" })).unwrap();
        let AiChange::TaskDue { before, due, all_day, .. } = &change else { panic!() };
        assert_eq!((before.as_str(), due.as_str(), *all_day), ("2026-11-16T10:00:00", "2026-11-20T00:00:00", true));
        assert!(!automatic(&change, changes::risk(&change)));
        let applied = changes::apply(&fake, &fake, &change);
        applied.result.unwrap();
        assert_eq!(fake.dues.borrow()["t1"], ("2026-11-20T00:00:00".to_string(), true));
        let undo = applied.undo.unwrap();
        assert!(matches!(&undo, Undo::TaskDue { field, .. } if field == "due"), "the Undo writes the same property");
        changes::undo(&fake, &undo).unwrap();
        assert_eq!(fake.dues.borrow()["t1"], ("2026-11-16T10:00:00".to_string(), false));
        // Changed elsewhere between the card and the tap: nothing is written.
        fake.dues.borrow_mut().insert("t1".into(), ("2026-12-01T09:00:00".into(), false));
        assert_eq!(changes::apply(&fake, &fake, &change).result.unwrap_err().to_string(), CHANGED);
        assert_eq!(fake.dues.borrow()["t1"].0, "2026-12-01T09:00:00");
        assert!(suggest(&fake, AiToolKind::ChangeTaskDue, json!({ "task_id": "t1", "due": "soon" })).is_err());
        let cleared = suggest(&fake, AiToolKind::ChangeTaskDue, json!({ "task_id": "t1", "due": "" })).unwrap();
        assert!(matches!(cleared, AiChange::TaskDue { ref due, .. } if due.is_empty()));
    }

    #[test]
    fn a_due_time_is_moved_into_the_tasks_own_zone() {
        let phone = Env { zone: "Europe/London", ..ENV };
        let fake = with_task("t1", "home", false, false);
        let change = changes::propose(
            &fake,
            &phone,
            AiToolKind::ChangeTaskDue,
            &json!({ "task_id": "t1", "due": "2026-11-20T09:00:00" }),
        )
        .unwrap();
        // The fake's task is in Istanbul (UTC+3): 09:00 in London is 12:00 there, and the card says the zone.
        let AiChange::TaskDue { due, zone, .. } = &change else { panic!() };
        assert_eq!((due.as_str(), zone.as_deref()), ("2026-11-20T12:00:00", Some("Europe/Istanbul")));
        // A date without a time of day is not moved.
        let day = changes::propose(
            &fake,
            &phone,
            AiToolKind::ChangeTaskDue,
            &json!({ "task_id": "t1", "due": "2026-11-21" }),
        )
        .unwrap();
        assert!(matches!(day, AiChange::TaskDue { ref due, .. } if due == "2026-11-21T00:00:00"));
        // 01:30 on the last Sunday of March does not exist in London: said so plainly.
        let gap = changes::propose(
            &fake,
            &phone,
            AiToolKind::ChangeTaskDue,
            &json!({ "task_id": "t1", "due": "2027-03-28T01:30:00" }),
        );
        assert_eq!(gap.unwrap_err().to_string(), NO_SUCH_TIME);
    }

    #[test]
    fn a_delete_whose_outcome_is_not_known_keeps_the_copy_and_the_undo_finds_it() {
        let fake = with_task("t1", "home", false, false);
        let change = suggest(&fake, AiToolKind::DeleteTask, json!({ "task_id": "t1" })).unwrap();
        fake.fail_write.set(true);
        let applied = changes::apply(&fake, &fake, &change);
        assert!(applied.result.is_err());
        let undo = applied.undo.expect("the copy is kept");
        fake.fail_write.set(false);
        changes::undo(&fake, &undo).unwrap();
        assert_eq!(fake.entries.borrow().len(), 1);
    }

    #[test]
    fn deleting_asks_on_its_own_card_and_undo_makes_the_task_again_from_the_servers_copy() {
        let fake = with_task("t1", "home", true, false);
        let change = suggest(&fake, AiToolKind::DeleteTask, json!({ "task_id": "t1" })).unwrap();
        assert!(matches!(&change, AiChange::DeleteTask { calendar_name, done: true, .. } if calendar_name == "Home"));
        assert_eq!(changes::risk(&change), AiRisk::Confirm);
        assert!(one_at_a_time(&change) && !automatic(&change, changes::risk(&change)));
        let applied = changes::apply(&fake, &fake, &change);
        applied.result.unwrap();
        assert!(fake.entries.borrow().is_empty());
        let undo = applied.undo.unwrap();
        // The Undo fails once (offline): it stays possible to try again.
        fake.fail_write.set(true);
        assert!(changes::undo(&fake, &undo).is_err() && changes::may_retry(&undo));
        fake.fail_write.set(false);
        changes::undo(&fake, &undo).unwrap();
        let back = fake.entries.borrow();
        assert!(back.len() == 1 && back[0].title == "Pay rent" && back[0].is_done, "made again, done as it was");
        assert!(matches!(fake.calls.borrow().last(), Some(Call::Recreate(raw)) if raw.contains("Pay rent")));
    }

    #[test]
    fn a_task_marked_done_after_the_card_is_not_deleted() {
        let fake = with_task("t1", "home", false, false);
        let change = suggest(&fake, AiToolKind::DeleteTask, json!({ "task_id": "t1" })).unwrap();
        fake.entries.borrow_mut()[0].is_done = true;
        assert_eq!(changes::apply(&fake, &fake, &change).result.unwrap_err().to_string(), CHANGED);
        assert_eq!(fake.entries.borrow().len(), 1);
    }

    #[test]
    fn only_own_single_tasks_the_user_may_change() {
        let event = Fake::new();
        event
            .entries
            .borrow_mut()
            .push(Occurrence { is_task: false, ..with_task("e1", "home", false, false).entries.borrow()[0].clone() });
        let said = |fake: &Fake, id: &str| {
            suggest(fake, AiToolKind::DeleteTask, json!({ "task_id": id })).unwrap_err().to_string()
        };
        assert_eq!(said(&event, "e1"), NOT_A_TASK);
        assert_eq!(said(&event, "nope"), NOT_A_TASK);
        assert_eq!(said(&with_task("t1", "home", false, true), "t1"), REPEATS);
        assert_eq!(said(&with_task("t1", "hol", false, false), "t1"), READ_ONLY);
        let off = Env { actions: AiActionMode::Off, ..ENV };
        let fake = with_task("t1", "home", false, false);
        assert!(changes::propose(&fake, &off, AiToolKind::DeleteTask, &json!({ "task_id": "t1" })).is_err());
        // Offline stays offline, not "not a task".
        fake.down.set(crate::assistant::tools::fake::Down::Offline);
        assert!(matches!(
            suggest(&fake, AiToolKind::DeleteTask, json!({ "task_id": "t1" })),
            Err(Error::Temporary { .. })
        ));
        assert_eq!(shown(&format!("A\nB {}", "x".repeat(400))).chars().count(), TITLE_CHARS);
        // Showing a shown title changes nothing, also when the cut ends on a space.
        let spaced = format!("{} tail", "y".repeat(TITLE_CHARS - 1));
        assert_eq!(shown(&shown(&spaced)), shown(&spaced));
        assert!(!shown(&spaced).ends_with(' '));
    }
}
