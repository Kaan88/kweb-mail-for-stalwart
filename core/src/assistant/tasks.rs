//! Changes of the chat to tasks that are already there: done or not done, a new due date, and
//! deleting one. Each is a card that shows exactly that change; only marking done or not done may
//! be automatic (it is in `changes::automatic`), a new due date always asks, and deleting is done
//! only by its own tap (never automatic, never in `ai_apply_all`), and its card says so.
//!
//! Only tasks of the signed-in account's own calendars that the user may change, and that do not
//! repeat (a repeating task is a later stage). Each apply reads the task again and refuses when it
//! is no longer what the card showed. No network code, no `Store` and no `Core` in this file.

use serde_json::Value;

use super::{
    changes::{parse_start, Applied, Undo, Writer, LOCAL_FORMAT},
    tools::{bool_arg, id_arg, text_arg, zone_of, Env, Look},
};
use crate::{
    model::{AiApplied, AiChange, AiRisk, AiToolKind, EventDetail},
    Error, Result,
};

const NOT_A_TASK: &str = "that entry is not a task; use an id from list_tasks";
const REPEATS: &str = "the assistant cannot change a repeating task yet";
const READ_ONLY: &str = "that task is in a calendar the user cannot change";
const CHANGED: &str = "the task changed since it was suggested";
const BAD_DUE: &str = "the argument 'due' must be a local date or date and time such as 2026-11-12T10:00:00, \
     or empty for no due date";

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

/// The task as it is now, if the assistant may change it.
fn task(look: &Look<'_>, id: &str) -> Result<EventDetail> {
    let detail = look.event(id, None).map_err(|_| Error::invalid(NOT_A_TASK))?;
    if !detail.input.is_task {
        return refuse(NOT_A_TASK);
    }
    if detail.input.repeat.is_some() || detail.has_complex_repeat {
        return refuse(REPEATS);
    }
    let own = look.calendars()?.iter().any(|c| c.id == detail.input.calendar_id && c.may_write);
    if !detail.may_write || !own {
        return refuse(READ_ONLY);
    }
    Ok(detail)
}

pub(super) fn propose(look: &Look<'_>, env: &Env<'_>, kind: AiToolKind, args: &Value) -> Result<AiChange> {
    let id = id_arg(args, "task_id")?;
    let detail = task(look, &id)?;
    let (title, due, all_day) = (detail.input.title.clone(), detail.input.start.clone(), detail.input.all_day);
    match kind {
        AiToolKind::MarkTask => {
            let done = bool_arg(args, "done")?.ok_or_else(|| Error::invalid("the argument 'done' is missing"))?;
            if detail.is_done == done {
                return refuse(if done { "that task is done already" } else { "that task is not done" });
            }
            Ok(AiChange::TaskDone { event_id: id, title, due, all_day, done })
        }
        AiToolKind::ChangeTaskDue => {
            zone_of(env.zone)?;
            let (new_due, new_all_day) = match text_arg(args, "due")?.map(str::trim) {
                None => return refuse("the argument 'due' is missing"),
                Some("") => (String::new(), false),
                Some(text) => match parse_start(text) {
                    Some((at, only_date)) => (at.format(LOCAL_FORMAT).to_string(), only_date),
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
            })
        }
        AiToolKind::DeleteTask => {
            let calendar_name = look
                .calendars()?
                .into_iter()
                .find(|c| c.id == detail.input.calendar_id)
                .map(|c| c.name)
                .unwrap_or_default();
            Ok(AiChange::DeleteTask { event_id: id, title, due, all_day, calendar_name })
        }
        _ => refuse("that tool suggests no change"),
    }
}

/// Reads the task again, checks that it is still what the card showed, acts once.
pub(super) fn apply(look: &Look<'_>, writer: &dyn Writer, change: &AiChange) -> Applied {
    match act(look, writer, change) {
        Ok(undo) => {
            Applied { result: Ok(AiApplied { can_undo: undo.is_some(), event_id: None, notice: String::new() }), undo }
        }
        Err(e) => Applied { result: Err(e), undo: None },
    }
}

