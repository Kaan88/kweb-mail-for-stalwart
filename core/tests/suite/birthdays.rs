//! Birthdays from the contacts against the mock server, through the `Core` object the way the app
//! uses it: read with the normal listing, answered from the cache alone, and kept out of
//! everything that is made of events.

use std::sync::Arc;

use crate::support::MockServer;
use kweb_core::{
    attention::AttentionPlace,
    birthdays::{AgendaBirthday, Birthday},
    ffi::Core,
    model::Contact,
    secrets::MemorySecrets,
    Error,
};
use serde_json::{json, Value};
use tokio::runtime::Runtime;

const ZONE: &str = "Europe/Istanbul";
const OWNER: &str = "sh1";
/// 2026-11-16T00:00:00Z.
const MONDAY: i64 = 1_794_787_200;

struct Rig {
    // Field order is drop order: the core goes first, the mock and its runtime last.
    core: Arc<Core>,
    server: MockServer,
    _rt: Runtime,
    dir: tempfile::TempDir,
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
        Rig { core, server, _rt: rt, dir }
    }

    /// The normal contacts pass: the whole listing.
    fn list(&self) {
        self.core.contacts(String::new()).unwrap();
    }

    fn week(&self) -> Vec<AgendaBirthday> {
        self.core.birthdays("2026-11-16".into(), "2026-11-23".into()).unwrap()
    }

    fn names(&self) -> Vec<String> {
        self.week().into_iter().map(|b| b.name).collect()
    }

    fn requests(&self) -> usize {
        ["ContactCard/query", "ContactCard/get", "AddressBook/get", "CalendarEvent/query", "CalendarEvent/get"]
            .iter()
            .map(|method| self.server.request_count(method))
            .sum()
    }
}

fn born(name: &str, date: Value) -> Value {
    json!({ "name": { "full": name }, "emails": { "e": { "address": "someone@example.org" } },
            "anniversaries": { "k1": { "@type": "Anniversary", "kind": "birth", "date": date } } })
}

#[test]
fn the_listing_brings_the_birthdays_and_the_agenda_asks_for_nothing_more() {
    let rig = Rig::new();
    let ann = rig.server.add_contact(born("Ann Example", json!({ "year": 1990, "month": 11, "day": 18 })));
    let bo = rig.server.add_contact(born("Bo Example", json!({ "@type": "PartialDate", "month": 11, "day": 17 })));
    let utc = json!({ "@type": "Timestamp", "utc": "1985-11-18T23:30:00Z" });
    let cy = rig.server.add_contact(born("Cy Example", utc));
    rig.server.add_contact(born("Only A Year", json!({ "year": 1990 })));
    rig.server.add_contact(born("Broken", json!({ "month": 11, "day": 31 })));
    rig.server.add_contact(json!({ "name": { "full": "None" } }));
    assert!(rig.week().is_empty(), "nothing is listed yet, and nothing is asked for it");
    assert_eq!(rig.requests(), 0);
    rig.list();

    let asked = rig.requests();
    let day = |id: &str, name: &str, date: &str, age| AgendaBirthday {
        contact_id: id.into(),
        name: name.into(),
        date: date.into(),
        age,
    };
    let expected = [
        day(&bo, "Bo Example", "2026-11-17", None),
        day(&ann, "Ann Example", "2026-11-18", Some(36)),
        day(&cy, "Cy Example", "2026-11-18", Some(41)),
    ];
    assert_eq!(rig.week(), expected);
    // Offline it is the same, and no call reaches the server either way.
    rig.server.set_down(true);
    assert_eq!(rig.week(), expected);
    assert_eq!(rig.core.contact_birthday(bo).unwrap(), Some(Birthday { year: None, month: 11, day: 17 }));
    rig.server.set_down(false);
    assert_eq!(rig.requests(), asked);
}

#[test]
fn a_changed_or_deleted_contact_takes_its_birthday_with_it() {
    let rig = Rig::new();
    let id = rig.server.add_contact(born("Ann Example", json!({ "month": 11, "day": 18 })));
    rig.list();
    // Changed elsewhere: opening the contact is enough.
    let moved = json!({ "k1": { "kind": "birth", "date": { "month": 11, "day": 20 } } });
    rig.server.set_contact_property(&id, "anniversaries", moved);
    rig.core.contact(id.clone()).unwrap();
    assert_eq!(rig.week()[0].date, "2026-11-20");
    assert_eq!(rig.core.contact_birthday(id.clone()).unwrap().map(|b| b.day), Some(20));
    rig.core.delete_contact(id.clone()).unwrap();
    assert!(rig.week().is_empty());
    assert_eq!(rig.core.contact_birthday(id).unwrap(), None);
}

