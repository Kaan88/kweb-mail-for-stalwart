//! M5 against the mock server: calendars, the agenda, events and tasks, invitations, through the
//! `Core` object the way the app uses it.
//!
//! The mock behaves like Stalwart 1.1.0 where it matters (see `support/calendar.rs`): it does not
//! expand repeating events and it validates almost nothing, so the core has to. All the times
//! here are fixed dates in a week of November 2026 and the zone Europe/Istanbul (UTC+3).

use std::sync::Arc;

use crate::support::{MockServer, USERNAME};
use kweb_core::{
    ffi::Core,
    model::{Agenda, DeleteOutcome, DeleteRole, DeleteTarget, EventDeletion, EventInput, Frequency, RepeatRule},
    secrets::MemorySecrets,
    Error,
};
use serde_json::{json, Value};
use tokio::runtime::Runtime;

const ZONE: &str = "Europe/Istanbul";

struct Rig {
    // Field order is drop order: the core goes first, the mock and its runtime last.
    core: Arc<Core>,
    server: MockServer,
    _rt: Runtime,
    _dir: tempfile::TempDir,
}

impl Rig {
    /// A mock server and a core signed in to it.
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

    fn agenda(&self, from: &str, to: &str) -> Agenda {
        self.core.agenda(at(from), at(to), ZONE.into()).expect("an agenda")
    }

    /// The agenda of the week of Monday 2026-11-16, as `(event id, local start, recurrence id)`.
    fn week(&self) -> Vec<String> {
        let agenda = self.agenda("2026-11-16T00:00:00", "2026-11-23T00:00:00");
        assert!(!agenda.from_cache);
        agenda.entries.iter().map(|e| format!("{} {}", e.event_id, local(e.starts_at))).collect()
    }
}

/// Unix seconds of a wall-clock time in Istanbul (UTC+3 all year since 2016).
fn at(local: &str) -> i64 {
    let (date, time) = local.split_once('T').unwrap();
    let days = days_from_civil(date);
    let secs: Vec<i64> = time.split(':').map(|p| p.parse().unwrap()).collect();
    days * 86_400 + secs[0] * 3600 + secs[1] * 60 + secs[2] - 3 * 3600
}

/// The wall-clock time in Istanbul, as `MM-DDTHH:MM`.
fn local(unix: i64) -> String {
    let shifted = unix + 3 * 3600;
    let (days, secs) = (shifted.div_euclid(86_400), shifted.rem_euclid(86_400));
    let (month, day) = month_day(days);
    format!("{month:02}-{day:02}T{:02}:{:02}", secs / 3600, secs % 3600 / 60)
}

/// Days since 1970-01-01 of "YYYY-MM-DD" (the algorithm of Howard Hinnant).
fn days_from_civil(date: &str) -> i64 {
    let p: Vec<i64> = date.split('-').map(|p| p.parse().unwrap()).collect();
    let (y, m, d) = (if p[1] <= 2 { p[0] - 1 } else { p[0] }, p[1], p[2]);
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn month_day(days: i64) -> (i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    (if mp < 10 { mp + 3 } else { mp - 9 }, d)
}

fn timed() -> Value {
    json!({"@type": "Event", "title": "Timed", "start": "2026-11-16T10:00:00", "timeZone": ZONE, "duration": "PT1H",
        "locations": {"l1": {"@type": "Location", "name": "Room"}}})
}

fn all_day() -> Value {
    json!({"@type": "Event", "title": "AllDay", "start": "2026-11-17T00:00:00", "timeZone": ZONE, "duration": "P1D",
        "showWithoutTime": true})
}

/// A daily series that began a week before the span and never ends.
fn daily() -> Value {
    json!({"@type": "Event", "title": "Daily", "start": "2026-11-09T08:00:00", "timeZone": ZONE, "duration": "PT30M",
        "recurrenceRule": {"@type": "RecurrenceRule", "frequency": "daily"}})
}

fn task() -> Value {
    json!({"@type": "Task", "title": "Task", "due": "2026-11-18T17:00:00", "timeZone": ZONE})
}

fn invitation() -> Value {
    json!({"@type": "Event", "title": "Invite", "start": "2026-11-20T10:00:00", "timeZone": ZONE, "duration": "PT1H",
        "replyTo": {"imip": "mailto:boss@example.test"},
        "participants": {
            "m": {"@type": "Participant", "name": "Alice", "participationStatus": "needs-action", "expectReply": true,
                "roles": {"attendee": true}, "sendTo": {"imip": format!("mailto:{USERNAME}")}},
            "o": {"@type": "Participant", "name": "Boss", "participationStatus": "accepted",
                "roles": {"attendee": true, "owner": true}, "sendTo": {"imip": "mailto:boss@example.test"}}}})
}

fn input() -> EventInput {
    EventInput {
        calendar_id: "cal1".into(),
        title: "Dentist".into(),
        location: "Main street".into(),
        description: "Bring the card".into(),
        start: "2026-11-18T14:30:00".into(),
        time_zone: Some(ZONE.into()),
        duration_secs: 3600,
        all_day: false,
        is_task: false,
        repeat: None,
        alert_minutes: vec![10],
    }
}

fn invalid(result: Result<impl std::fmt::Debug, Error>) -> String {
    match result {
        Err(Error::Invalid { msg }) => msg,
        other => panic!("expected Error::Invalid, got {other:?}"),
    }
}

// ---- calendars ---------------------------------------------------------------------------

#[test]
fn the_calendars_are_listed_and_kept_for_when_the_server_is_away() {
    let rig = Rig::new();
    rig.server.add_calendar("work", "Work", false, false);
    let found = rig.core.calendars().unwrap();
    let flags: Vec<_> =
        found.iter().map(|c| (c.id.as_str(), c.name.as_str(), c.is_default, c.is_visible, c.may_write)).collect();
    assert_eq!(flags, [("cal1", "Personal", true, true, true), ("work", "Work", false, false, false)]);
    assert_eq!(found[0].color, None);

    rig.server.set_down(true);
    assert_eq!(rig.core.calendars().unwrap(), found, "from the cache");
}

#[test]
fn calendars_never_fetched_and_a_server_that_is_away_is_an_error_not_an_empty_list() {
    let rig = Rig::new();
    rig.server.set_down(true);
    assert!(matches!(rig.core.calendars(), Err(Error::Temporary { .. })));
}

#[test]
fn nothing_works_signed_out() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cache.db").to_string_lossy().into_owned();
    let core = Core::new(path, Arc::new(MemorySecrets::default())).unwrap();
    assert!(matches!(core.calendars(), Err(Error::SignInNeeded { .. })));
    assert!(matches!(core.agenda(0, 10, ZONE.into()), Err(Error::SignInNeeded { .. })));
    assert!(matches!(core.event("e".into(), None), Err(Error::SignInNeeded { .. })));
    assert!(matches!(core.save_event(None, input()), Err(Error::SignInNeeded { .. })));
    assert!(matches!(core.delete_event("e".into(), None, vec![]), Err(Error::SignInNeeded { .. })));
    assert!(matches!(core.respond_to_event("e".into(), "accepted".into()), Err(Error::SignInNeeded { .. })));
    assert!(matches!(core.set_task_done("e".into(), true), Err(Error::SignInNeeded { .. })));
}

// ---- the agenda --------------------------------------------------------------------------

#[test]
fn the_agenda_of_a_week_has_every_kind_of_entry_in_order() {
    let rig = Rig::new();
    let (timed_id, all_day_id, daily_id, task_id) = (
        rig.server.add_event(timed()),
        rig.server.add_event(all_day()),
        rig.server.add_event(daily()),
        rig.server.add_event(task()),
    );
    // Left out: no time at all, another week, and a calendar that is hidden.
    rig.server.add_event(json!({"@type": "Task", "title": "No due"}));
    rig.server.add_event(json!({"@type": "Event", "title": "Later", "start": "2026-12-01T10:00:00", "timeZone": ZONE}));
    rig.server.add_calendar("hidden", "Hidden", false, true);
    rig.server.add_event(
        json!({"@type": "Event", "title": "Secret", "start": "2026-11-16T12:00:00", "calendarIds": {"hidden": true}}),
    );

    let agenda = rig.agenda("2026-11-16T00:00:00", "2026-11-23T00:00:00");
    assert!(!agenda.from_cache);
    let seen: Vec<String> = agenda
        .entries
        .iter()
        .map(|e| {
            format!(
                "{} {}{}",
                local(e.starts_at),
                e.title,
                e.recurrence_id.as_deref().map_or(String::new(), |_| " *".into())
            )
        })
        .collect();
    assert_eq!(
        seen,
        [
            "11-16T08:00 Daily *",
            "11-16T10:00 Timed",
            "11-17T00:00 AllDay",
            "11-17T08:00 Daily *",
            "11-18T08:00 Daily *",
            "11-18T17:00 Task",
            "11-19T08:00 Daily *",
            "11-20T08:00 Daily *",
            "11-21T08:00 Daily *",
            "11-22T08:00 Daily *",
        ]
    );
    let by_title = |title: &str| agenda.entries.iter().find(|e| e.title == title).unwrap();
    let (timed_entry, all_day_entry, task_entry) = (by_title("Timed"), by_title("AllDay"), by_title("Task"));
    assert_eq!(
        (timed_entry.event_id.as_str(), timed_entry.calendar_id.as_str(), timed_entry.location.as_str()),
        (timed_id.as_str(), "cal1", "Room")
    );
    assert_eq!(timed_entry.ends_at - timed_entry.starts_at, 3600);
    assert!(all_day_entry.all_day && all_day_entry.event_id == all_day_id);
    assert_eq!(all_day_entry.ends_at - all_day_entry.starts_at, 86_400);
    assert!(task_entry.is_task && !task_entry.is_done && task_entry.event_id == task_id);
    assert_eq!(task_entry.ends_at, task_entry.starts_at);
    let series: Vec<_> = agenda.entries.iter().filter(|e| e.event_id == daily_id).collect();
    assert_eq!(series.len(), 7);
    assert!(series.iter().all(|e| e.is_recurring));
    assert_eq!(series[1].recurrence_id.as_deref(), Some("2026-11-17T08:00:00"));
}

#[test]
fn a_series_is_found_in_a_span_long_after_its_first_start() {
    // The server finds a series only by its first start, so the core has to expand it itself.
    let rig = Rig::new();
    rig.server.add_event(daily());
    let agenda = rig.agenda("2026-12-24T00:00:00", "2026-12-26T00:00:00");
    let seen: Vec<String> = agenda.entries.iter().map(|e| local(e.starts_at)).collect();
    assert_eq!(seen, ["12-24T08:00", "12-25T08:00"]);
}

