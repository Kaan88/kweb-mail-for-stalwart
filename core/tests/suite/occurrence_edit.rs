//! Changing one occurrence of a repeating event from the calendar's editor, against the mock server, through the
//! `Core` object the way the app uses it.
//!
//! The mock refuses a patch into a map the event does not have and applies the others by path, as Stalwart 1.1.0 and
//! 1.3.2 do. What the patches look like exactly is tested beside `occurrence_patch` (`core/src/jmap/chat_events.rs`).

use std::sync::Arc;

use crate::support::{MockServer, USERNAME};
use kweb_core::{
    ffi::Core,
    model::{EventDetail, EventInput, Occurrence},
    secrets::MemorySecrets,
    Error, Result,
};
use serde_json::{json, Value};
use tokio::runtime::Runtime;

/// The phone's zone in these tests; the series are in others.
const PHONE: &str = "Europe/Istanbul";
/// The second and third Tuesday of the series [`weekly`]: the clocks in Berlin go back on 25 October 2026.
const SUMMER: &str = "2026-10-20T10:00:00";
const WINTER: &str = "2026-10-27T10:00:00";

struct Rig {
    // Field order is drop order: the core goes first, the mock and its runtime last.
    core: Arc<Core>,
    server: MockServer,
    _rt: Runtime,
    _dir: tempfile::TempDir,
}

impl Rig {
    fn new() -> Rig {
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
        let server = rt.block_on(MockServer::start());
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("cache.db").to_string_lossy().into_owned();
        let core = Core::new(db_path, Arc::new(MemorySecrets::default())).unwrap();
        let url = core.begin_sign_in_with_redirect(server.url(), "ovh.kweb.mail:/oauth/callback".into()).unwrap();
        core.complete_sign_in(server.authorize(&url).unwrap()).unwrap();
        Rig { core, server, _rt: rt, _dir: dir }
    }

    fn open(&self, id: &str, rid: &str) -> EventInput {
        self.core.event(id.into(), Some(rid.into())).expect("the occurrence").input
    }

    /// The form's whole way: opened, changed, the guests asked for, and saved telling exactly those.
    fn edit(&self, id: &str, rid: &str, change: impl FnOnce(&mut EventInput)) -> Vec<String> {
        let before = self.open(id, rid);
        let mut after = before.clone();
        change(&mut after);
        let guests = self.guests(id, rid, &before, &after).expect("the guests");
        self.save(id, rid, &before, &after, &guests).expect("a save");
        guests
    }

    fn guests(&self, id: &str, rid: &str, before: &EventInput, after: &EventInput) -> Result<Vec<String>> {
        let guests = self.core.occurrence_update_guests(id.into(), rid.into(), before.clone(), after.clone())?;
        Ok(guests.into_iter().map(|g| g.address).collect())
    }

    fn save(&self, id: &str, rid: &str, before: &EventInput, after: &EventInput, told: &[String]) -> Result<()> {
        self.core.save_occurrence(id.into(), rid.into(), before.clone(), after.clone(), told.to_vec())
    }

    fn overrides(&self, id: &str) -> Value {
        self.server.event(id).unwrap()["recurrenceOverrides"].clone()
    }

    /// The agenda of October and November 2026, as `recurrence id title seconds since the series' own time`.
    fn agenda(&self) -> Vec<Occurrence> {
        let (from, to) = (1_790_812_800, 1_796_083_200);
        self.core.agenda(from, to, PHONE.into()).expect("an agenda").entries
    }

    fn shown(&self, rid: &str) -> Option<Occurrence> {
        self.agenda().into_iter().find(|o| o.recurrence_id.as_deref() == Some(rid))
    }
}

/// Tuesdays at 10:00 in Berlin, from 13 October 2026.
fn weekly() -> Value {
    json!({"@type": "Event", "title": "Series", "start": "2026-10-13T10:00:00", "timeZone": "Europe/Berlin",
        "duration": "PT1H", "description": "Agenda", "locations": {"l1": {"@type": "Location", "name": "Room 1"}},
        "recurrenceRule": {"@type": "RecurrenceRule", "frequency": "weekly", "count": 6}})
}