#[test]
fn a_contact_saved_from_the_app_keeps_its_anniversaries_exactly() {
    let rig = Rig::new();
    let mut card = born("Ann Example", json!({ "@type": "PartialDate", "year": 1990, "month": 11, "day": 18 }));
    card["anniversaries"]["k1"]["place"] = json!({ "@type": "Address", "full": "Example Town" });
    card["anniversaries"]["k2"] =
        json!({ "kind": "wedding", "date": { "@type": "Timestamp", "utc": "2015-06-01T12:00:00Z" } });
    card["anniversaries"]["k3"] = json!({ "kind": "birth", "date": { "year": 1990, "calendarScale": "hebrew" } });
    let id = rig.server.add_contact(card);
    let before = rig.server.contact_card(&id).unwrap()["anniversaries"].clone();
    let mut contact = rig.core.contact(id.clone()).unwrap().contact;
    contact.name = "Ann Changed".into();
    contact.notes = "a note".into();
    contact.phones.push(kweb_core::model::Labeled { label: String::new(), value: "+1 555 0100".into() });
    rig.core.save_contact(Some(id.clone()), contact).unwrap();
    let after = rig.server.contact_card(&id).unwrap();
    assert_eq!(after["name"]["full"], "Ann Changed");
    assert_eq!(after["anniversaries"], before);
    // And the cache still has it, under the new name.
    let shown = rig.week();
    assert_eq!((shown[0].name.as_str(), shown[0].age), ("Ann Changed", Some(36)));
}

#[test]
fn a_shared_address_book_is_left_out() {
    let rig = Rig::new();
    rig.server.add_contact(born("Mine Example", json!({ "month": 11, "day": 18 })));
    let shared = rig.server.sharing(|s| {
        s.share_contacts(OWNER);
        s.contacts(OWNER).add_address_book("b", "Team contacts", true);
        let mut card = born("Shared Example", json!({ "month": 11, "day": 18 }));
        card["addressBookIds"] = json!({ "b": true });
        s.contacts(OWNER).add_contact(card)
    });
    rig.list();
    // Listed and opened, as the shared screens do.
    assert_eq!(rig.core.shared_contacts(OWNER.into(), String::new()).unwrap().len(), 1);
    assert_eq!(rig.core.shared_contact(OWNER.into(), shared).unwrap().contact.name, "Shared Example");
    assert_eq!(rig.names(), ["Mine Example"]);
}

#[test]
fn each_account_has_only_its_own_birthdays_and_signing_out_drops_them() {
    let (one, two) = (Rig::new(), Rig::new());
    one.server.add_contact(born("One Example", json!({ "month": 11, "day": 18 })));
    two.server.add_contact(born("Two Example", json!({ "month": 11, "day": 18 })));
    one.list();
    two.list();
    assert_eq!((one.names(), two.names()), (vec!["One Example".to_string()], vec!["Two Example".to_string()]));
    one.core.sign_out().unwrap();
    let signed_out = one.core.birthdays("2026-11-16".into(), "2026-11-23".into());
    assert!(matches!(signed_out, Err(Error::SignInNeeded { .. })));
    assert_eq!(two.names(), ["Two Example"]);
}

#[test]
fn a_birthday_is_not_an_event_anywhere() {
    let rig = Rig::new();
    rig.server.add_contact(born("Ann Secretname", json!({ "year": 1990, "month": 11, "day": 18 })));
    rig.list();
    assert_eq!(rig.week().len(), 1);
    let (from, to) = (MONDAY, MONDAY + 7 * 86_400);
    let titles = |rig: &Rig| -> Vec<String> {
        rig.core.agenda(from, to, ZONE.into()).unwrap().entries.into_iter().map(|e| e.title).collect()
    };
    assert!(titles(&rig).iter().all(|title| !title.contains("Secretname")));
    for place in [AttentionPlace::Home, AttentionPlace::Calendar, AttentionPlace::Tasks] {
        assert!(rig.core.attention_findings(place, ZONE.into(), MONDAY + 86_400, true).unwrap().is_empty());
    }
    // Nothing was written to the server.
    assert_eq!(rig.server.request_count("ContactCard/set") + rig.server.request_count("CalendarEvent/set"), 0);

    // In the cache it is in the contact's own row, not in the agenda, and not in the contact the
    // assistant's tools are given.
    let db = rusqlite::Connection::open(rig.dir.path().join("cache.db")).unwrap();
    let agenda = "SELECT count(*) FROM agenda_entries WHERE occurrence LIKE '%Secretname%'";
    assert_eq!(db.query_row(agenda, [], |r| r.get::<_, i64>(0)).unwrap(), 0);
    let (contact, birthday) = db
        .query_row("SELECT contact_json, birthday FROM contact_cards", [], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })
        .unwrap();
    assert!(birthday.contains("1990") && !contact.contains("1990"), "{contact}");
    assert!(serde_json::from_str::<Contact>(&contact).is_ok());
}