fn act(look: &Look<'_>, writer: &dyn Writer, change: &AiChange) -> Result<Option<Undo>> {
    match change {
        AiChange::TaskDone { event_id, title, done, .. } => {
            let now = task(look, event_id)?;
            if &now.input.title != title {
                return refuse(CHANGED);
            }
            if now.is_done == *done {
                return Ok(None);
            }
            writer.set_task_done(event_id, *done)?;
            Ok(Some(Undo::TaskDone { id: event_id.clone(), done: !*done }))
        }
        AiChange::TaskDue { event_id, title, before, before_all_day, due, all_day } => {
            let now = task(look, event_id)?;
            if &now.input.title != title {
                return refuse(CHANGED);
            }
            let (from, to) = ((before.clone(), *before_all_day), (due.clone(), *all_day));
            if (now.input.start.as_str(), now.input.all_day) == (due.as_str(), *all_day) {
                return Ok(None);
            }
            writer.change_task_due(event_id, (&from.0, from.1), (&to.0, to.1))?;
            Ok(Some(Undo::TaskDue { id: event_id.clone(), from: to, to: from }))
        }
        AiChange::DeleteTask { event_id, title, due, all_day, .. } => {
            let now = task(look, event_id)?;
            if &now.input.title != title || (now.input.start.as_str(), now.input.all_day) != (due.as_str(), *all_day) {
                return refuse(CHANGED);
            }
            writer.delete_event(event_id)?;
            Ok(Some(Undo::Recreate { input: now.input, done: now.is_done }))
        }
        _ => refuse("that is no change of a task"),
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
    fn done_and_undone_are_applied_taken_back_and_may_be_automatic() {
        let fake = with_task("t1", "home", false, false);
        let change = suggest(&fake, AiToolKind::MarkTask, json!({ "task_id": "t1", "done": true })).unwrap();
        assert!(matches!(&change, AiChange::TaskDone { done: true, title, .. } if title == "Pay rent"));
        assert_eq!(changes::risk(&change), AiRisk::Change);
        assert!(automatic(&change, changes::risk(&change)), "marking a task is on the allow-list");
        let applied = changes::apply(&fake, &fake, &change);
        assert!(applied.result.unwrap().can_undo);
        assert!(fake.entries.borrow()[0].is_done);
        changes::undo(&fake, &applied.undo.unwrap()).unwrap();
        assert!(!fake.entries.borrow()[0].is_done);
        assert_eq!(
            suggest(&fake, AiToolKind::MarkTask, json!({ "task_id": "t1", "done": false })).unwrap_err().to_string(),
            "that task is not done"
        );
    }

    #[test]
    fn a_new_due_date_patches_only_the_due_time_and_is_never_automatic() {
        let fake = with_task("t1", "home", false, false);
        let change =
            suggest(&fake, AiToolKind::ChangeTaskDue, json!({ "task_id": "t1", "due": "2026-11-20" })).unwrap();
        let AiChange::TaskDue { before, due, all_day, .. } = &change else { panic!() };
        assert_eq!((before.as_str(), due.as_str(), *all_day), ("2026-11-16T10:00:00", "2026-11-20T00:00:00", true));
        assert!(!automatic(&change, changes::risk(&change)));
        let applied = changes::apply(&fake, &fake, &change);
        applied.result.unwrap();
        assert_eq!(fake.dues.borrow()["t1"], ("2026-11-20T00:00:00".to_string(), true));
        changes::undo(&fake, &applied.undo.unwrap()).unwrap();
        assert_eq!(fake.dues.borrow()["t1"], ("2026-11-16T10:00:00".to_string(), false));
        // Changed elsewhere between the card and the tap: nothing is written.
        fake.dues.borrow_mut().insert("t1".into(), ("2026-12-01T09:00:00".into(), false));
        let calls = fake.calls.borrow().len();
        assert_eq!(changes::apply(&fake, &fake, &change).result.unwrap_err().to_string(), CHANGED);
        assert_eq!(fake.calls.borrow().len(), calls + 1, "the writer refused as of the state it read");
        assert!(suggest(&fake, AiToolKind::ChangeTaskDue, json!({ "task_id": "t1", "due": "soon" })).is_err());
        let cleared = suggest(&fake, AiToolKind::ChangeTaskDue, json!({ "task_id": "t1", "due": "" })).unwrap();
        assert!(matches!(cleared, AiChange::TaskDue { ref due, .. } if due.is_empty()));
    }

    #[test]
    fn deleting_asks_on_its_own_card_and_undo_makes_the_task_again() {
        let fake = with_task("t1", "home", true, false);
        let change = suggest(&fake, AiToolKind::DeleteTask, json!({ "task_id": "t1" })).unwrap();
        assert!(matches!(&change, AiChange::DeleteTask { calendar_name, .. } if calendar_name == "Home"));
        assert_eq!(changes::risk(&change), AiRisk::Confirm);
        assert!(one_at_a_time(&change) && !automatic(&change, changes::risk(&change)));
        let applied = changes::apply(&fake, &fake, &change);
        applied.result.unwrap();
        assert!(matches!(fake.calls.borrow().last(), Some(Call::DeleteEvent(id)) if id == "t1"));
        changes::undo(&fake, &applied.undo.unwrap()).unwrap();
        let calls = fake.calls.borrow();
        let n = calls.len();
        assert!(matches!(&calls[n - 2], Call::SaveEvent(input) if input.title == "Pay rent" && input.is_task));
        assert!(matches!(&calls[n - 1], Call::TaskDone(id, true) if id == "ev-new"), "done again, as it was");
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
    }
}