fn person(name: &str, address: &str, roles: Value) -> Value {
    json!({"@type": "Participant", "name": name, "roles": roles, "participationStatus": "needs-action",
        "sendTo": {"imip": format!("mailto:{address}")}})
}

/// [`weekly`] with the user as organiser and one guest.
fn meeting() -> Value {
    let mut event = weekly();
    event["participants"] = json!({
        "m": person("Alice", USERNAME, json!({"attendee": true, "owner": true})),
        "g": person("Guest", "guest@example.org", json!({"attendee": true})),
    });
    event
}

fn refused(result: Result<impl std::fmt::Debug>) -> String {
    match result {
        Err(Error::Invalid { msg }) => msg,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

#[test]
fn only_what_the_user_changed_is_written_and_the_series_stays() {
    let rig = Rig::new();
    let id = rig.server.add_event(weekly());
    let series = rig.server.event(&id).unwrap();
    rig.edit(&id, SUMMER, |i| i.title = " Only this one ".into());
    assert_eq!(rig.overrides(&id), json!({SUMMER: {"title": "Only this one"}}));
    let mut now = rig.server.event(&id).unwrap();
    now.as_object_mut().unwrap().remove("recurrenceOverrides");
    assert_eq!(now, series, "nothing of the series changed");
    assert_eq!(rig.shown(SUMMER).unwrap().title, "Only this one");
    assert_eq!(rig.shown(WINTER).unwrap().title, "Series");

    // A second change opens with the first, and adds to it.
    let form = rig.open(&id, SUMMER);
    assert_eq!((form.title.as_str(), form.location.as_str()), ("Only this one", "Room 1"));
    rig.edit(&id, SUMMER, |i| {
        i.location = "Room 2".into();
        i.duration_secs = 5400;
        i.description = "Bring the plan".into();
    });
    assert_eq!(
        rig.overrides(&id),
        json!({SUMMER: {"title": "Only this one", "duration": "PT1H30M", "description": "Bring the plan",
            "locations": {"l1": {"@type": "Location", "name": "Room 2"}}}})
    );
    // Another occurrence is another entry.
    rig.edit(&id, WINTER, |i| i.title = "The other".into());
    assert_eq!(rig.overrides(&id)[WINTER], json!({"title": "The other"}));
    assert_eq!(rig.overrides(&id)[SUMMER]["title"], "Only this one");
    // Nobody is invited, so nobody is told.
    assert!(rig.server.scheduled_events().is_empty());
}

#[test]
fn a_save_that_changes_nothing_writes_nothing() {
    let rig = Rig::new();
    let id = rig.server.add_event(weekly());
    let before = rig.server.event(&id).unwrap();
    rig.edit(&id, SUMMER, |i| i.title = "Series ".into());
    assert_eq!(rig.server.event(&id).unwrap(), before);
    // A save whose answer was lost and that is made again finds its own change and is done.
    let opened = rig.open(&id, SUMMER);
    let after = EventInput { title: "Once".into(), ..opened.clone() };
    rig.save(&id, SUMMER, &opened, &after, &[]).unwrap();
    rig.save(&id, SUMMER, &opened, &after, &[]).unwrap();
    assert_eq!(rig.overrides(&id), json!({SUMMER: {"title": "Once"}}));
}

#[test]
fn a_field_set_back_to_the_series_value_takes_its_override_out() {
    let rig = Rig::new();
    let mut event = weekly();
    event["title"] = json!("Series ");
    let id = rig.server.add_event(event);
    rig.edit(&id, SUMMER, |i| {
        i.title = "Mine".into();
        i.start = "2026-10-21T15:00:00".into();
        i.duration_secs = 1800;
        i.location = "Elsewhere".into();
        i.description = String::new();
    });
    assert_eq!(rig.overrides(&id)[SUMMER].as_object().unwrap().len(), 5);
    assert_eq!(rig.open(&id, SUMMER).description, "", "the occurrence has no description of its own");
    rig.edit(&id, SUMMER, |i| i.start = SUMMER.into());
    assert!(rig.overrides(&id)[SUMMER].get("start").is_none());
    assert_eq!(rig.overrides(&id)[SUMMER]["title"], "Mine");
    // The form gives the title trimmed: that is the series' own all the same.
    rig.edit(&id, SUMMER, |i| {
        i.title = "Series".into();
        i.duration_secs = 3600;
        i.location = "Room 1".into();
        i.description = "Agenda".into();
    });
    assert_eq!(rig.overrides(&id), Value::Null, "no trace is left");
}

#[test]
fn a_moved_occurrence_keeps_its_id_and_can_be_edited_moved_again_and_deleted() {
    let rig = Rig::new();
    let id = rig.server.add_event(weekly());
    rig.edit(&id, SUMMER, |i| i.start = "2026-10-22T09:30:00".into());
    let moved = rig.shown(SUMMER).expect("under its own id");
    assert_eq!(moved.starts_at, 1_792_654_200, "Thursday 09:30 in Berlin, summer time");
    assert_eq!(rig.open(&id, SUMMER).start, "2026-10-22T09:30:00");
    rig.edit(&id, SUMMER, |i| i.title = "Moved".into());
    // Past the change of the clocks: the occurrence is in winter time now.
    rig.edit(&id, SUMMER, |i| i.start = "2026-10-26T09:30:00".into());
    assert_eq!(rig.overrides(&id), json!({SUMMER: {"title": "Moved", "start": "2026-10-26T09:30:00"}}));
    assert_eq!(rig.shown(SUMMER).unwrap().starts_at, 1_793_003_400);
    assert_eq!(rig.agenda().len(), 6);
    rig.core.delete_event(id.clone(), Some(SUMMER.into())).unwrap();
    assert!(rig.shown(SUMMER).is_none());
    assert_eq!(rig.agenda().len(), 5);
}

#[test]
fn the_id_is_in_the_zone_of_the_series_on_both_sides_of_a_clock_change() {
    let rig = Rig::new();
    let id = rig.server.add_event(weekly());
    for (rid, start) in [(SUMMER, 1_792_483_200), (WINTER, 1_793_091_600)] {
        let shown = rig.shown(rid).expect("the id is Berlin time, whatever the phone's zone");
        assert_eq!(shown.starts_at, start);
        let form = rig.open(&id, rid);
        assert_eq!((form.start.as_str(), form.time_zone.as_deref()), (rid, Some("Europe/Berlin")));
        rig.edit(&id, rid, |i| i.start = i.start.replace("T10", "T12"));
        assert_eq!(rig.shown(rid).unwrap().starts_at, start + 7200, "two hours later on the clock in Berlin");
    }
    assert_eq!(
        rig.overrides(&id),
        json!({SUMMER: {"start": "2026-10-20T12:00:00"}, WINTER: {"start": "2026-10-27T12:00:00"}})
    );
}

#[test]
fn an_all_day_series_moves_and_lengthens_one_occurrence() {
    let rig = Rig::new();
    let id = rig.server.add_event(json!({"@type": "Event", "title": "Watch", "start": "2026-10-13T00:00:00",
        "timeZone": null, "showWithoutTime": true, "duration": "P1D",
        "recurrenceRule": {"@type": "RecurrenceRule", "frequency": "weekly", "count": 4}}));
    let rid = "2026-10-20T00:00:00";
    rig.edit(&id, rid, |i| {
        i.start = "2026-10-21T00:00:00".into();
        i.duration_secs = 2 * 86_400;
    });
    assert_eq!(rig.overrides(&id), json!({rid: {"start": "2026-10-21T00:00:00", "duration": "P2D"}}));
    let shown = rig.shown(rid).unwrap();
    assert!(shown.all_day);
    assert_eq!(shown.ends_at - shown.starts_at, 2 * 86_400);
    // Whole days only, as for every all-day entry.
    let before = rig.open(&id, rid);
    let half = EventInput { duration_secs: 5000, ..before.clone() };
    assert!(refused(rig.save(&id, rid, &before, &half, &[])).contains("whole days"));
    rig.edit(&id, rid, |i| {
        i.start = rid.into();
        i.duration_secs = 86_400;
    });
    assert_eq!(rig.overrides(&id), Value::Null);
}

#[test]
fn an_occurrence_changed_moved_or_removed_in_the_meantime_is_refused() {
    let entry = |value: Value| json!({ "recurrenceOverrides": { SUMMER: value } });
    let elsewhere = [
        entry(json!({"title": "Someone else"})),
        entry(json!({"start": "2026-10-21T10:00:00"})),
        entry(json!({"description": "Other"})),
        entry(json!({"locations/l1/name": "Room 9"})),
        entry(json!({"timeZone": "Europe/London"})),
        entry(json!({"excluded": true})),
        json!({"recurrenceRule": {"@type": "RecurrenceRule", "frequency": "weekly", "count": 1}}),
        json!({"start": "2026-10-13T11:00:00"}),
        json!({"title": "The series renamed"}),
    ];
    for change in elsewhere {
        let rig = Rig::new();
        let id = rig.server.add_event(weekly());
        let before = rig.open(&id, SUMMER);
        let after = EventInput { duration_secs: 7200, ..before.clone() };
        rig.server.patch_event(&id, change.clone());
        let there = rig.server.event(&id).unwrap();
        for result in
            [rig.guests(&id, SUMMER, &before, &after).map(|_| ()), rig.save(&id, SUMMER, &before, &after, &[])]
        {
            assert!(refused(result).contains("in the meantime"), "{change}");
        }
        assert_eq!(rig.server.event(&id).unwrap(), there, "nothing is written: {change}");
    }
}

#[test]
fn a_change_between_the_read_and_the_write_is_seen() {
    let rig = Rig::new();
    let id = rig.server.add_event(weekly());
    let before = rig.open(&id, SUMMER);
    let after = EventInput { title: "Mine".into(), ..before.clone() };
    // The same occurrence: refused.
    rig.server.change_event_after_next_get(&id, "recurrenceOverrides", json!({SUMMER: {"title": "Theirs"}}));
    assert!(refused(rig.save(&id, SUMMER, &before, &after, &[])).contains("in the meantime"));
    assert_eq!(rig.overrides(&id), json!({SUMMER: {"title": "Theirs"}}));
    // Another one: kept, and this one is written beside it.
    let rig = Rig::new();
    let id = rig.server.add_event(weekly());
    rig.server.change_event_after_next_get(&id, "recurrenceOverrides", json!({WINTER: {"title": "Theirs"}}));
    rig.save(&id, SUMMER, &before, &after, &[]).unwrap();
    assert_eq!(rig.overrides(&id), json!({SUMMER: {"title": "Mine"}, WINTER: {"title": "Theirs"}}));
}

#[test]
fn what_the_app_does_not_know_is_kept() {
    let rig = Rig::new();
    let mut event = weekly();
    event["example.org:note"] = json!({"a": 1});
    event["locations"]["l2"] = json!({"@type": "Location", "name": "Hall"});
    event["recurrenceOverrides"] = json!({
        SUMMER: {"title": "Earlier", "keywords": {"x": true}, "example.org:own": [1, 2], "alerts/a1/trigger/offset": "-PT5M",
            "locations/l1/name": "Room 7", "locations/l1/coordinates": "geo:52,13"},
        WINTER: {"excluded": true},
        "2026-11-05T09:00:00": {"title": "Added by hand"},
    });
    let id = rig.server.add_event(event.clone());
    rig.edit(&id, SUMMER, |i| i.title = "Now".into());
    event["recurrenceOverrides"][SUMMER]["title"] = json!("Now");
    let now = rig.server.event(&id).unwrap();
    assert_eq!(now["recurrenceOverrides"], event["recurrenceOverrides"]);
    assert_eq!(now["example.org:note"], event["example.org:note"]);
    // Another place: only the first is renamed, and it keeps its coordinates.
    rig.edit(&id, SUMMER, |i| i.location = "Room 8".into());
    assert_eq!(
        rig.overrides(&id)[SUMMER],
        json!({"title": "Now", "keywords": {"x": true}, "example.org:own": [1, 2], "alerts/a1/trigger/offset": "-PT5M",
            "locations": {"l1": {"@type": "Location", "name": "Room 8", "coordinates": "geo:52,13"},
                "l2": {"@type": "Location", "name": "Hall"}}})
    );
    // Back to the title of the series: only that goes. An occurrence added by hand is one too.
    rig.edit(&id, SUMMER, |i| i.title = "Series".into());
    assert!(rig.overrides(&id)[SUMMER].get("title").is_none());
    assert_eq!(rig.overrides(&id)[SUMMER]["keywords"], json!({"x": true}));
    rig.edit(&id, "2026-11-05T09:00:00", |i| i.title = "Changed too".into());
    assert_eq!(rig.overrides(&id)["2026-11-05T09:00:00"], json!({"title": "Changed too"}));
    assert_eq!(rig.overrides(&id)[WINTER], json!({"excluded": true}));
}

#[test]
fn the_guests_are_told_only_after_the_question_named_them() {
    let rig = Rig::new();
    let id = rig.server.add_event(meeting());
    let before = rig.open(&id, SUMMER);
    let after = EventInput { start: "2026-10-20T11:00:00".into(), ..before.clone() };
    let asked = rig.guests(&id, SUMMER, &before, &after).unwrap();
    assert_eq!(asked, ["guest@example.org"]);
    // Without the list, or with another one, nothing is written.
    for told in
        [vec![], vec!["other@example.org".to_string()], [asked.clone(), vec!["other@example.org".into()]].concat()]
    {
        assert!(refused(rig.save(&id, SUMMER, &before, &after, &told)).contains("guests"));
    }
    assert_eq!(rig.overrides(&id), Value::Null);
    assert!(rig.server.scheduled_events().is_empty());
    rig.save(&id, SUMMER, &before, &after, &[" Guest@Example.org ".into()]).unwrap();
    assert_eq!(rig.overrides(&id), json!({SUMMER: {"start": "2026-10-20T11:00:00"}}));
    assert_eq!(rig.server.scheduled_events(), std::slice::from_ref(&id));
    // Nothing they would see: no question, nothing sent.
    let now = rig.open(&id, SUMMER);
    assert!(rig.guests(&id, SUMMER, &now, &now).unwrap().is_empty());
    rig.save(&id, SUMMER, &now, &now, &[]).unwrap();
    assert_eq!(rig.server.scheduled_events().len(), 1);
}

#[test]
fn an_occurrence_of_a_meeting_set_back_is_never_taken_from_the_guests() {
    // Stalwart tells the guests of an override that is gone with a cancellation.
    let rig = Rig::new();
    let id = rig.server.add_event(meeting());
    rig.edit(&id, SUMMER, |i| i.title = "Changed".into());
    let told = rig.edit(&id, SUMMER, |i| i.title = "Series".into());
    assert_eq!(told, ["guest@example.org"]);
    assert_eq!(rig.overrides(&id), json!({SUMMER: {"start": SUMMER}}), "it stays, with the series' own values");
    assert_eq!(rig.shown(SUMMER).unwrap().title, "Series");
    // From there it is changed again and deleted like any other.
    rig.edit(&id, SUMMER, |i| i.title = "Again".into());
    assert_eq!(rig.open(&id, SUMMER).title, "Again");
    rig.core.delete_event(id.clone(), Some(SUMMER.into())).unwrap();
    assert!(rig.shown(SUMMER).is_none());
}

#[test]
fn a_guest_added_after_the_question_stops_the_save() {
    let rig = Rig::new();
    let id = rig.server.add_event(meeting());
    let before = rig.open(&id, SUMMER);
    let after = EventInput { title: "Changed".into(), ..before.clone() };
    let asked = rig.guests(&id, SUMMER, &before, &after).unwrap();
    let mut people = meeting()["participants"].clone();
    people["n"] = person("New", "new@example.org", json!({"attendee": true}));
    rig.server.change_event_after_next_get(&id, "participants", people);
    assert!(refused(rig.save(&id, SUMMER, &before, &after, &asked)).contains("guests"));
    assert_eq!(rig.overrides(&id), Value::Null);
    assert!(rig.server.scheduled_events().is_empty());
    let asked = rig.guests(&id, SUMMER, &before, &after).unwrap();
    assert_eq!(asked, ["guest@example.org", "new@example.org"]);
    rig.save(&id, SUMMER, &before, &after, &asked).unwrap();
    assert_eq!(rig.server.scheduled_events(), [id]);
}

#[test]
fn the_guests_named_are_those_of_this_occurrence() {
    let rig = Rig::new();
    let mut event = meeting();
    let extra = person("Extra", "extra@example.org", json!({"attendee": true}));
    event["recurrenceOverrides"] = json!({
        SUMMER: {"participants/x": extra.clone()},
        WINTER: {"participants/g": null},
        "2026-11-03T10:00:00": {"participants": {"x": extra}},
    });
    let id = rig.server.add_event(event);
    assert_eq!(rig.edit(&id, SUMMER, |i| i.title = "A".into()), ["extra@example.org", "guest@example.org"]);
    assert!(rig.edit(&id, WINTER, |i| i.title = "B".into()).is_empty(), "the only guest is not on this one");
    assert_eq!(rig.edit(&id, "2026-11-03T10:00:00", |i| i.title = "C".into()), ["extra@example.org"]);
    assert_eq!(rig.edit(&id, "2026-11-10T10:00:00", |i| i.title = "D".into()), ["guest@example.org"]);
    assert_eq!(rig.server.scheduled_events().len(), 3);
}

#[test]
fn an_invitation_is_never_changed() {
    let rig = Rig::new();
    let mut event = meeting();
    event["participants"]["m"]["roles"] = json!({"attendee": true});
    event["participants"]["g"]["roles"] = json!({"attendee": true, "owner": true});
    let id = rig.server.add_event(event.clone());
    let before = rig.open(&id, SUMMER);
    let after = EventInput { title: "Mine".into(), ..before.clone() };
    assert!(refused(rig.guests(&id, SUMMER, &before, &after)).contains("organises"));
    for told in [vec![], vec!["guest@example.org".to_string()]] {
        assert!(refused(rig.save(&id, SUMMER, &before, &after, &told)).contains("organises"));
    }
    assert_eq!(rig.overrides(&id), Value::Null);
    assert!(rig.server.scheduled_events().is_empty());
}

#[test]
fn not_knowing_who_the_user_is_stops_a_meeting_only() {
    let rig = Rig::new();
    let (with, without) = (rig.server.add_event(meeting()), rig.server.add_event(weekly()));
    let before = rig.open(&with, SUMMER);
    let after = EventInput { title: "Mine".into(), ..before.clone() };
    rig.server.set_calendar_identities_fail(true);
    assert!(rig.guests(&with, SUMMER, &before, &after).is_err());
    assert!(rig.save(&with, SUMMER, &before, &after, &["guest@example.org".into()]).is_err());
    assert_eq!(rig.overrides(&with), Value::Null);
    rig.edit(&without, SUMMER, |i| i.title = "Mine".into());
    assert_eq!(rig.overrides(&without), json!({SUMMER: {"title": "Mine"}}));
}

#[test]
fn what_belongs_to_the_series_is_refused() {
    let rig = Rig::new();
    let id = rig.server.add_event(weekly());
    let before = rig.open(&id, SUMMER);
    let changes: [fn(&mut EventInput); 5] = [
        |i| i.calendar_id = "cal2".into(),
        |i| i.repeat = None,
        |i| i.alert_minutes = vec![10],
        |i| i.time_zone = Some("Europe/London".into()),
        |i| i.all_day = true,
    ];
    for change in changes {
        let mut after = EventInput { title: "Mine".into(), ..before.clone() };
        change(&mut after);
        assert!(refused(rig.save(&id, SUMMER, &before, &after, &[])).contains("whole series"));
    }
    let blank = EventInput { title: " ".into(), ..before.clone() };
    assert!(refused(rig.save(&id, SUMMER, &before, &blank, &[])).contains("title"));
    assert_eq!(rig.overrides(&id), Value::Null);
    // The form does not send a repeat rule it only shows; that is the same on both sides.
    let shown = EventInput { repeat: None, ..before };
    rig.save(&id, SUMMER, &shown, &EventInput { title: "Mine".into(), ..shown.clone() }, &[]).unwrap();

    // A task, an event that does not repeat, and an id the series does not have.
    let task = rig.server.add_event(json!({"@type": "Task", "title": "Chore", "start": "2026-10-13T10:00:00",
        "due": "2026-10-13T10:00:00", "timeZone": "Europe/Berlin",
        "recurrenceRule": {"@type": "RecurrenceRule", "frequency": "weekly", "count": 6}}));
    let form = rig.open(&task, SUMMER);
    let after = EventInput { title: "Mine".into(), ..form.clone() };
    assert!(refused(rig.save(&task, SUMMER, &form, &after, &[])).contains("task"));
    let mut single = weekly();
    single.as_object_mut().unwrap().remove("recurrenceRule");
    let single = rig.server.add_event(single);
    for (id, rid) in [(&single, "2026-10-13T10:00:00"), (&id, "2026-10-21T10:00:00"), (&id, "nonsense")] {
        let after = EventInput { title: "Other".into(), ..shown.clone() };
        assert!(refused(rig.save(id, rid, &shown, &after, &[])).contains("in the meantime"));
    }
}

#[test]
fn a_calendar_the_user_may_not_write_refuses() {
    let rig = Rig::new();
    rig.server.add_calendar("ro", "Read only", true, false);
    let mut event = weekly();
    event["calendarIds"] = json!({"ro": true});
    let id = rig.server.add_event(event);
    let before = rig.open(&id, SUMMER);
    let after = EventInput { title: "Mine".into(), ..before.clone() };
    assert!(refused(rig.save(&id, SUMMER, &before, &after, &[])).contains("cannot change the calendar"));
}

/// What a calendar app writes over CalDAV and Stalwart then gives over JMAP: one occurrence in another zone, all-day,
/// or without the text the series has.
#[test]
fn an_occurrence_with_its_own_zone_day_or_no_text_is_shown_and_edited_as_it_is() {
    let rig = Rig::new();
    let mut event = weekly();
    event["recurrenceOverrides"] = json!({
        SUMMER: {"start": "2026-10-20T16:00:00", "timeZone": "America/New_York", "description": null, "locations": null},
        WINTER: {"start": "2026-10-28T00:00:00", "timeZone": null, "showWithoutTime": true, "duration": "P1D"},
    });
    let id = rig.server.add_event(event);
    assert_eq!(rig.shown(SUMMER).unwrap().starts_at, 1_792_526_400, "16:00 in New York");
    let form = rig.open(&id, SUMMER);
    assert_eq!(
        (form.start.as_str(), form.time_zone.as_deref(), form.description.as_str(), form.location.as_str()),
        ("2026-10-20T16:00:00", Some("America/New_York"), "", "")
    );
    rig.edit(&id, SUMMER, |i| i.start = "2026-10-20T17:00:00".into());
    assert_eq!(rig.shown(SUMMER).unwrap().starts_at, 1_792_530_000);
    assert_eq!(rig.overrides(&id)[SUMMER]["timeZone"], "America/New_York");
    let shown = rig.shown(WINTER).unwrap();
    assert!(shown.all_day && shown.ends_at - shown.starts_at == 86_400);
    let form: EventDetail = rig.core.event(id.clone(), Some(WINTER.into())).unwrap();
    assert!(form.input.all_day && form.input.time_zone.is_none());
    rig.edit(&id, WINTER, |i| i.start = "2026-10-29T00:00:00".into());
    assert_eq!(rig.overrides(&id)[WINTER]["start"], "2026-10-29T00:00:00");
}
