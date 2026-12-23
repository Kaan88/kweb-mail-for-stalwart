//! The device calendar and a calendar that another client fills from a subscription: read-only on the phone from the
//! next run on, what waited there put back, nothing deleted on the server, and writable again once it leaves the list.

use super::*;
use crate::support::MetadataAnswer;

/// A server with the metadata, the user's calendar and `feed`, not subscribed yet.
fn rig() -> Rig {
    Rig::with(|server| {
        server.subscribe_calendars(&[]);
        server.add_calendar("feed", "Holidays", true, true);
    })
}

fn in_feed(title: &str) -> Value {
    let mut event = plain(title);
    event["calendarIds"] = json!({ "feed": true });
    event
}

fn access(rig: &Rig, calendar: &str) -> i32 {
    rig.fake.calendars().iter().find(|c| c.sync_id == sid(calendar)).unwrap().access
}

#[test]
fn a_calendar_that_turns_read_only_puts_back_what_waited_and_is_writable_again_when_it_leaves_the_list() {
    let rig = rig();
    let [edited, deleted, moved_out, gone] =
        ["Edited", "Deleted", "Moved", "Moved and deleted"].map(|t| rig.server.add_event(in_feed(t)));
    let moved_in = rig.server.add_event(plain("Mine"));
    rig.sync();
    assert_eq!(access(&rig, "feed"), 700);
    let before = rig.server.events();

    rig.server.subscribe_calendars(&["feed", "nothing"]);
    rig.fake.edit(&sid(&edited), |r| r.title = "Edited here".into());
    rig.fake.delete(&sid(&deleted));
    rig.fake.edit(&sid(&moved_out), |r| r.calendar_sync_id = sid("cal1"));
    rig.fake.edit(&sid(&gone), |r| r.calendar_sync_id = sid("cal1"));
    rig.fake.delete(&sid(&gone));
    rig.fake.edit(&sid(&moved_in), |r| r.calendar_sync_id = sid("feed"));
    rig.fake.add("feed", "New here", 1_795_165_200_000);
    let report = rig.sync();
    assert_eq!(report.outcome, DeviceSyncOutcome::Done);
    assert_eq!((report.uploaded, report.created, report.destroyed, report.waiting), (0, 0, 0, 0), "{report:?}");
    assert_eq!((access(&rig, "feed"), access(&rig, "cal1")), (200, 700));
    assert_eq!(rig.server.events(), before, "the server's calendar is as it was");
    assert_eq!(rig.server.request_count("CalendarEvent/set"), 0);
    assert_eq!(rig.fake.titles(), ["Deleted", "Edited", "Mine", "Moved", "Moved and deleted"]);
    assert!(rig.fake.rows().iter().all(|r| !r.dirty && !r.deleted));
    for id in [&edited, &deleted, &moved_out, &gone] {
        assert_eq!(rig.fake.row(&sid(id)).calendar_sync_id, sid("feed"));
    }
    assert_eq!(rig.fake.row(&sid(&moved_in)).calendar_sync_id, sid("cal1"));

    // A refresh of the subscription still comes through.
    rig.server.patch_event(&edited, json!({ "title": "From the feed" }));
    rig.sync();
    assert_eq!(rig.fake.row(&sid(&edited)).title, "From the feed");

    // While the server cannot say, the calendar stays read-only.
    rig.server.metadata(|m| m.answer = MetadataAnswer::Fails);
    rig.fake.edit(&sid(&edited), |r| r.title = "Edited here".into());
    rig.sync();
    assert_eq!(access(&rig, "feed"), 200);
    assert_eq!(rig.fake.row(&sid(&edited)).title, "From the feed");
    rig.server.metadata(|m| m.answer = MetadataAnswer::Given);

    rig.server.subscribe_calendars(&[]);
    rig.sync();
    assert_eq!(access(&rig, "feed"), 700);
    rig.fake.edit(&sid(&edited), |r| r.title = "Edited here".into());
    rig.fake.delete(&sid(&deleted));
    let report = rig.sync();
    assert_eq!((report.uploaded, report.destroyed), (1, 1));
    assert_eq!(rig.server.event(&edited).unwrap()["title"], "Edited here");
    assert!(rig.server.event(&deleted).is_none());
}

#[test]
fn many_deletions_waiting_in_a_subscribed_calendar_do_not_trip_the_guard() {
    let rig = rig();
    let ids: Vec<String> = (0..60).map(|n| rig.server.add_event(in_feed(&format!("E{n}")))).collect();
    let own = rig.server.add_event(plain("Mine"));
    rig.sync();
    rig.server.subscribe_calendars(&["feed"]);
    for (n, id) in ids[..55].iter().enumerate() {
        // Some were moved out on the phone first: they are the subscription's all the same.
        if n % 2 == 0 {
            rig.fake.edit(&sid(id), |r| r.calendar_sync_id = sid("cal1"));
        }
        rig.fake.delete(&sid(id));
    }
    rig.fake.delete(&sid(&own));
    let report = rig.sync();
    assert_eq!(report.outcome, DeviceSyncOutcome::Done);
    assert_eq!((report.held_back, report.reverted, report.destroyed), (0, 55, 1));
    assert_eq!(rig.server.events().len(), 60);
    assert!(rig.server.event(&own).is_none(), "a deletion in the user's own calendar goes up as ever");
    assert_eq!(rig.fake.rows().len(), 60);
    assert!(rig.fake.rows().iter().all(|r| !r.dirty && !r.deleted && r.calendar_sync_id == sid("feed")));
}