#[test]
fn the_agenda_follows_the_calendars_that_are_shown_and_reads_the_users_answer() {
    let rig = Rig::new();
    rig.server.add_calendar("work", "Work", true, true);
    rig.server.add_calendar("hidden", "Hidden", false, true);
    rig.server.add_event(timed());
    let mut work = invitation();
    work["calendarIds"] = json!({"work": true});
    rig.server.add_event(work);
    let mut hidden = timed();
    hidden["calendarIds"] = json!({"hidden": true});
    rig.server.add_event(hidden);
    let agenda = rig.agenda("2026-11-16T00:00:00", "2026-11-23T00:00:00");
    let seen: Vec<(&str, &str, Option<&str>)> =
        agenda.entries.iter().map(|e| (e.title.as_str(), e.calendar_id.as_str(), e.my_status.as_deref())).collect();
    assert_eq!(seen, [("Timed", "cal1", None), ("Invite", "work", Some("needs-action"))]);
    // The user is also known by the other addresses of the participant identities.
    rig.server.set_calendar_addresses(&["someone@else.test", "alice@alias.test"]);
    let me = rig.agenda("2026-11-16T00:00:00", "2026-11-23T00:00:00").entries;
    assert_eq!(me[1].my_status, Some("needs-action".into()), "the sign-in name counts too");
    let mut alias = invitation();
    alias["participants"]["m"]["sendTo"] = json!({"imip": "mailto:Alice@Alias.test"});
    rig.server.add_event(alias);
    let found = rig.agenda("2026-11-16T00:00:00", "2026-11-23T00:00:00").entries;
    assert_eq!(found.iter().filter(|e| e.my_status.is_some()).count(), 2);
}

#[test]
fn a_big_calendar_is_read_page_by_page() {
    let rig = Rig::new();
    for n in 0..1200 {
        let mut event = timed();
        event["title"] = json!(format!("Event {n}"));
        event["start"] = json!(format!("2026-11-{:02}T{:02}:00:00", 16 + n % 7, 6 + n % 14));
        rig.server.add_event(event);
    }
    rig.server.reset_request_counts();
    let agenda = rig.agenda("2026-11-16T00:00:00", "2026-11-23T00:00:00");
    assert_eq!(agenda.entries.len(), 1200);
    assert_eq!(rig.server.request_count("CalendarEvent/query"), 3, "500 ids a page");
    assert!(agenda.entries.windows(2).all(|w| w[0].starts_at <= w[1].starts_at));
}

#[test]
fn the_agenda_comes_from_the_cache_when_the_server_is_away() {
    let rig = Rig::new();
    rig.server.add_event(timed());
    rig.server.add_event(all_day());
    rig.server.add_event(task());
    let live = rig.agenda("2026-11-16T00:00:00", "2026-11-23T00:00:00");
    assert!(!live.from_cache && live.entries.len() == 3);

    rig.server.set_down(true);
    let cached = rig.agenda("2026-11-16T00:00:00", "2026-11-23T00:00:00");
    assert!(cached.from_cache);
    assert_eq!(cached.entries, live.entries, "in the same order");
    // A part of the span is answered from the same cache, and a span never seen is empty.
    let part = rig.agenda("2026-11-17T00:00:00", "2026-11-18T00:00:00");
    assert_eq!(part.entries.iter().map(|e| e.title.as_str()).collect::<Vec<_>>(), ["AllDay"]);
    let unseen = rig.agenda("2027-03-01T00:00:00", "2027-03-08T00:00:00");
    assert!(unseen.from_cache && unseen.entries.is_empty());

    rig.server.set_down(false);
    assert!(!rig.agenda("2026-11-16T00:00:00", "2026-11-23T00:00:00").from_cache);
}

#[test]
fn what_the_server_no_longer_has_goes_from_the_cache_at_the_next_look() {
    let rig = Rig::new();
    let gone = rig.server.add_event(timed());
    rig.server.add_event(all_day());
    assert_eq!(rig.week().len(), 2);
    rig.server.remove_event(&gone);
    assert_eq!(rig.week().len(), 1);
    rig.server.set_down(true);
    let cached = rig.agenda("2026-11-16T00:00:00", "2026-11-23T00:00:00");
    assert_eq!(cached.entries.iter().map(|e| e.title.as_str()).collect::<Vec<_>>(), ["AllDay"]);
}

#[test]
fn a_span_the_server_would_not_expand_is_refused() {
    let rig = Rig::new();
    rig.server.add_event(timed());
    let from = at("2026-01-01T00:00:00");
    // Stalwart says P52W1D: 365 days. 365 is fine, one more is not.
    assert!(rig.core.agenda(from, from + 365 * 86_400, ZONE.into()).is_ok());
    let msg = invalid(rig.core.agenda(from, from + 366 * 86_400, ZONE.into()));
    assert!(msg.contains("365 days"), "{msg}");
    // A server that does not say gets a year and a day.
    let rig = Rig::new();
    rig.server.set_calendar_max_span(None);
    assert!(rig.core.agenda(from, from + 366 * 86_400, ZONE.into()).is_ok());
    assert!(matches!(rig.core.agenda(from, from + 366 * 86_400 + 1, ZONE.into()), Err(Error::Invalid { .. })));
    // A shorter limit is the server's own.
    let rig = Rig::new();
    rig.server.set_calendar_max_span(Some("P4W"));
    assert!(rig.core.agenda(from, from + 28 * 86_400, ZONE.into()).is_ok());
    assert!(invalid(rig.core.agenda(from, from + 29 * 86_400, ZONE.into())).contains("28 days"));
}

#[test]
fn a_span_that_ends_before_it_starts_and_a_zone_that_is_no_zone_are_refused_without_asking_the_server() {
    let rig = Rig::new();
    rig.server.reset_request_counts();
    for (from, to, zone) in
        [(10, 10, ZONE), (10, 5, ZONE), (0, 10, ""), (0, 10, "Europe/ Istanbul"), (0, 10, "Mars/Base")]
    {
        assert!(matches!(rig.core.agenda(from, to, zone.into()), Err(Error::Invalid { .. })), "{from} {to} {zone:?}");
    }
    assert_eq!(rig.server.request_count("/jmap"), 0);
}

#[test]
fn a_span_error_is_not_answered_from_the_cache() {
    // Invalid is the caller's mistake: even with the server away it is not a cache hit.
    let rig = Rig::new();
    rig.server.set_down(true);
    assert!(matches!(rig.core.agenda(10, 5, ZONE.into()), Err(Error::Invalid { .. })));
}

// ---- events: create, read, change, delete -----------------------------------------------

#[test]
fn an_event_is_created_read_back_changed_and_deleted() {
    let rig = Rig::new();
    let id = rig.core.save_event(None, input()).unwrap();

    // What the server has is what the app owns, and the app reads it back as it wrote it.
    let stored = rig.server.event(&id).unwrap();
    assert_eq!(stored["@type"], "Event");
    assert_eq!(
        (stored["title"].as_str(), stored["start"].as_str(), stored["duration"].as_str()),
        (Some("Dentist"), Some("2026-11-18T14:30:00"), Some("PT1H"))
    );
    assert_eq!(stored["calendarIds"], json!({"cal1": true}));
    let detail = rig.core.event(id.clone(), None).unwrap();
    assert_eq!(detail.input, input());
    assert!(detail.may_write && !detail.has_complex_repeat && detail.participants.is_empty());
    assert_eq!(rig.week(), [format!("{id} 11-18T14:30")]);

    // A change sends only what changed; what the app does not own stays.
    rig.server.add_event(invitation());
    let mut changed = input();
    changed.title = "Dentist (moved)".into();
    changed.start = "2026-11-19T15:00:00".into();
    changed.location = String::new();
    changed.alert_minutes = vec![10, 60];
    assert_eq!(rig.core.save_event(Some(id.clone()), changed.clone()).unwrap(), id);
    let stored = rig.server.event(&id).unwrap();
    assert_eq!(
        (stored["title"].as_str(), stored["start"].as_str()),
        (Some("Dentist (moved)"), Some("2026-11-19T15:00:00"))
    );
    assert!(stored.get("locations").is_none());
    assert_eq!(stored["uid"], format!("uid-{id}"));
    assert_eq!(rig.core.event(id.clone(), None).unwrap().input, changed);
    assert_eq!(rig.week().first().unwrap(), &format!("{id} 11-19T15:00"));

    assert_eq!(rig.core.delete_event(id.clone(), None, vec![]).unwrap(), DeleteOutcome::Deleted);
    assert!(rig.server.event(&id).is_none());
    assert_eq!(invalid(rig.core.event(id, None)), "the event no longer exists on the server");
}

#[test]
fn a_change_leaves_everything_the_app_does_not_own_on_the_server() {
    let rig = Rig::new();
    let mut event = invitation();
    event["x-custom"] = json!({"kept": true});
    event["recurrenceRule"] = json!({"frequency": "monthly", "byMonthDay": [1, 15]});
    event["alerts"] = json!({"abs": {"trigger": {"@type": "AbsoluteTrigger", "when": "2026-11-20T06:00:00Z"}}});
    let id = rig.server.add_event(event.clone());
    let detail = rig.core.event(id.clone(), None).unwrap();
    assert!(detail.has_complex_repeat);
    assert_eq!(detail.input.repeat, None);
    assert_eq!((detail.participants.len(), detail.my_status.as_deref()), (2, Some("needs-action")));

    let mut input = detail.input.clone();
    input.title = "Renamed".into();
    input.repeat =
        Some(RepeatRule { frequency: Frequency::Daily, interval: 1, by_day: vec![], until: None, count: None });
    input.alert_minutes = vec![5];
    rig.core.save_event(Some(id.clone()), input).unwrap();
    let stored = rig.server.event(&id).unwrap();
    assert_eq!(stored["title"], "Renamed");
    assert_eq!(stored["x-custom"], event["x-custom"]);
    assert_eq!(stored["participants"], event["participants"]);
    assert_eq!(stored["recurrenceRule"], event["recurrenceRule"], "a rule the app cannot hold is not touched");
    assert_eq!(stored["alerts"]["abs"], event["alerts"]["abs"]);
    assert_eq!(stored["alerts"].as_object().unwrap().len(), 2);
}

