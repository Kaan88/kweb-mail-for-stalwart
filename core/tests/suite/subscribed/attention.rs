//! What a finding offers for entries of a calendar that is filled from a subscription: nothing that changes them.

use super::*;
use kweb_core::attention::PhoneAction;

fn changes(rig: &Rig) -> usize {
    let changing = |a: &&PhoneAction| {
        matches!(
            a,
            PhoneAction::MoveEvent { .. }
                | PhoneAction::FindSlot { .. }
                | PhoneAction::Respond { .. }
                | PhoneAction::MarkDone { .. }
                | PhoneAction::MoveToday { .. }
        )
    };
    [AttentionPlace::Calendar, AttentionPlace::Tasks]
        .into_iter()
        .flat_map(|place| rig.core.attention_findings(place, ZONE.into(), now(), true).unwrap())
        .map(|f| f.phone.iter().filter(changing).count())
        .sum()
}

fn rig(subscribed: bool) -> Rig {
    let rig = Rig::new();
    rig.server.add_calendar("feed", "Holidays", true, true);
    let feed = |mut e: Value| {
        e["calendarIds"] = json!({ "feed": true });
        e
    };
    rig.server.add_event(feed(event("Dentist", "2026-11-19T14:00:00", 45, "Dr. Aksoy")));
    rig.server.add_event(feed(event("Standup", "2026-11-19T14:00:00", 30, "Room 2")));
    rig.server.add_event(feed(json!({"@type": "Task", "title": "Send invoice 0311", "due": "2026-11-16T00:00:00",
        "showWithoutTime": true, "timeZone": ZONE})));
    if subscribed {
        rig.server.subscribe_calendars(&["feed"]);
    }
    rig
}

#[test]
fn a_finding_offers_no_change_of_an_entry_that_can_only_be_read() {
    assert!(changes(&rig(false)) >= 3, "the same entries in an ordinary calendar");
    assert_eq!(changes(&rig(true)), 0);
}
