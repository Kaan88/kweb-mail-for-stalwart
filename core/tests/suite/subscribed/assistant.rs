//! The assistant and a calendar that is filled from a subscription: it is never offered a change there, and a card made
//! before the calendar turned read-only is refused by the core on the tap.

use super::*;

const LINE: &str = "This calendar is filled from a subscription, so it can only be read here.";

fn rig() -> Rig {
    let rig = ready();
    rig.server.subscribe_calendars(&[]);
    rig.server.add_calendar("feed", "Holidays", true, true);
    rig.core.calendars().unwrap();
    rig
}

fn in_feed(mut entry: Value) -> Value {
    entry["calendarIds"] = json!({ "feed": true });
    entry
}

fn an_event() -> Value {
    json!({"@type": "Event", "title": "Concert", "start": "2026-11-20T10:00:00", "timeZone": ZONE, "duration": "PT1H"})
}

#[test]
fn a_card_made_before_the_calendar_turned_read_only_changes_nothing() {
    let rig = rig();
    let (event, task) = (rig.server.add_event(in_feed(an_event())), rig.server.add_event(in_feed(a_task("Pay rent"))));
    let cards: Vec<String> = [
        (
            "add_event",
            json!({"title": "Call", "start": "2026-11-20T10:00:00", "duration_minutes": 30, "calendar_id": "feed"}),
        ),
        ("change_event", json!({"event_id": event, "title": "Mine"})),
        ("delete_event", json!({"event_id": event})),
        ("mark_task", json!({"task_id": task, "done": true})),
        ("change_task_due", json!({"task_id": task, "due": "2026-11-25T09:00:00"})),
        ("delete_task", json!({"task_id": task})),
    ]
    .into_iter()
    .map(|(name, args)| {
        let turn = one_tool(&rig, name, args);
        assert_eq!(turn.proposals.len(), 1, "{name}: {}", result_of(&rig, "c1"));
        turn.proposals[0].id.clone()
    })
    .collect();
    let before = rig.server.events();

    rig.server.subscribe_calendars(&["feed"]);
    rig.core.calendars().unwrap();
    for card in cards {
        let said = refused(rig.core.ai_apply(card.clone()));
        assert!(said == LINE || said.contains("cannot"), "{card}: {said}");
    }
    assert_eq!(rig.server.events(), before);
    assert_eq!(rig.server.request_count("CalendarEvent/set"), 0);
}

#[test]
fn no_change_is_suggested_in_a_subscribed_calendar_and_a_new_entry_goes_elsewhere() {
    let rig = rig();
    let (event, task) = (rig.server.add_event(in_feed(an_event())), rig.server.add_event(in_feed(a_task("Pay rent"))));
    // The default calendar itself, too: a new entry then goes to the one that can be written.
    rig.server.subscribe_calendars(&["feed", "cal1"]);
    rig.server.add_calendar("work", "Work", true, true);
    rig.core.calendars().unwrap();
    for (name, args) in [
        ("change_event", json!({"event_id": event, "title": "Mine"})),
        ("delete_event", json!({"event_id": event})),
        ("mark_task", json!({"task_id": task, "done": true})),
        ("change_task_due", json!({"task_id": task, "due": "2026-11-25T09:00:00"})),
        ("delete_task", json!({"task_id": task})),
    ] {
        assert!(one_tool(&rig, name, args).proposals.is_empty(), "{name}");
        assert!(result_of(&rig, "c1").contains("cannot"), "{name}: {}", result_of(&rig, "c1"));
    }
    let new = json!({"title": "Call", "start": "2026-11-20T10:00:00", "duration_minutes": 30});
    let turn = one_tool(&rig, "add_event", new);
    match &turn.proposals[0].change {
        AiChange::AddEvent { input, .. } => assert_eq!(input.calendar_id, "work"),
        other => panic!("{other:?}"),
    }
}