#[test]
fn a_series_an_older_build_wrote_with_the_plural_is_read_and_repaired_on_save() {
    let rig = Rig::new();
    let mut old = daily();
    old.as_object_mut().unwrap().remove("recurrenceRule");
    old["recurrenceRules"] = json!([{"@type": "RecurrenceRule", "frequency": "daily"}]);
    let id = rig.server.add_event(old);
    // Read as a repeat, so the agenda still shows the series.
    assert_eq!(rig.agenda("2026-11-09T00:00:00", "2026-11-12T00:00:00").entries.len(), 3);
    let mut edited = rig.core.event(id.clone(), None).unwrap().input;
    edited.title = "Daily (renamed)".into();
    rig.core.save_event(Some(id.clone()), edited).unwrap();
    let stored = rig.server.event(&id).unwrap();
    assert_eq!(stored["recurrenceRule"]["frequency"], "daily", "the real name is written");
    assert!(stored.get("recurrenceRules").is_none(), "the plural is gone");
    assert_eq!(rig.agenda("2026-11-09T00:00:00", "2026-11-12T00:00:00").entries.len(), 3);
}

#[test]
fn a_change_that_changes_nothing_sends_nothing() {
    let rig = Rig::new();
    let id = rig.server.add_event(timed());
    let detail = rig.core.event(id.clone(), None).unwrap();
    rig.server.reset_request_counts();
    rig.core.save_event(Some(id), detail.input).unwrap();
    assert_eq!(rig.server.request_count("CalendarEvent/set"), 0);
}

#[test]
fn events_with_a_repeat_rule_an_all_day_entry_and_a_task_are_created_as_the_app_means_them() {
    let rig = Rig::new();
    let weekly = RepeatRule {
        frequency: Frequency::Weekly,
        interval: 2,
        by_day: vec!["mo".into(), "we".into()],
        until: Some("2026-12-31".into()),
        count: None,
    };
    let series = rig
        .core
        .save_event(None, EventInput { repeat: Some(weekly.clone()), start: "2026-11-16T09:00:00".into(), ..input() })
        .unwrap();
    assert_eq!(rig.core.event(series.clone(), None).unwrap().input.repeat, Some(weekly));
    // Every second week, Monday and Wednesday: the week of the 16th has both, the week of the 23rd none.
    let agenda = rig.agenda("2026-11-16T00:00:00", "2026-12-01T00:00:00");
    let seen: Vec<String> = agenda.entries.iter().map(|e| local(e.starts_at)).collect();
    assert_eq!(seen, ["11-16T09:00", "11-18T09:00", "11-30T09:00"]);

    let trip = EventInput {
        all_day: true,
        start: "2026-11-17T00:00:00".into(),
        duration_secs: 2 * 86_400,
        time_zone: None,
        alert_minutes: vec![],
        ..input()
    };
    let trip_id = rig.core.save_event(None, trip.clone()).unwrap();
    let stored = rig.server.event(&trip_id).unwrap();
    assert_eq!(
        (stored["showWithoutTime"].clone(), stored["duration"].as_str(), stored.get("timeZone")),
        (json!(true), Some("P2D"), None)
    );
    assert_eq!(rig.core.event(trip_id, None).unwrap().input, trip);

    let todo = EventInput {
        is_task: true,
        duration_secs: 0,
        start: "2026-11-18T17:00:00".into(),
        alert_minutes: vec![30],
        ..input()
    };
    let todo_id = rig.core.save_event(None, todo.clone()).unwrap();
    let stored = rig.server.event(&todo_id).unwrap();
    assert_eq!(
        (stored["@type"].as_str(), stored["due"].as_str(), stored.get("start")),
        (Some("Task"), Some("2026-11-18T17:00:00"), None)
    );
    assert_eq!(stored["alerts"]["a30"]["trigger"]["relativeTo"], "end", "a task has no start to measure from");
    assert_eq!(rig.core.event(todo_id, None).unwrap().input, todo);
}

#[test]
fn an_edit_of_a_series_changes_the_whole_series() {
    let rig = Rig::new();
    let id = rig.server.add_event(daily());
    let mut edited = rig.core.event(id.clone(), None).unwrap().input;
    edited.title = "Daily (renamed)".into();
    edited.repeat =
        Some(RepeatRule { frequency: Frequency::Daily, interval: 2, by_day: vec![], until: None, count: Some(3) });
    rig.core.save_event(Some(id.clone()), edited).unwrap();
    let seen: Vec<String> =
        rig.agenda("2026-11-09T00:00:00", "2026-12-09T00:00:00").entries.iter().map(|e| local(e.starts_at)).collect();
    assert_eq!(seen, ["11-09T08:00", "11-11T08:00", "11-13T08:00"]);
    // Taking the repeat off leaves one event.
    let mut single = rig.core.event(id.clone(), None).unwrap().input;
    single.repeat = None;
    rig.core.save_event(Some(id.clone()), single).unwrap();
    assert!(rig.server.event(&id).unwrap().get("recurrenceRule").is_none());
    assert_eq!(rig.agenda("2026-11-09T00:00:00", "2026-12-09T00:00:00").entries.len(), 1);
}

#[test]
fn one_deleted_occurrence_leaves_the_others() {
    let rig = Rig::new();
    let id = rig.server.add_event(daily());
    assert_eq!(rig.week().len(), 7);
    assert_eq!(
        rig.core.delete_event(id.clone(), Some("2026-11-18T08:00:00".into()), vec![]).unwrap(),
        DeleteOutcome::Deleted
    );
    // The entries of the event were dropped from the cache, so none is brought back while the server is away.
    rig.server.set_down(true);
    let cached = rig.agenda("2026-11-16T00:00:00", "2026-11-23T00:00:00");
    assert!(cached.from_cache && cached.entries.is_empty());
    rig.server.set_down(false);

    let seen = rig.week();
    assert_eq!(seen.len(), 6);
    assert!(!seen.iter().any(|e| e.ends_with("11-18T08:00")));
    assert_eq!(
        rig.server.event(&id).unwrap()["recurrenceOverrides"],
        json!({"2026-11-18T08:00:00": {"excluded": true}})
    );
    // A second one adds to the first, and the series still reads as a simple repeat.
    assert_eq!(
        rig.core.delete_event(id.clone(), Some("2026-11-19T08:00:00".into()), vec![]).unwrap(),
        DeleteOutcome::Deleted
    );
    assert_eq!(rig.week().len(), 5);
    let detail = rig.core.event(id.clone(), None).unwrap();
    assert!(detail.input.repeat.is_some() && !detail.has_complex_repeat);
    // Everything goes with the series.
    assert_eq!(rig.core.delete_event(id, None, vec![]).unwrap(), DeleteOutcome::Deleted);
    assert!(rig.week().is_empty());
    // An occurrence of an event that does not repeat, or one named wrongly, is refused.
    let single = rig.server.add_event(timed());
    assert!(invalid(rig.core.delete_event(single, Some("2026-11-16T10:00:00".into()), vec![])).contains("repeat"));
    let again = rig.server.add_event(daily());
    assert!(matches!(rig.core.delete_event(again, Some("Monday".into()), vec![]), Err(Error::Invalid { .. })));
}

#[test]
fn a_cached_entry_is_not_shown_after_the_user_changed_the_event() {
    let rig = Rig::new();
    let id = rig.server.add_event(timed());
    let before = rig.agenda("2026-11-16T00:00:00", "2026-11-23T00:00:00");
    assert_eq!(before.entries[0].title, "Timed");
    let mut edited = rig.core.event(id.clone(), None).unwrap().input;
    edited.title = "Retitled".into();
    rig.core.save_event(Some(id), edited).unwrap();
    rig.server.set_down(true);
    let cached = rig.agenda("2026-11-16T00:00:00", "2026-11-23T00:00:00");
    assert!(cached.from_cache);
    assert!(cached.entries.is_empty(), "the stale copy is gone: {:?}", cached.entries);
}

#[test]
fn deleting_an_event_that_is_already_gone_is_done_and_changing_it_is_not() {
    let rig = Rig::new();
    let id = rig.server.add_event(timed());
    rig.server.remove_event(&id);
    assert_eq!(rig.core.delete_event(id.clone(), None, vec![]).unwrap(), DeleteOutcome::Deleted);
    assert!(matches!(rig.core.save_event(Some(id.clone()), input()), Err(Error::Invalid { .. })));
    assert!(matches!(rig.core.respond_to_event(id.clone(), "accepted".into()), Err(Error::Invalid { .. })));
    assert!(matches!(rig.core.set_task_done(id, true), Err(Error::Invalid { .. })));
}

fn organised() -> Value {
    let mut mine = invitation();
    mine["start"] = json!("2099-11-20T10:00:00");
    mine["participants"]["m"]["roles"] = json!({"attendee": true, "owner": true});
    mine["participants"]["o"]["roles"] = json!({"attendee": true});
    mine
}

fn retitled(rig: &Rig, id: &str) -> EventInput {
    let mut edited = rig.core.event(id.to_string(), None).unwrap().input;
    edited.title = "Retitled".into();
    edited
}

fn addresses(guests: &[kweb_core::model::UpdateGuest]) -> Vec<String> {
    guests.iter().map(|g| g.address.clone()).collect()
}

#[test]
fn saving_from_the_editor_tells_the_guests_only_of_an_event_the_user_organises() {
    let rig = Rig::new();
    let organised = rig.server.add_event(organised());
    let invited = rig.server.add_event(invitation());
    let alone = rig.server.add_event(timed());
    for id in [&invited, &alone] {
        let edited = retitled(&rig, id);
        assert!(rig.core.event_update_guests(id.clone(), edited.clone()).unwrap().is_empty());
        // Even with a list in hand, an event that is not the user's to tell about is refused, nothing written.
        assert!(rig.core.save_event_telling(id.clone(), edited, vec!["boss@example.test".into()]).is_err());
    }
    let edited = retitled(&rig, &organised);
    let guests = rig.core.event_update_guests(organised.clone(), edited.clone()).unwrap();
    assert_eq!(addresses(&guests), vec!["boss@example.test"]);
    assert_eq!(guests[0].name, "Boss");
    // Nobody is told without the list the user agreed to.
    rig.core.save_event_telling(organised.clone(), edited.clone(), vec![]).unwrap();
    assert!(rig.server.scheduled_events().is_empty());
    let mut again = edited;
    again.title = "Again".into();
    rig.core.save_event_telling(organised.clone(), again, addresses(&guests)).unwrap();
    assert_eq!(rig.server.scheduled_events(), vec![organised.clone()]);
    assert_eq!(rig.server.event(&organised).unwrap()["title"], "Again");
    // The plain save tells nobody, as before.
    let mut plain = rig.core.event(organised.clone(), None).unwrap().input;
    plain.title = "Plain".into();
    rig.core.save_event(Some(organised), plain).unwrap();
    assert_eq!(rig.server.scheduled_events().len(), 1);
}

