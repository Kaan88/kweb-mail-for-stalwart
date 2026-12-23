//! Calendars another client fills from a subscription, through the `Core` object: which calendars count, what happens
//! when the server cannot say, and that every write into one is refused before anything is sent.

use std::time::{Duration, Instant};

use super::*;
use crate::support::{MetadataAnswer, FEED_MIRRORS, SHARED_ACCOUNT};

const LINE: &str = "This calendar is filled from a subscription, so it can only be read here.";

/// The user's calendar and `feed` ("Holidays"), which the user may write as far as the server is concerned.
fn rig() -> Rig {
    let rig = Rig::new();
    rig.server.add_calendar("feed", "Holidays", true, true);
    rig
}

/// The same with `feed` filled from a subscription, and known to be.
fn subscribed() -> Rig {
    let rig = rig();
    rig.server.subscribe_calendars(&["feed"]);
    rig.core.calendars().unwrap();
    rig
}

fn in_feed(mut event: Value) -> Value {
    event["calendarIds"] = json!({ "feed": true });
    event
}

/// The calendars that can only be read, by id; each says that a subscription is why.
fn read_only(core: &Core) -> Vec<String> {
    let calendars = core.calendars().unwrap();
    assert!(calendars.iter().all(|c| c.may_write != c.from_subscription), "{calendars:?}");
    calendars.into_iter().filter(|c| !c.may_write).map(|c| c.id).collect()
}

#[test]
fn a_subscribed_calendar_is_read_only_until_it_leaves_the_list_and_one_small_request_says_so() {
    let rig = rig();
    let id = rig.server.add_event(in_feed(timed()));
    // An id that is no calendar of the user's (any more) says nothing.
    rig.server.subscribe_calendars(&["gone", "feed"]);
    assert_eq!(read_only(&rig.core), ["feed"]);
    assert_eq!(rig.server.metadata_requests(), 1);

    // The agenda of the same refresh and an entry that is opened ask nothing more.
    assert_eq!(rig.week().len(), 1);
    let detail = rig.core.event(id.clone(), None).unwrap();
    assert!(!detail.may_write && detail.from_subscription);
    assert_eq!(rig.server.metadata_requests(), 1);
    let own = rig.server.add_event(timed());
    let detail = rig.core.event(own, None).unwrap();
    assert!(detail.may_write && !detail.from_subscription);

    // The last subscription goes, and the entry with it.
    rig.server.subscribe_calendars(&[]);
    assert!(read_only(&rig.core).is_empty());
    assert_eq!(rig.server.metadata_requests(), 2);
    let detail = rig.core.event(id.clone(), None).unwrap();
    assert!(detail.may_write && !detail.from_subscription);
    rig.core.save_event(Some(id), EventInput { title: "Mine now".into(), ..detail.input }).unwrap();
}

#[test]
fn a_server_without_the_metadata_is_not_asked() {
    let rig = rig();
    assert!(read_only(&rig.core).is_empty());
    rig.core.save_event(None, EventInput { calendar_id: "feed".into(), ..input() }).unwrap();
    assert_eq!(rig.server.request_count("Mailbox/get"), 0);
}

#[test]
fn an_answer_that_does_not_say_changes_nothing_and_never_fails_the_calendar() {
    type Break = fn(&MockServer);
    let breaks: [(&str, Break); 6] = [
        ("status 500", |s| s.metadata(|m| m.answer = MetadataAnswer::Fails)),
        ("refused", |s| s.metadata(|m| m.answer = MetadataAnswer::Refused)),
        ("left out", |s| s.metadata(|m| m.answer = MetadataAnswer::LeftOut)),
        ("not a list", |s| s.metadata(|m| m.mirrors = Some(json!({ "ids": "feed" })))),
        ("no ids", |s| s.metadata(|m| m.mirrors = Some(json!({ "calendars": ["feed"] })))),
        ("text", |s| s.metadata(|m| m.mirrors = Some(json!("feed")))),
    ];
    for (what, broken) in breaks {
        // Nothing known yet: every calendar as the server's rights say.
        let rig = rig();
        broken(&rig.server);
        assert!(read_only(&rig.core).is_empty(), "{what}");
        assert_eq!(rig.server.metadata_requests(), 1, "{what}");
        // Not asked at every look while it cannot say.
        assert!(!rig.agenda("2026-11-16T00:00:00", "2026-11-23T00:00:00").from_cache);
        rig.core.calendars().unwrap();
        assert_eq!(rig.server.metadata_requests(), 1, "{what}");

        // A list read before stays in force.
        let rig = subscribed();
        broken(&rig.server);
        assert_eq!(read_only(&rig.core), ["feed"], "{what}");
        assert_eq!(rig.server.metadata_requests(), 2, "{what}: it was asked");
        let made = rig.core.save_event(None, EventInput { calendar_id: "feed".into(), ..input() });
        assert_eq!(invalid(made), LINE, "{what}");
    }
}