#[test]
fn a_change_the_guests_do_not_see_is_not_asked_about() {
    let rig = Rig::new();
    let id = rig.server.add_event(organised());
    let mut edited = rig.core.event(id.clone(), None).unwrap().input;
    edited.alert_minutes = vec![30];
    assert!(rig.core.event_update_guests(id, edited).unwrap().is_empty());
}

#[test]
fn a_guest_added_between_the_question_and_the_save_stops_the_save() {
    let rig = Rig::new();
    let id = rig.server.add_event(organised());
    let edited = retitled(&rig, &id);
    let asked = addresses(&rig.core.event_update_guests(id.clone(), edited.clone()).unwrap());
    // Someone adds a guest right after the save's first read: the write clashes, the retry sees the new guest.
    let mut people = organised()["participants"].clone();
    people["x"] = json!({"@type": "Participant", "name": "New", "roles": {"attendee": true},
        "sendTo": {"imip": "mailto:new@example.test"}});
    rig.server.change_event_after_next_get(&id, "participants", people);
    let refused = rig.core.save_event_telling(id.clone(), edited.clone(), asked.clone());
    assert!(matches!(&refused, Err(Error::Invalid { msg }) if msg.contains("guests")), "{refused:?}");
    assert!(rig.server.scheduled_events().is_empty());
    assert_eq!(rig.server.event(&id).unwrap()["title"], "Invite");
    // Asked again, the new guest is named and the save goes through.
    let guests = addresses(&rig.core.event_update_guests(id.clone(), edited.clone()).unwrap());
    assert_eq!(guests, vec!["boss@example.test", "new@example.test"]);
    rig.core.save_event_telling(id.clone(), edited, guests).unwrap();
    assert_eq!(rig.server.scheduled_events(), vec![id]);
}

#[test]
fn a_clash_with_an_unrelated_change_is_retried_and_still_tells_the_agreed_guests() {
    let rig = Rig::new();
    let id = rig.server.add_event(organised());
    let edited = retitled(&rig, &id);
    let asked = addresses(&rig.core.event_update_guests(id.clone(), edited.clone()).unwrap());
    rig.server.change_event_after_next_get(&id, "description", json!("Someone else wrote this"));
    rig.core.save_event_telling(id.clone(), edited, asked).unwrap();
    assert_eq!(rig.server.scheduled_events(), vec![id.clone()]);
    assert_eq!(rig.server.event(&id).unwrap()["title"], "Retitled");
}

#[test]
fn an_organiser_known_by_another_address_and_listed_twice_is_asked_about_once() {
    let rig = Rig::new();
    rig.server.set_calendar_addresses(&["alice@example.test"]);
    let mut event = organised();
    event["participants"]["m"]["sendTo"] = json!({"imip": "mailto:alice@example.test"});
    event["participants"]["m2"] = json!({"@type": "Participant", "name": "Alice again", "roles": {"attendee": true},
        "sendTo": {"imip": format!("mailto:{USERNAME}")}});
    // The same guest twice, one without a name, and one with a name but no address.
    event["participants"]["o2"] = json!({"@type": "Participant", "roles": {"attendee": true},
        "sendTo": {"imip": "mailto:BOSS@example.test"}});
    event["participants"]["n"] = json!({"@type": "Participant", "name": "No address", "roles": {"attendee": true}});
    let id = rig.server.add_event(event);
    let edited = retitled(&rig, &id);
    let guests = rig.core.event_update_guests(id.clone(), edited.clone()).unwrap();
    assert_eq!(addresses(&guests), vec!["boss@example.test"]);
    rig.core.save_event_telling(id.clone(), edited, addresses(&guests)).unwrap();
    assert_eq!(rig.server.scheduled_events(), vec![id]);
}

#[test]
fn a_server_that_cannot_say_who_the_user_is_stops_the_question_and_never_tells() {
    let rig = Rig::new();
    let organised_id = rig.server.add_event(organised());
    let alone = rig.server.add_event(timed());
    rig.server.set_calendar_identities_fail(true);
    let edited = retitled(&rig, &organised_id);
    assert!(rig.core.event_update_guests(organised_id.clone(), edited.clone()).is_err());
    assert!(rig.core.save_event_telling(organised_id, edited, vec!["boss@example.test".into()]).is_err());
    assert!(rig.server.scheduled_events().is_empty());
    // A save with nobody to tell does not need the identities.
    let edited = retitled(&rig, &alone);
    assert!(rig.core.event_update_guests(alone.clone(), edited.clone()).unwrap().is_empty());
    rig.core.save_event_telling(alone, edited, vec![]).unwrap();
}

#[test]
fn an_unchanged_legacy_series_is_saved_without_telling() {
    let rig = Rig::new();
    let mut old = organised();
    old["recurrenceRules"] = json!([{"@type": "RecurrenceRule", "frequency": "daily"}]);
    let id = rig.server.add_event(old);
    let same = rig.core.event(id.clone(), None).unwrap().input;
    // Nothing the guests see changes: no question, and the plain save repairs the rule quietly.
    assert!(rig.core.event_update_guests(id.clone(), same.clone()).unwrap().is_empty());
    rig.core.save_event_telling(id, same, vec![]).unwrap();
    assert!(rig.server.scheduled_events().is_empty());
}

#[test]
fn guests_are_told_with_padded_addresses_overrides_and_the_user_listed_in_either_order() {
    let rig = Rig::new();
    let mut event = organised();
    event["participants"]["o"]["sendTo"] = json!({"imip": "  mailto:Boss@Example.test "});
    // A guest who is only in an occurrence's override.
    event["recurrenceOverrides"] = json!({"2026-11-27T10:00:00": {"participants": {"z": {"@type": "Participant",
        "name": "Zed", "sendTo": {"imip": "mailto:zed@example.test"}}}}});
    // The user twice, the non-owner entry first by key.
    event["participants"]["a"] = json!({"@type": "Participant", "name": "Alice", "roles": {"attendee": true},
        "sendTo": {"imip": format!("mailto:{USERNAME}")}});
    let id = rig.server.add_event(event);
    let mut edited = rig.core.event(id.clone(), None).unwrap().input;
    edited.title = "  Retitled  ".into();
    let guests = rig.core.event_update_guests(id.clone(), edited.clone()).unwrap();
    assert_eq!(addresses(&guests), vec!["boss@example.test", "zed@example.test"]);
    rig.core.save_event_telling(id.clone(), edited, addresses(&guests)).unwrap();
    assert_eq!(rig.server.scheduled_events(), vec![id.clone()]);
    // The same title with spaces around it is no change the guests see.
    let mut same = rig.core.event(id.clone(), None).unwrap().input;
    same.title = format!(" {} ", same.title);
    let old = rig.core.event(id.clone(), None).unwrap().input;
    assert!(rig.core.event_update_guests(id, same).unwrap().is_empty(), "{old:?}");
}

#[test]
fn deleting_tells_the_guests_only_of_an_event_the_user_organises() {
    let rig = Rig::new();
    let organised = rig.server.add_event(organised());
    let invited = rig.server.add_event(invitation());
    assert_eq!(rig.core.delete_event(invited.clone(), None, vec![]).unwrap(), DeleteOutcome::Deleted);
    assert!(rig.server.scheduled_events().is_empty(), "an invitee's delete tells nobody");
    let info = rig.core.delete_role(organised.clone(), None).unwrap();
    assert_eq!(info.role, DeleteRole::Organiser);
    assert_eq!(addresses(&info.guests), vec!["boss@example.test"]);
    assert_eq!(
        rig.core.delete_event(organised.clone(), None, addresses(&info.guests)).unwrap(),
        DeleteOutcome::Deleted
    );
    assert_eq!(rig.server.scheduled_events(), vec![organised]);
    assert!(rig.server.event(&invited).is_none());
}

#[test]
fn several_entries_are_deleted_at_once_and_put_back() {
    let rig = Rig::new();
    let plain = rig.server.add_event(timed());
    let series = rig.server.add_event(daily());
    let mine = rig.server.add_event(organised());
    let items = vec![
        EventDeletion { event_id: plain.clone(), recurrence_id: None, agreed_guests: vec![] },
        EventDeletion {
            event_id: series.clone(),
            recurrence_id: Some("2026-11-18T08:00:00".into()),
            agreed_guests: vec![],
        },
        EventDeletion { event_id: mine.clone(), recurrence_id: None, agreed_guests: vec!["boss@example.test".into()] },
        EventDeletion { event_id: "gone".into(), recurrence_id: None, agreed_guests: vec![] },
    ];
    let done = rig.core.delete_events(items).unwrap();
    assert_eq!((done.deleted, done.not_done), (4, 0), "one already gone counts as done");
    assert_eq!(done.undo.len(), 2, "what guests were told about is not kept");
    assert!(rig.server.event(&plain).is_none() && rig.server.event(&mine).is_none());
    assert_eq!(rig.server.scheduled_events(), std::slice::from_ref(&mine));

    assert_eq!(rig.core.restore_events(done.undo).unwrap(), 0);
    let back = rig.server.event(&series).unwrap();
    assert!(back.get("recurrenceOverrides").is_none_or(|o| o.is_null()), "the occurrence is back: {back}");
    // The event is made again, with the same uid, under a new id.
    assert_eq!(rig.server.events().iter().filter(|e| e["uid"] == format!("uid-{plain}")).count(), 1);
}

#[test]
fn notifying_is_the_cores_own_decision() {
    let rig = Rig::new();
    // Even with agreed guests in hand, the user is only a guest: nobody is told.
    let invited = rig.server.add_event(invitation());
    let done = rig
        .core
        .delete_events(vec![EventDeletion {
            event_id: invited.clone(),
            recurrence_id: None,
            agreed_guests: vec!["boss@example.test".into()],
        }])
        .unwrap();
    assert_eq!((done.deleted, done.undo.len()), (1, 1));
    assert!(rig.server.scheduled_events().is_empty());
    let roles = rig
        .core
        .delete_roles(vec![
            DeleteTarget { event_id: invited.clone(), recurrence_id: None },
            DeleteTarget { event_id: "gone".into(), recurrence_id: None },
        ])
        .unwrap();
    assert_eq!(roles.iter().map(|r| r.role).collect::<Vec<_>>(), vec![DeleteRole::Alone, DeleteRole::Alone]);
}

#[test]
fn an_invitation_and_an_edited_occurrence_come_back_whole() {
    let rig = Rig::new();
    let invited = rig.server.add_event(invitation());
    assert_eq!(
        rig.core.delete_roles(vec![DeleteTarget { event_id: invited.clone(), recurrence_id: None }]).unwrap()[0].role,
        DeleteRole::Guest
    );
    let mut changed = daily();
    changed["recurrenceOverrides"] = json!({"2026-11-18T08:00:00": {"title": "Moved talk"}});
    let series = rig.server.add_event(changed);
    let done = rig
        .core
        .delete_events(vec![
            EventDeletion { event_id: invited.clone(), recurrence_id: None, agreed_guests: vec![] },
            EventDeletion {
                event_id: series.clone(),
                recurrence_id: Some("2026-11-18T08:00:00".into()),
                agreed_guests: vec![],
            },
        ])
        .unwrap();
    assert_eq!(done.undo.len(), 2);
    assert_eq!(
        rig.server.event(&series).unwrap()["recurrenceOverrides"]["2026-11-18T08:00:00"],
        json!({"excluded": true})
    );
    assert_eq!(rig.core.restore_events(done.undo).unwrap(), 0);
    // The override it had is back, not just removed.
    assert_eq!(
        rig.server.event(&series).unwrap()["recurrenceOverrides"],
        json!({"2026-11-18T08:00:00": {"title": "Moved talk"}})
    );
    // The invitation is made again with its participants and reply address.
    let again = rig.server.events().into_iter().find(|e| e["title"] == "Invite").unwrap();
    assert_eq!(again["uid"], format!("uid-{invited}"));
    assert_eq!(again["replyTo"], json!({"imip": "mailto:boss@example.test"}));
    assert_eq!(again["participants"]["m"]["participationStatus"], "needs-action");
}

#[test]
fn moving_the_due_time_of_a_task_moves_its_start_too() {
    let rig = Rig::new();
    let id = rig.server.add_event(json!({"@type": "Task", "title": "Span", "start": "2026-11-18T09:00:00",
        "due": "2026-11-18T17:00:00", "timeZone": ZONE}));
    rig.core.move_task_due(id.clone(), "2026-11-20T17:00:00".into()).unwrap();
    let stored = rig.server.event(&id).unwrap();
    assert_eq!(
        (stored["due"].as_str(), stored["start"].as_str()),
        (Some("2026-11-20T17:00:00"), Some("2026-11-20T09:00:00"))
    );
}

#[test]
fn a_failing_entry_stops_the_batch_and_keeps_what_was_done() {
    let rig = Rig::new();
    let a = rig.server.add_event(timed());
    let b = rig.server.add_event(timed());
    let c = rig.server.add_event(timed());
    rig.server.refuse_event(&b);
    let items = [&a, &b, &c]
        .map(|id| EventDeletion { event_id: id.clone(), recurrence_id: None, agreed_guests: vec![] })
        .to_vec();
    let done = rig.core.delete_events(items).unwrap();
    assert_eq!((done.deleted, done.not_done, done.undo.len()), (1, 2, 1));
    assert_eq!(done.deleted_ids, vec![a.clone()]);
    assert!(rig.server.event(&a).is_none() && rig.server.event(&b).is_some() && rig.server.event(&c).is_some());
}

// ---- invitations and tasks ---------------------------------------------------------------

#[test]
fn an_invitation_is_answered_and_the_organizer_is_told() {
    let rig = Rig::new();
    let id = rig.server.add_event(invitation());
    assert_eq!(rig.core.event(id.clone(), None).unwrap().my_status.as_deref(), Some("needs-action"));
    rig.core.respond_to_event(id.clone(), "accepted".into()).unwrap();
    let stored = rig.server.event(&id).unwrap();
    assert_eq!(stored["participants"]["m"]["participationStatus"], "accepted");
    assert_eq!(stored["participants"]["o"]["participationStatus"], "accepted", "nobody else's answer changes");
    assert_eq!(rig.server.scheduled_events(), std::slice::from_ref(&id), "scheduling messages were asked for");
    let detail = rig.core.event(id.clone(), None).unwrap();
    assert_eq!(detail.my_status.as_deref(), Some("accepted"));
    assert!(detail.participants.iter().any(|p| p.is_me && p.status == "accepted"));
    assert!(detail.participants.iter().any(|p| p.is_organizer && p.name == "Boss" && p.email == "boss@example.test"));
    assert_eq!(
        rig.agenda("2026-11-16T00:00:00", "2026-11-23T00:00:00").entries[0].my_status.as_deref(),
        Some("accepted")
    );
    rig.core.respond_to_event(id.clone(), "declined".into()).unwrap();
    assert_eq!(rig.server.event(&id).unwrap()["participants"]["m"]["participationStatus"], "declined");
}

#[test]
fn an_answer_to_something_that_is_no_invitation_or_is_no_answer_is_refused() {
    let rig = Rig::new();
    let invited = rig.server.add_event(invitation());
    let own = rig.server.add_event(timed());
    assert!(invalid(rig.core.respond_to_event(own, "accepted".into())).contains("not invited"));
    for answer in ["needs-action", "yes", ""] {
        assert!(invalid(rig.core.respond_to_event(invited.clone(), answer.into())).contains("accepted"), "{answer}");
    }
    assert!(rig.server.scheduled_events().is_empty());
    // Not the user's invitation: the participant is someone else.
    let mut others = invitation();
    others["participants"]["m"]["sendTo"] = json!({"imip": "mailto:other@example.test"});
    let others = rig.server.add_event(others);
    assert!(invalid(rig.core.respond_to_event(others, "accepted".into())).contains("not invited"));
}

#[test]
fn a_task_is_done_and_undone() {
    let rig = Rig::new();
    let id = rig.server.add_event(task());
    rig.core.set_task_done(id.clone(), true).unwrap();
    assert_eq!(rig.server.event(&id).unwrap()["progress"], "completed");
    assert!(rig.core.event(id.clone(), None).unwrap().is_done);
    let entries = rig.agenda("2026-11-16T00:00:00", "2026-11-23T00:00:00").entries;
    assert!(entries[0].is_task && entries[0].is_done);
    rig.core.set_task_done(id.clone(), false).unwrap();
    assert_eq!(rig.server.event(&id).unwrap()["progress"], "needs-action");
    assert!(!rig.agenda("2026-11-16T00:00:00", "2026-11-23T00:00:00").entries[0].is_done);
    // An event cannot be done.
    let event = rig.server.add_event(timed());
    assert!(invalid(rig.core.set_task_done(event, true)).contains("task"));
}

// ---- what is refused before the server is asked ------------------------------------------

#[test]
fn what_cannot_be_saved_is_refused_with_a_reason_and_nothing_is_sent() {
    let rig = Rig::new();
    rig.server.add_calendar("readonly", "Holidays", true, false);
    let repeat = |interval: u32, by_day: &[&str], until: Option<&str>| {
        Some(RepeatRule {
            frequency: Frequency::Weekly,
            interval,
            by_day: by_day.iter().map(|d| d.to_string()).collect(),
            until: until.map(str::to_string),
            count: None,
        })
    };
    let cases: Vec<(EventInput, &str)> = vec![
        (EventInput { title: "   ".into(), ..input() }, "title"),
        (EventInput { start: "2026-11-18".into(), ..input() }, "start"),
        (EventInput { start: "18.11.2026 14:30".into(), ..input() }, "start"),
        (EventInput { start: String::new(), ..input() }, "start"),
        (EventInput { time_zone: Some("Mars/Base".into()), ..input() }, "Mars/Base"),
        (EventInput { calendar_id: "nowhere".into(), ..input() }, "calendar"),
        (EventInput { calendar_id: "readonly".into(), ..input() }, "Holidays"),
        (EventInput { repeat: repeat(0, &[], None), ..input() }, "every 1"),
        (EventInput { repeat: repeat(1, &["monday"], None), ..input() }, "'monday'"),
        (EventInput { repeat: repeat(1, &[], Some("next year")), ..input() }, "date"),
        (
            EventInput { all_day: true, start: "2026-11-18T09:00:00".into(), duration_secs: 86_400, ..input() },
            "all-day",
        ),
        (EventInput { all_day: true, start: "2026-11-18T00:00:00".into(), duration_secs: 3600, ..input() }, "all-day"),
    ];
    rig.server.reset_request_counts();
    for (bad, word) in cases {
        let msg = invalid(rig.core.save_event(None, bad.clone()));
        assert!(msg.contains(word), "{word}: {msg}");
        // The same on an event that exists.
        let id = rig.server.add_event(timed());
        assert!(matches!(rig.core.save_event(Some(id), bad), Err(Error::Invalid { .. })));
    }
    assert_eq!(rig.server.request_count("CalendarEvent/set"), 0);
    assert_eq!(rig.server.events().len(), 12, "only the ones the test made itself");
}

#[test]
fn an_event_cannot_become_a_task() {
    let rig = Rig::new();
    let id = rig.server.add_event(timed());
    let mut as_task = rig.core.event(id.clone(), None).unwrap().input;
    as_task.is_task = true;
    as_task.duration_secs = 0;
    assert!(invalid(rig.core.save_event(Some(id.clone()), as_task)).contains("task"));
    assert_eq!(rig.server.event(&id).unwrap()["@type"], "Event");
}

#[test]
fn an_event_is_moved_to_another_calendar() {
    let rig = Rig::new();
    let id = rig.server.add_event(timed());
    rig.server.add_calendar("work", "Work", true, true);
    let mut input = rig.core.event(id.clone(), None).unwrap().input;
    input.calendar_id = "work".into();
    rig.core.save_event(Some(id.clone()), input).unwrap();
    assert_eq!(rig.server.event(&id).unwrap()["calendarIds"], json!({"work": true}));
    assert_eq!(rig.core.event(id, None).unwrap().input.calendar_id, "work");
}

#[test]
fn a_write_while_the_server_is_away_is_a_temporary_error_and_changes_nothing() {
    let rig = Rig::new();
    let id = rig.server.add_event(timed());
    rig.server.set_down(true);
    // The calendars were never fetched, so even the check of the calendar has nothing to go on.
    assert!(matches!(rig.core.save_event(None, input()), Err(Error::Temporary { .. })));
    assert!(matches!(rig.core.delete_event(id.clone(), None, vec![]), Err(Error::Temporary { .. })));
    assert!(matches!(rig.core.respond_to_event(id.clone(), "accepted".into()), Err(Error::Temporary { .. })));
    assert!(matches!(rig.core.set_task_done(id.clone(), true), Err(Error::Temporary { .. })));
    assert!(matches!(rig.core.event(id.clone(), None), Err(Error::Temporary { .. })));
    rig.server.set_down(false);
    assert_eq!(rig.server.events().len(), 1);
    assert_eq!(rig.server.event(&id).unwrap()["title"], "Timed");
}