#[test]
fn the_list_as_a_bare_array_and_odd_entries_in_it_are_read() {
    let rig = rig();
    rig.server.metadata(|m| m.mirrors = Some(json!([7, null, "feed", " "])));
    assert_eq!(read_only(&rig.core), ["feed"], "{FEED_MIRRORS}");
}

#[test]
fn the_calendars_do_not_wait_long_for_the_list() {
    let rig = subscribed();
    rig.server.metadata(|m| m.answer = MetadataAnswer::After(Duration::from_secs(60)));
    let start = Instant::now();
    assert_eq!(read_only(&rig.core), ["feed"]);
    assert!(start.elapsed() < Duration::from_secs(20), "{:?}", start.elapsed());
}

#[test]
fn the_list_holds_after_a_restart_and_offline() {
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
    let server = rt.block_on(MockServer::start());
    server.add_calendar("feed", "Holidays", true, true);
    server.subscribe_calendars(&["feed"]);
    let id = server.add_event(in_feed(timed()));
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cache.db").to_string_lossy().into_owned();
    let secrets = Arc::new(MemorySecrets::default());
    let core = Core::new(path.clone(), secrets.clone()).unwrap();
    let url = core.begin_sign_in_with_redirect(server.url(), "ovh.kweb.mail:/oauth/callback".into()).unwrap();
    core.complete_sign_in(server.authorize(&url).unwrap()).unwrap();
    assert_eq!(read_only(&core), ["feed"]);
    drop(core);

    // Without the server the calendars come from the cache, still read-only.
    server.set_down(true);
    let core = Core::new(path.clone(), secrets.clone()).unwrap();
    assert_eq!(read_only(&core), ["feed"]);
    drop(core);
    server.set_down(false);

    // The server is back but cannot say: a write that comes first is refused, and the calendar stays read-only.
    server.metadata(|m| m.answer = MetadataAnswer::Fails);
    let core = Core::new(path, secrets).unwrap();
    assert_eq!(invalid(core.delete_event(id.clone(), None)), LINE);
    assert_eq!(read_only(&core), ["feed"]);
    assert!(server.event(&id).is_some());
}