// ---- what a strict review found ----------------------------------------------------------

#[test]
fn a_write_after_someone_else_changed_the_event_is_made_from_a_fresh_read() {
    let rig = Rig::new();
    let id = rig.server.add_event(timed());
    let mut edited = rig.core.event(id.clone(), None).unwrap().input;
    edited.title = "Mine".into();
    // Another client adds something between our read and our write: the first write is refused.
    rig.server.change_event_after_next_get(&id, "x-theirs", json!("kept"));
    rig.server.reset_request_counts();
    rig.core.save_event(Some(id.clone()), edited).unwrap();
    let stored = rig.server.event(&id).unwrap();
    assert_eq!((stored["title"].as_str(), stored["x-theirs"].as_str()), (Some("Mine"), Some("kept")));
    assert_eq!((rig.server.request_count("CalendarEvent/get"), rig.server.request_count("CalendarEvent/set")), (2, 2));

    // A map that is set whole must not wipe out what another client put in it: here an occurrence they deleted.
    let series = rig.server.add_event(daily());
    rig.server.change_event_after_next_get(
        &series,
        "recurrenceOverrides",
        json!({"2026-11-18T08:00:00": {"excluded": true}}),
    );
    assert_eq!(
        rig.core.delete_event(series.clone(), Some("2026-11-19T08:00:00".into()), vec![]).unwrap(),
        DeleteOutcome::Deleted
    );
    assert_eq!(
        rig.server.event(&series).unwrap()["recurrenceOverrides"],
        json!({"2026-11-18T08:00:00": {"excluded": true}, "2026-11-19T08:00:00": {"excluded": true}})
    );
}

#[test]
fn a_second_clash_is_a_temporary_error_and_writes_nothing() {
    let rig = Rig::new();
    let id = rig.server.add_event(timed());
    let mut edited = rig.core.event(id.clone(), None).unwrap().input;
    edited.title = "Mine".into();
    rig.server.change_event_after_next_get(&id, "x-theirs", json!("One"));
    rig.server.change_event_after_next_get(&id, "x-theirs", json!("Two"));
    assert!(matches!(rig.core.save_event(Some(id.clone()), edited.clone()), Err(Error::Temporary { .. })));
    let stored = rig.server.event(&id).unwrap();
    assert_eq!((stored["title"].as_str(), stored["x-theirs"].as_str()), (Some("Timed"), Some("Two")));
    // Once the other client is quiet the same save goes through.
    rig.core.save_event(Some(id.clone()), edited).unwrap();
    assert_eq!(rig.server.event(&id).unwrap()["title"], "Mine");
    // The same for the other writes.
    let task = rig.server.add_event(task());
    rig.server.change_event_after_next_get(&task, "title", json!("a"));
    rig.server.change_event_after_next_get(&task, "title", json!("b"));
    assert!(matches!(rig.core.set_task_done(task, true), Err(Error::Temporary { .. })));
}

#[test]
fn an_event_in_two_calendars_stays_in_both_unless_its_calendar_is_changed() {
    let rig = Rig::new();
    rig.server.add_calendar("work", "Work", true, true);
    rig.server.add_calendar("other", "Other", true, true);
    let mut shared = timed();
    shared["calendarIds"] = json!({"cal1": true, "work": true});
    let id = rig.server.add_event(shared);
    let detail = rig.core.event(id.clone(), None).unwrap();
    rig.server.reset_request_counts();
    rig.core.save_event(Some(id.clone()), detail.input.clone()).unwrap();
    assert_eq!(rig.server.request_count("CalendarEvent/set"), 0);
    let mut renamed = detail.input.clone();
    renamed.title = "Renamed".into();
    rig.core.save_event(Some(id.clone()), renamed).unwrap();
    assert_eq!(rig.server.event(&id).unwrap()["calendarIds"], json!({"cal1": true, "work": true}));
    // Moved: the calendar the app shows (the first) is replaced, the other one stays.
    let moved = EventInput { calendar_id: "other".into(), ..detail.input };
    rig.core.save_event(Some(id.clone()), moved).unwrap();
    assert_eq!(rig.server.event(&id).unwrap()["calendarIds"], json!({"other": true, "work": true}));
}

#[test]
fn moving_a_series_keeps_its_deleted_and_changed_occurrences() {
    let rig = Rig::new();
    let mut series = daily();
    series["recurrenceOverrides"] = json!({
        "2026-11-17T08:00:00": {"excluded": true},
        "2026-11-18T08:00:00": {"title": "Daily (moved)", "start": "2026-11-18T11:15:00"},
    });
    let id = rig.server.add_event(series);
    let mut later = rig.core.event(id.clone(), None).unwrap().input;
    later.start = "2026-11-09T09:30:00".into();
    rig.core.save_event(Some(id.clone()), later).unwrap();
    assert_eq!(
        rig.server.event(&id).unwrap()["recurrenceOverrides"],
        json!({
            "2026-11-17T09:30:00": {"excluded": true},
            "2026-11-18T09:30:00": {"title": "Daily (moved)", "start": "2026-11-18T12:45:00"},
        })
    );
    let found: Vec<(String, String)> = rig
        .agenda("2026-11-16T00:00:00", "2026-11-20T00:00:00")
        .entries
        .iter()
        .map(|e| (local(e.starts_at), e.title.clone()))
        .collect();
    assert_eq!(
        found,
        [
            ("11-16T09:30".to_string(), "Daily".to_string()),
            ("11-18T12:45".to_string(), "Daily (moved)".to_string()),
            ("11-19T09:30".to_string(), "Daily".to_string()),
        ]
    );
}

#[test]
fn the_detail_of_one_occurrence_is_what_the_agenda_shows_for_it() {
    let rig = Rig::new();
    let mut series = daily();
    series["recurrenceOverrides"] = json!({
        "2026-11-17T08:00:00": {"title": "Retitled", "start": "2026-11-17T11:15:00", "duration": "PT2H"},
        "2026-11-19T08:00:00": {"excluded": true},
    });
    let id = rig.server.add_event(series);
    let agenda = rig.agenda("2026-11-16T00:00:00", "2026-11-21T00:00:00");
    for entry in &agenda.entries {
        let detail = rig.core.event(id.clone(), entry.recurrence_id.clone()).unwrap();
        assert_eq!(
            (detail.input.title.as_str(), local(entry.starts_at)),
            (entry.title.as_str(), {
                // The detail's start is local to the event's zone, which is the zone of this test.
                let (date, time) = detail.input.start.split_once('T').unwrap();
                format!("{}T{}", &date[5..], &time[..5])
            })
        );
    }
    let moved = rig.core.event(id.clone(), Some("2026-11-17T08:00:00".into())).unwrap();
    assert_eq!((moved.input.start.as_str(), moved.input.duration_secs), ("2026-11-17T11:15:00", 7200));
    assert_eq!(rig.core.event(id.clone(), None).unwrap().input.start, "2026-11-09T08:00:00");
    for rid in ["2026-11-19T08:00:00", "2026-11-17T09:00:00", "nonsense"] {
        assert!(matches!(rig.core.event(id.clone(), Some(rid.into())), Err(Error::Invalid { .. })), "{rid}");
    }
    let single = rig.server.add_event(timed());
    assert!(matches!(rig.core.event(single, Some("2026-11-16T10:00:00".into())), Err(Error::Invalid { .. })));
}

#[test]
fn an_event_stored_in_a_shape_the_app_would_not_write_can_still_be_edited() {
    let rig = Rig::new();
    let mut odd = timed();
    odd["timeZone"] = json!("Custom/Place");
    odd["useDefaultAlerts"] = json!(true);
    let id = rig.server.add_event(odd);
    let mut input = rig.core.event(id.clone(), None).unwrap().input;
    input.title = "Renamed".into();
    rig.core.save_event(Some(id.clone()), input.clone()).unwrap();
    assert_eq!(rig.server.event(&id).unwrap()["title"], "Renamed");
    // Taking the reminders off an event that has the server's default ones turns those off too.
    input.alert_minutes = vec![5];
    rig.core.save_event(Some(id.clone()), input.clone()).unwrap();
    assert_eq!(rig.server.event(&id).unwrap()["useDefaultAlerts"], false);
    // A zone that is changed is checked.
    input.time_zone = Some("Mars/Base".into());
    assert!(invalid(rig.core.save_event(Some(id), input)).contains("Mars/Base"));
}

#[test]
fn a_task_with_only_a_start_is_saved_without_gaining_a_due_time() {
    let rig = Rig::new();
    let id = rig.server.add_event(json!({"@type": "Task", "title": "Started", "start": "2026-11-17T09:00:00"}));
    let mut input = rig.core.event(id.clone(), None).unwrap().input;
    input.title = "Renamed".into();
    rig.core.save_event(Some(id.clone()), input).unwrap();
    let stored = rig.server.event(&id).unwrap();
    assert_eq!((stored["title"].as_str(), stored.get("due")), (Some("Renamed"), None));
}

#[test]
fn the_organizer_cannot_answer_their_own_invitation() {
    let rig = Rig::new();
    let mut mine = invitation();
    mine["participants"]["m"]["roles"] = json!({"attendee": true, "owner": true});
    mine["participants"]["o"]["roles"] = json!({"attendee": true});
    let id = rig.server.add_event(mine);
    assert!(invalid(rig.core.respond_to_event(id.clone(), "accepted".into())).contains("organise"));
    assert!(rig.server.scheduled_events().is_empty());
    assert_eq!(rig.server.event(&id).unwrap()["participants"]["m"]["participationStatus"], "needs-action");
}

fn organised_at(start: &str) -> Value {
    let mut mine = organised();
    mine["start"] = json!(start);
    mine
}

#[test]
fn past_meeting_update_and_delete_tell_nobody() {
    let rig = Rig::new();
    let past = rig.server.add_event(organised_at("2020-05-10T10:00:00"));
    let edited = retitled(&rig, &past);
    assert!(rig.core.event_update_guests(past.clone(), edited.clone()).unwrap().is_empty());
    rig.core.save_event_telling(past.clone(), edited, vec![]).unwrap();
    assert!(rig.server.scheduled_events().is_empty());
    assert_eq!(rig.server.event(&past).unwrap()["title"], "Retitled");

    // Moving a past meeting into the future asks and tells the guests.
    let mut moved = rig.core.event(past.clone(), None).unwrap().input;
    moved.start = "2099-05-10T10:00:00".into();
    let guests = rig.core.event_update_guests(past.clone(), moved.clone()).unwrap();
    assert_eq!(addresses(&guests), vec!["boss@example.test"]);

    // Moving a future meeting into the past also asks and tells the guests.
    let future = rig.server.add_event(organised_at("2099-05-10T10:00:00"));
    let mut back = rig.core.event(future.clone(), None).unwrap().input;
    back.start = "2020-05-10T10:00:00".into();
    assert_eq!(addresses(&rig.core.event_update_guests(future, back).unwrap()), vec!["boss@example.test"]);

    // A meeting that ended between the question and the save still saves cleanly without telling guests.
    let mut edited_again = rig.core.event(past.clone(), None).unwrap().input;
    edited_again.title = "Ended in between".into();
    rig.core.save_event_telling(past.clone(), edited_again, vec!["boss@example.test".into()]).unwrap();
    assert!(rig.server.scheduled_events().is_empty());
    assert_eq!(rig.server.event(&past).unwrap()["title"], "Ended in between");

    // Deleting a past meeting reports OrganiserPast and tells nobody.
    let past_info = rig.core.delete_role(past.clone(), None).unwrap();
    assert_eq!(past_info.role, DeleteRole::OrganiserPast);
    assert!(past_info.guests.is_empty());
    let past_roles = rig.core.delete_roles(vec![DeleteTarget { event_id: past.clone(), recurrence_id: None }]).unwrap();
    assert_eq!(past_roles[0].role, DeleteRole::OrganiserPast);
    assert!(past_roles[0].guests.is_empty());
    assert_eq!(rig.core.delete_event(past.clone(), None, vec![]).unwrap(), DeleteOutcome::Deleted);
    assert!(rig.server.scheduled_events().is_empty());
    assert!(rig.server.event(&past).is_none());
}

#[test]
fn past_series_and_past_occurrence_of_live_series_tell_nobody() {
    let rig = Rig::new();
    let mut ended = organised_at("2020-05-10T10:00:00");
    ended["recurrenceRule"] = json!({"@type": "RecurrenceRule", "frequency": "daily", "count": 3});
    let ended_id = rig.server.add_event(ended);
    let edited = retitled(&rig, &ended_id);
    assert!(rig.core.event_update_guests(ended_id.clone(), edited).unwrap().is_empty());
    assert_eq!(rig.core.delete_role(ended_id.clone(), None).unwrap().role, DeleteRole::OrganiserPast);
    assert_eq!(rig.core.delete_event(ended_id.clone(), None, vec![]).unwrap(), DeleteOutcome::Deleted);
    assert!(rig.server.scheduled_events().is_empty());

    let mut live = organised_at("2020-05-10T10:00:00");
    live["recurrenceRule"] = json!({"@type": "RecurrenceRule", "frequency": "weekly"});
    let live_id = rig.server.add_event(live);
    let info = rig.core.delete_role(live_id.clone(), Some("2020-05-10T10:00:00".into())).unwrap();
    assert_eq!(info.role, DeleteRole::Organiser);
    assert_eq!(addresses(&info.guests), vec!["boss@example.test"]);
    assert_eq!(info.occurrence_role, Some(DeleteRole::OrganiserPast));
    assert!(info.occurrence_guests.is_empty());
    // Deleting one past occurrence of a live series tells nobody.
    assert_eq!(
        rig.core.delete_event(live_id.clone(), Some("2020-05-10T10:00:00".into()), vec![]).unwrap(),
        DeleteOutcome::Deleted
    );
    assert!(rig.server.scheduled_events().is_empty());
    // Deleting the live series itself still tells the guests once agreed.
    assert_eq!(rig.core.delete_event(live_id.clone(), None, addresses(&info.guests)).unwrap(), DeleteOutcome::Deleted);
    assert_eq!(rig.server.scheduled_events(), vec![live_id]);
}

#[test]
fn past_batch_delete_tells_only_for_live_meetings() {
    let rig = Rig::new();
    let past = rig.server.add_event(organised_at("2020-05-10T10:00:00"));
    let live = rig.server.add_event(organised_at("2099-05-10T10:00:00"));
    let done = rig
        .core
        .delete_events(vec![
            EventDeletion {
                event_id: past.clone(),
                recurrence_id: None,
                agreed_guests: vec!["boss@example.test".into()],
            },
            EventDeletion {
                event_id: live.clone(),
                recurrence_id: None,
                agreed_guests: vec!["boss@example.test".into()],
            },
        ])
        .unwrap();
    assert_eq!((done.deleted, done.not_done), (2, 0));
    assert_eq!(rig.server.scheduled_events(), vec![live]);
    assert_eq!(done.undo.len(), 1, "the past meeting was deleted without telling guests and keeps an undo snapshot");
}

// ---- release review: delete guest confirmation & safe occurrence undo --------------------

#[test]
fn a_guest_added_between_question_and_delete_stops_single_series_and_occurrence() {
    let rig = Rig::new();
    let add_new_guest = |base: &Value| {
        let mut people = base["participants"].clone();
        people["x"] = json!({"@type": "Participant", "name": "New", "roles": {"attendee": true},
            "sendTo": {"imip": "mailto:new@example.test"}});
        people
    };

    // 1. Single event: guest added between lookup and delete (and even on a mid-delete state clash).
    let single = rig.server.add_event(organised());
    let asked = addresses(&rig.core.delete_role(single.clone(), None).unwrap().guests);
    assert_eq!(asked, vec!["boss@example.test"]);
    rig.server.change_event_after_next_get(&single, "participants", add_new_guest(&organised()));
    let outcome = rig.core.delete_event(single.clone(), None, asked.clone()).unwrap();
    match outcome {
        DeleteOutcome::GuestsChanged { guests } => {
            assert_eq!(addresses(&guests), vec!["boss@example.test", "new@example.test"]);
        }
        DeleteOutcome::Deleted => panic!("must not delete with an unagreed guest"),
    }
    assert!(rig.server.event(&single).is_some());
    assert!(rig.server.scheduled_events().is_empty());
    // Agreeing with the updated list deletes and notifies.
    assert_eq!(
        rig.core
            .delete_event(single.clone(), None, vec!["boss@example.test".into(), "new@example.test".into()])
            .unwrap(),
        DeleteOutcome::Deleted
    );
    assert!(rig.server.event(&single).is_none());
    assert_eq!(rig.server.scheduled_events(), vec![single]);

    // 2. Whole series: guest added between lookup and delete stops the delete.
    let mut series_obj = organised_at("2099-05-10T10:00:00");
    series_obj["recurrenceRule"] = json!({"@type": "RecurrenceRule", "frequency": "weekly"});
    let series = rig.server.add_event(series_obj.clone());
    let rid = "2099-05-17T10:00:00";
    let info = rig.core.delete_role(series.clone(), Some(rid.into())).unwrap();
    assert_eq!(addresses(&info.guests), vec!["boss@example.test"]);
    assert_eq!(addresses(&info.occurrence_guests), vec!["boss@example.test"]);
    rig.server.patch_event(&series, json!({"participants": add_new_guest(&series_obj)}));
    // Whole series delete blocked.
    let res = rig.core.delete_event(series.clone(), None, addresses(&info.guests)).unwrap();
    assert!(matches!(
        res,
        DeleteOutcome::GuestsChanged { ref guests } if addresses(guests) == vec!["boss@example.test", "new@example.test"]
    ));
    assert!(rig.server.event(&series).is_some());
    assert_eq!(rig.server.scheduled_events().len(), 1, "no new cancellation sent");
    // 3. One occurrence delete blocked too, and nothing excluded.
    let res = rig.core.delete_event(series.clone(), Some(rid.into()), addresses(&info.occurrence_guests)).unwrap();
    assert!(matches!(
        res,
        DeleteOutcome::GuestsChanged { ref guests } if addresses(guests) == vec!["boss@example.test", "new@example.test"]
    ));
    assert!(rig.server.event(&series).unwrap().get("recurrenceOverrides").is_none());
    assert_eq!(rig.server.scheduled_events().len(), 1, "no new cancellation sent");
    // Agreeing to both guests lets the occurrence delete proceed.
    assert_eq!(
        rig.core
            .delete_event(
                series.clone(),
                Some(rid.into()),
                vec!["boss@example.test".into(), "new@example.test".into()],
            )
            .unwrap(),
        DeleteOutcome::Deleted
    );
    assert_eq!(rig.server.event(&series).unwrap()["recurrenceOverrides"][rid], json!({"excluded": true}));
    assert_eq!(rig.server.scheduled_events().len(), 2);
}

#[test]
fn a_guest_added_stops_only_that_event_in_a_batch_delete() {
    let rig = Rig::new();
    let plain = rig.server.add_event(timed());
    let mut series_obj = organised_at("2099-05-10T10:00:00");
    series_obj["recurrenceRule"] = json!({"@type": "RecurrenceRule", "frequency": "weekly"});
    let series = rig.server.add_event(series_obj.clone());
    let meeting = rig.server.add_event(organised());
    let rid = "2099-05-17T10:00:00";

    // Add an unagreed guest to `meeting` and mid-delete to `series`.
    let mut people = organised()["participants"].clone();
    people["x"] = json!({"@type": "Participant", "name": "New", "roles": {"attendee": true},
        "sendTo": {"imip": "mailto:new@example.test"}});
    rig.server.patch_event(&meeting, json!({"participants": people.clone()}));
    rig.server.change_event_after_next_get(&series, "participants", people);

    let done = rig
        .core
        .delete_events(vec![
            EventDeletion {
                event_id: meeting.clone(),
                recurrence_id: None,
                agreed_guests: vec!["boss@example.test".into()],
            },
            EventDeletion {
                event_id: series.clone(),
                recurrence_id: Some(rid.into()),
                agreed_guests: vec!["boss@example.test".into()],
            },
            EventDeletion { event_id: plain.clone(), recurrence_id: None, agreed_guests: vec![] },
        ])
        .unwrap();
    assert_eq!((done.deleted, done.not_done), (1, 2));
    assert_eq!(done.deleted_ids, vec![plain.clone()]);
    assert!(rig.server.event(&plain).is_none());
    assert!(rig.server.event(&meeting).is_some(), "event with unagreed guest is left alone");
    assert!(rig.server.event(&series).unwrap().get("recurrenceOverrides").is_none(), "occurrence left alone");
    assert!(rig.server.scheduled_events().is_empty(), "nobody told");
}