#[test]
fn every_kind_of_write_is_refused_before_it_is_sent() {
    let rig = subscribed();
    let own = rig.server.add_event(timed());
    let [event, series, task, invite] =
        [timed(), daily(), task(), invitation()].map(|e| rig.server.add_event(in_feed(e)));
    let before = rig.server.events();
    let core = &rig.core;
    let into_feed = |i: EventInput| EventInput { calendar_id: "feed".into(), ..i };
    let read = |id: &str| core.event(id.to_string(), None).unwrap().input;

    // New ones, and an own entry moved in.
    assert_eq!(invalid(core.save_event(None, into_feed(input()))), LINE);
    let new_task = EventInput { is_task: true, duration_secs: 0, ..input() };
    assert_eq!(invalid(core.save_event(None, into_feed(new_task))), LINE);
    assert_eq!(invalid(core.save_event(Some(own.clone()), into_feed(read(&own)))), LINE);
    // An edit, with and without telling guests, and a move out.
    let edited = |id: &str| EventInput { title: "Changed".into(), ..read(id) };
    assert_eq!(invalid(core.save_event(Some(event.clone()), edited(&event))), LINE);
    assert_eq!(invalid(core.save_event_telling(event.clone(), edited(&event), vec![])), LINE);
    let out = EventInput { calendar_id: "cal1".into(), ..read(&event) };
    assert_eq!(invalid(core.save_event(Some(event.clone()), out)), LINE);
    // Deletes: whole, one occurrence, several at once.
    assert_eq!(invalid(core.delete_event(event.clone(), None)), LINE);
    assert_eq!(invalid(core.delete_event(series.clone(), Some("2026-11-18T08:00:00".into()))), LINE);
    let item = |id: &str, rid: Option<&str>| EventDeletion {
        event_id: id.into(),
        recurrence_id: rid.map(str::to_string),
        notify_guests: false,
    };
    for one in [item(&event, None), item(&series, Some("2026-11-18T08:00:00"))] {
        let done = core.delete_events(vec![one]).unwrap();
        assert_eq!((done.deleted, done.not_done, done.undo.len()), (0, 1, 0));
    }
    // Answers and tasks.
    assert_eq!(invalid(core.respond_to_event(invite, "accepted".into())), LINE);
    assert_eq!(invalid(core.set_task_done(task.clone(), true)), LINE);
    assert_eq!(invalid(core.move_task_due(task, "2026-11-20T17:00:00".into())), LINE);

    assert_eq!(rig.server.request_count("CalendarEvent/set"), 0, "nothing was sent");
    assert_eq!(rig.server.events(), before);
    assert_eq!(rig.server.request_count("Mailbox/set"), 0);
    // The user's own calendar is as writable as ever.
    core.save_event(Some(own.clone()), edited(&own)).unwrap();
    core.delete_event(own, None).unwrap();
}

#[test]
fn an_undo_does_not_put_entries_back_into_a_calendar_that_turned_read_only() {
    let rig = rig();
    rig.server.subscribe_calendars(&[]);
    let id = rig.server.add_event(in_feed(timed()));
    let done = rig
        .core
        .delete_events(vec![EventDeletion { event_id: id, recurrence_id: None, notify_guests: false }])
        .unwrap();
    assert_eq!(done.undo.len(), 1);
    rig.server.subscribe_calendars(&["feed"]);
    rig.core.calendars().unwrap();
    assert_eq!(rig.core.restore_events(done.undo).unwrap(), 1, "one could not be put back");
    assert!(rig.server.events().is_empty());
}

#[test]
fn a_write_before_the_calendars_were_ever_read_asks_first() {
    let rig = rig();
    let id = rig.server.add_event(in_feed(timed()));
    rig.server.subscribe_calendars(&["feed"]);
    assert_eq!(invalid(rig.core.delete_event(id.clone(), None)), LINE);
    assert!(rig.server.event(&id).is_some());
    assert_eq!(rig.server.metadata_requests(), 1);
}

#[test]
fn an_entry_that_is_also_in_a_subscribed_calendar_can_only_be_read() {
    let rig = subscribed();
    let mut both = timed();
    both["calendarIds"] = json!({ "cal1": true, "feed": true });
    let id = rig.server.add_event(both);
    let detail = rig.core.event(id.clone(), None).unwrap();
    assert!(!detail.may_write && detail.from_subscription);
    assert_eq!(invalid(rig.core.delete_event(id, None)), LINE);
}

#[test]
fn a_shared_calendar_with_the_same_id_is_not_meant() {
    let rig = rig();
    rig.server.sharing(|s| {
        s.share_calendars(SHARED_ACCOUNT);
        s.calendar(SHARED_ACCOUNT).add_calendar("cal1", "Team calendar", true, true);
    });
    rig.server.subscribe_calendars(&["cal1"]);
    assert_eq!(read_only(&rig.core), ["cal1"]);
    let asked = rig.server.metadata_requests();

    let shared = rig.core.shared_calendars(SHARED_ACCOUNT.into()).unwrap();
    assert!(shared.iter().all(|c| c.may_write && !c.from_subscription), "{shared:?}");
    let id = rig.core.shared_save_event(SHARED_ACCOUNT.into(), None, input()).unwrap();
    assert!(rig.core.shared_event(SHARED_ACCOUNT.into(), id.clone(), None).unwrap().may_write);
    rig.core.shared_delete_event(SHARED_ACCOUNT.into(), id, None).unwrap();
    assert_eq!(rig.server.metadata_requests(), asked, "nothing is asked for a shared account");
}