#[test]
fn a_removed_guest_does_not_block_delete() {
    let rig = Rig::new();
    let mut two = organised();
    two["participants"]["c"] = json!({"@type": "Participant", "name": "Carol", "roles": {"attendee": true},
        "sendTo": {"imip": "mailto:carol@example.test"}});
    let id = rig.server.add_event(two.clone());
    let asked = addresses(&rig.core.delete_role(id.clone(), None).unwrap().guests);
    assert_eq!(asked, vec!["boss@example.test", "carol@example.test"]);

    // Carol is removed before the delete: Boss still gets told without asking again.
    rig.server.patch_event(&id, json!({"participants": organised()["participants"]}));
    assert_eq!(rig.core.delete_event(id.clone(), None, asked).unwrap(), DeleteOutcome::Deleted);
    assert!(rig.server.event(&id).is_none());
    assert_eq!(rig.server.scheduled_events(), vec![id]);

    // All guests removed: deletes quietly without asking again or sending scheduling messages.
    let solo_now = rig.server.add_event(organised());
    let asked = addresses(&rig.core.delete_role(solo_now.clone(), None).unwrap().guests);
    let mut only_me = organised()["participants"].clone();
    only_me.as_object_mut().unwrap().remove("o");
    rig.server.patch_event(&solo_now, json!({"participants": only_me}));
    assert_eq!(rig.core.delete_event(solo_now.clone(), None, asked).unwrap(), DeleteOutcome::Deleted);
    assert!(rig.server.event(&solo_now).is_none());
    assert_eq!(rig.server.scheduled_events().len(), 1, "no scheduling message when no guests left");
}

#[test]
fn a_lookup_failure_reports_unknown_and_blocks_deleting_events_with_guests() {
    let rig = Rig::new();
    let meeting = rig.server.add_event(organised());
    let alone = rig.server.add_event(timed());
    let rid = Some("2099-11-20T10:00:00".into());

    // Identity lookup fails: an event with participants is Unknown (and delete refuses); a solo event is Alone.
    rig.server.set_calendar_identities_fail(true);
    let info = rig.core.delete_role(meeting.clone(), rid.clone()).unwrap();
    assert_eq!((info.role, info.occurrence_role), (DeleteRole::Unknown, Some(DeleteRole::Unknown)));
    assert!(info.guests.is_empty() && info.occurrence_guests.is_empty());
    let batch = rig
        .core
        .delete_roles(vec![
            DeleteTarget { event_id: meeting.clone(), recurrence_id: None },
            DeleteTarget { event_id: alone.clone(), recurrence_id: None },
        ])
        .unwrap();
    assert_eq!(batch[0].role, DeleteRole::Unknown);
    assert_eq!(batch[1].role, DeleteRole::Alone);
    assert!(rig.core.delete_event(meeting.clone(), None, vec![]).is_err());
    assert!(rig.server.event(&meeting).is_some());
    assert!(rig.server.scheduled_events().is_empty());
    rig.server.set_calendar_identities_fail(false);

    // Server down: lookup returns Unknown, nothing deleted.
    rig.server.set_down(true);
    let down = rig.core.delete_role(meeting.clone(), None).unwrap();
    assert_eq!(down.role, DeleteRole::Unknown);
    assert!(down.guests.is_empty());
    rig.server.set_down(false);
    assert!(rig.server.event(&meeting).is_some());
}

#[test]
fn a_refused_read_is_never_taken_for_a_deleted_event() {
    let rig = Rig::new();
    let event = rig.server.add_event(timed());
    rig.server.fail_event_gets(true);
    assert_eq!(rig.core.delete_role(event.clone(), None).unwrap().role, DeleteRole::Unknown);
    let target = DeleteTarget { event_id: event.clone(), recurrence_id: None };
    assert_eq!(rig.core.delete_roles(vec![target]).unwrap()[0].role, DeleteRole::Unknown);
    assert!(rig.core.delete_event(event.clone(), None, vec![]).is_err());
    let item = EventDeletion { event_id: event.clone(), recurrence_id: None, agreed_guests: vec![] };
    let done = rig.core.delete_events(vec![item.clone()]).unwrap();
    assert_eq!((done.deleted, done.not_done), (0, 1));
    assert!(rig.server.event(&event).is_some());

    // One the server really does not have any more is as good as deleted.
    rig.server.fail_event_gets(false);
    rig.server.remove_event(&event);
    assert_eq!(rig.core.delete_event(event, None, vec![]).unwrap(), DeleteOutcome::Deleted);
    assert_eq!(rig.core.delete_events(vec![item]).unwrap().deleted, 1);
}

#[test]
fn undo_puts_back_an_occurrence_whose_exclusion_the_server_wrote_more_into() {
    let rig = Rig::new();
    let mut series_obj = daily();
    let rid = "2026-11-18T08:00:00";
    series_obj["recurrenceOverrides"] = json!({rid: {"title": "Mine"}});
    let series = rig.server.add_event(series_obj);
    let item = EventDeletion { event_id: series.clone(), recurrence_id: Some(rid.into()), agreed_guests: vec![] };
    let done = rig.core.delete_events(vec![item]).unwrap();
    rig.server.patch_event(&series, json!({"recurrenceOverrides": {rid: {"excluded": true, "sequence": 2}}}));
    assert_eq!(rig.core.restore_events(done.undo).unwrap(), 0);
    assert_eq!(rig.server.event(&series).unwrap()["recurrenceOverrides"][rid], json!({"title": "Mine"}));
}

#[test]
fn past_occurrence_of_running_series_in_batch_roles_and_delete() {
    let rig = Rig::new();
    let mut live = organised_at("2020-05-10T10:00:00");
    live["recurrenceRule"] = json!({"@type": "RecurrenceRule", "frequency": "weekly"});
    let series = rig.server.add_event(live);
    let past_rid = "2020-05-10T10:00:00";
    let future_rid = "2099-05-10T10:00:00";

    // Looking up series + past occurrence + future occurrence returns distinct roles and guests in one batch.
    rig.server.reset_request_counts();
    let roles = rig
        .core
        .delete_roles(vec![
            DeleteTarget { event_id: series.clone(), recurrence_id: None },
            DeleteTarget { event_id: series.clone(), recurrence_id: Some(past_rid.into()) },
            DeleteTarget { event_id: series.clone(), recurrence_id: Some(future_rid.into()) },
        ])
        .unwrap();
    assert_eq!(rig.server.request_count("CalendarEvent/get"), 1, "fetched once for all targets of the same event");
    assert_eq!(roles[0].role, DeleteRole::Organiser);
    assert_eq!(addresses(&roles[0].guests), vec!["boss@example.test"]);
    assert_eq!(roles[1].role, DeleteRole::OrganiserPast);
    assert!(roles[1].guests.is_empty());
    assert_eq!(roles[2].role, DeleteRole::Organiser);
    assert_eq!(addresses(&roles[2].guests), vec!["boss@example.test"]);

    // Deleting only the past occurrence sends nothing and offers Undo; deleting the future one tells Boss with no Undo.
    let done = rig
        .core
        .delete_events(vec![
            EventDeletion { event_id: series.clone(), recurrence_id: Some(past_rid.into()), agreed_guests: vec![] },
            EventDeletion {
                event_id: series.clone(),
                recurrence_id: Some(future_rid.into()),
                agreed_guests: vec!["boss@example.test".into()],
            },
        ])
        .unwrap();
    assert_eq!((done.deleted, done.not_done), (2, 0));
    assert_eq!(done.undo.len(), 1, "only the past occurrence keeps an undo snapshot");
    assert_eq!(rig.server.scheduled_events(), vec![series.clone()]);
    assert_eq!(rig.core.restore_events(done.undo).unwrap(), 0);
    let overrides = rig.server.event(&series).unwrap()["recurrenceOverrides"].clone();
    assert!(overrides.get(past_rid).is_none(), "past occurrence restored: {overrides}");
    assert_eq!(overrides[future_rid], json!({"excluded": true}));
}

#[test]
fn batch_occurrence_undo_snapshot_comes_from_the_same_read_as_the_write() {
    let rig = Rig::new();
    let mut series_obj = daily();
    let rid = "2026-11-18T08:00:00";
    series_obj["recurrenceOverrides"] = json!({rid: {"title": "Before clash"}});
    let series = rig.server.add_event(series_obj);

    // Another client edits the occurrence's override right after our first read: the write clashes
    // on ifInState, retries on a fresh read, and its Undo snapshot must capture "After clash".
    rig.server.change_event_after_next_get(&series, "recurrenceOverrides", json!({rid: {"title": "After clash"}}));
    let done = rig
        .core
        .delete_events(vec![EventDeletion {
            event_id: series.clone(),
            recurrence_id: Some(rid.into()),
            agreed_guests: vec![],
        }])
        .unwrap();
    assert_eq!((done.deleted, done.undo.len()), (1, 1));
    assert_eq!(rig.core.restore_events(done.undo).unwrap(), 0);
    assert_eq!(rig.server.event(&series).unwrap()["recurrenceOverrides"][rid], json!({"title": "After clash"}));
}

#[test]
fn undo_of_a_deleted_occurrence_leaves_it_alone_when_changed_meanwhile() {
    let rig = Rig::new();
    let mut series_obj = daily();
    let rid_a = "2026-11-18T08:00:00";
    let rid_b = "2026-11-19T08:00:00";
    series_obj["recurrenceOverrides"] = json!({rid_a: {"title": "Old A"}, rid_b: {"title": "Old B"}});
    let series = rig.server.add_event(series_obj);

    let done = rig
        .core
        .delete_events(vec![
            EventDeletion { event_id: series.clone(), recurrence_id: Some(rid_a.into()), agreed_guests: vec![] },
            EventDeletion { event_id: series.clone(), recurrence_id: Some(rid_b.into()), agreed_guests: vec![] },
        ])
        .unwrap();
    assert_eq!(done.undo.len(), 2);

    // Someone elsewhere restores rid_a (removes its override) and edits rid_b to a new title.
    rig.server.patch_event(&series, json!({"recurrenceOverrides": {rid_b: {"title": "Edited elsewhere"}}}));
    rig.server.reset_request_counts();

    let failed = rig.core.restore_events(done.undo).unwrap();
    assert_eq!(failed, 2, "neither occurrence is still the deletion being undone");
    assert_eq!(rig.server.request_count("CalendarEvent/set"), 0, "nothing written over the changed overrides");
    assert_eq!(
        rig.server.event(&series).unwrap()["recurrenceOverrides"],
        json!({rid_b: {"title": "Edited elsewhere"}})
    );
}
