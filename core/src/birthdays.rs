//! Birthdays from the user's contacts, for the agenda and the contact screen.
//!
//! They are read from the cards the cache already holds and worked out on the phone: nothing is
//! asked of the server for them, and nothing is written anywhere. They are not events: they are
//! not in [`crate::model::Agenda`] or its table, so the device calendar, the reminders, the
//! attention rules and the assistant never see them. [`crate::model::Contact`], which the
//! assistant may read, does not have them either.
//!
//! A card keeps a birthday in `anniversaries` (RFC 9553, 2.8.1): an entry of kind `birth` whose
//! `date` is a `PartialDate` (year, month and day, each optional) or a `Timestamp` (`utc`).
//! Stalwart makes these of a vCard's `BDAY` (a `Timestamp` when it has a time) and puts a
//! `calendarScale` beside `date`, not in it.

use chrono::{DateTime, Datelike, Days, NaiveDate};
use serde_json::Value;

use crate::{contacts::fold, Error, Result};

/// The longest span asked for at once; the agenda never asks for more than a year.
const MAX_SPAN_DAYS: i64 = 732;
/// The year Apple's address book writes for a birthday without one (`X-APPLE-OMIT-YEAR=1604`).
const NO_YEAR: i32 = 1604;

/// A contact's birthday: a real day of the Gregorian calendar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, uniffi::Record)]
pub struct Birthday {
    /// `None` when the card does not say it.
    pub year: Option<i32>,
    pub month: u32,
    pub day: u32,
}

/// A contact that has a birthday, as the cache gives it.
#[derive(Debug, Clone, PartialEq)]
pub struct Person {
    pub contact_id: String,
    pub name: String,
    pub birthday: Birthday,
}

/// A birthday on a day of the agenda.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct AgendaBirthday {
    pub contact_id: String,
    pub name: String,
    /// The day it is shown on, "2026-12-31": a plain date, the same in every time zone.
    pub date: String,
    /// How old the contact becomes; `None` when the year is not known and on the day of birth.
    pub age: Option<u32>,
}

/// The birthday of a card: the first one it has that names a day and a month. One with only a
/// year or a month, a date that does not exist or that is in another calendar is none.
pub fn birthday_of(card: &Value) -> Option<Birthday> {
    let entries = card["anniversaries"].as_object()?;
    entries.values().filter(|entry| entry["kind"] == "birth").find_map(|entry| {
        // The RFC has the scale in the date; the server's converter puts it beside the date.
        (gregorian(&entry["calendarScale"]) && gregorian(&entry["date"]["calendarScale"]))
            .then(|| date_of(&entry["date"]))
            .flatten()
    })
}

fn gregorian(scale: &Value) -> bool {
    match scale {
        Value::Null => true,
        Value::String(name) => name.eq_ignore_ascii_case("gregorian"),
        _ => false,
    }
}

fn date_of(date: &Value) -> Option<Birthday> {
    let kind = match &date["@type"] {
        // The type may be left out of a PartialDate only; a lone `utc` still says what it is.
        Value::Null if date["utc"].is_string() => "Timestamp",
        Value::Null => "PartialDate",
        kind => kind.as_str()?,
    };
    match kind {
        "Timestamp" => {
            // The day it is in UTC, as the card says it: never the phone's day at that moment.
            let day = DateTime::parse_from_rfc3339(date["utc"].as_str()?).ok()?.naive_utc().date();
            checked(Some(day.year()), day.month(), day.day())
        }
        "PartialDate" => {
            let part = |name: &str| date[name].as_u64().and_then(|n| u32::try_from(n).ok());
            let year = match &date["year"] {
                Value::Null => None,
                _ => Some(i32::try_from(part("year")?).ok()?),
            };
            checked(year, part("month")?, part("day")?)
        }
        _ => None,
    }
}

fn checked(year: Option<i32>, month: u32, day: u32) -> Option<Birthday> {
    if year.is_some_and(|y| !(1..=9999).contains(&y)) {
        return None;
    }
    // Without a year 29 February is a day like any other: checked in a leap year.
    NaiveDate::from_ymd_opt(year.unwrap_or(2000), month, day)?;
    Some(Birthday { year: year.filter(|y| *y != NO_YEAR), month, day })
}

/// The day `birthday` is kept in `year`. 29 February is kept on 28 February in a year that has
/// none (a choice: some people keep it on 1 March), so it stays in its own month.
fn day_in(birthday: Birthday, year: i32) -> Option<NaiveDate> {
    NaiveDate::from_ymd_opt(year, birthday.month, birthday.day).or_else(|| NaiveDate::from_ymd_opt(year, 2, 28))
}

/// The people without the second card of the same person: the same name (case, accents and spacing
/// aside) with the same date. Of two cards of which only one says the year, that one is kept.
fn once_each(people: Vec<Person>) -> Vec<Person> {
    let key = |p: &Person| {
        let name = fold(&p.name).split_whitespace().collect::<Vec<_>>().join(" ");
        (name, p.birthday.month, p.birthday.day)
    };
    let mut kept: Vec<Person> = Vec::with_capacity(people.len());
    let mut places: std::collections::HashMap<_, Vec<usize>> = std::collections::HashMap::new();
    for person in people {
        let same = places.entry(key(&person)).or_default();
        let year = person.birthday.year;
        if same.iter().any(|i| year.is_none() || kept[*i].birthday.year == year) {
            continue;
        }
        match same.iter().find(|i| kept[**i].birthday.year.is_none()) {
            Some(i) => kept[*i] = person,
            None => {
                same.push(kept.len());
                kept.push(person);
            }
        }
    }
    kept
}

fn date(text: &str) -> Result<NaiveDate> {
    NaiveDate::parse_from_str(text, "%Y-%m-%d")
        .map_err(|_| Error::invalid("a day must be written as a date such as 2026-12-31"))
}

/// The birthdays of `people` on the days from `from` up to but not including `to` ("2026-12-31"),
/// by day and within a day in the order given. None are shown before the person was born.
pub fn in_span(people: Vec<Person>, from: &str, to: &str) -> Result<Vec<AgendaBirthday>> {
    let (from, to) = (date(from)?, date(to)?);
    let days = (to - from).num_days();
    if !(1..=MAX_SPAN_DAYS).contains(&days) {
        return Err(Error::invalid("the span must end after it starts and be two years at most"));
    }
    let last = to.checked_sub_days(Days::new(1)).unwrap_or(from);
    let mut out = Vec::new();
    for person in once_each(people) {
        let born = person.birthday.year;
        for year in from.year()..=last.year() {
            let Some(day) = day_in(person.birthday, year).filter(|d| (from..=last).contains(d)) else { continue };
            if born.is_some_and(|b| year < b) {
                continue;
            }
            let age = born.and_then(|b| u32::try_from(year - b).ok()).filter(|age| *age > 0);
            out.push((day, person.contact_id.clone(), person.name.clone(), age));
        }
    }
    out.sort_by_key(|(day, ..)| *day);
    Ok(out
        .into_iter()
        .map(|(day, contact_id, name, age)| AgendaBirthday { contact_id, name, date: day.to_string(), age })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn card(date: Value) -> Value {
        json!({ "id": "c1", "anniversaries": { "k1": { "@type": "Anniversary", "kind": "birth", "date": date } } })
    }

    fn read(date: Value) -> Option<(Option<i32>, u32, u32)> {
        birthday_of(&card(date)).map(|b| (b.year, b.month, b.day))
    }

    fn person(id: &str, name: &str, year: Option<i32>, month: u32, day: u32) -> Person {
        Person { contact_id: id.into(), name: name.into(), birthday: Birthday { year, month, day } }
    }

    fn shown(people: &[Person], from: &str, to: &str) -> Vec<(String, String, Option<u32>)> {
        let found = in_span(people.to_vec(), from, to).unwrap();
        found.into_iter().map(|b| (b.date, b.contact_id, b.age)).collect()
    }

    fn line(date: &str, id: &str, age: Option<u32>) -> (String, String, Option<u32>) {
        (date.into(), id.into(), age)
    }

    #[test]
    fn a_partial_date_gives_the_day_and_the_year_when_it_has_one() {
        assert_eq!(read(json!({ "year": 1953, "month": 4, "day": 15 })), Some((Some(1953), 4, 15)));
        assert_eq!(read(json!({ "@type": "PartialDate", "month": 4, "day": 15 })), Some((None, 4, 15)));
        assert_eq!(read(json!({ "year": null, "month": 4, "day": 15 })), Some((None, 4, 15)));
        assert_eq!(read(json!({ "month": 2, "day": 29 })), Some((None, 2, 29)));
        assert_eq!(read(json!({ "year": 1992, "month": 2, "day": 29 })), Some((Some(1992), 2, 29)));
        // What Apple writes for "no year".
        assert_eq!(read(json!({ "year": 1604, "month": 4, "day": 15 })), Some((None, 4, 15)));
    }

    #[test]
    fn a_timestamp_gives_its_day_in_utc() {
        let at = |utc: &str| read(json!({ "@type": "Timestamp", "utc": utc }));
        assert_eq!(at("1985-03-10T00:00:00Z"), Some((Some(1985), 3, 10)));
        assert_eq!(at("1985-03-10T23:59:59Z"), Some((Some(1985), 3, 10)));
        assert_eq!(read(json!({ "utc": "1990-01-01T00:00:00Z" })), Some((Some(1990), 1, 1)));
    }

    #[test]
    fn a_date_that_is_not_a_day_gives_nothing() {
        for broken in [
            json!({ "year": 1990 }),
            json!({ "year": 1990, "month": 5 }),
            json!({ "year": 1990, "day": 5 }),
            json!({ "month": 13, "day": 1 }),
            json!({ "month": 0, "day": 1 }),
            json!({ "month": 4, "day": 31 }),
            json!({ "month": 4, "day": 0 }),
            json!({ "month": 4, "day": -3 }),
            json!({ "month": 4, "day": 1.5 }),
            json!({ "month": "4", "day": "1" }),
            json!({ "year": "1990", "month": 4, "day": 1 }),
            json!({ "year": 0, "month": 4, "day": 1 }),
            json!({ "year": -5, "month": 4, "day": 1 }),
            json!({ "year": 99999999999_u64, "month": 4, "day": 1 }),
            json!({ "year": 1990, "month": 2, "day": 29 }),
            json!({ "@type": "Timestamp", "utc": "1990-02-30T00:00:00Z" }),
            json!({ "@type": "Timestamp", "utc": "yesterday" }),
            json!({ "@type": "Timestamp", "month": 4, "day": 1 }),
            json!({ "@type": "Other", "month": 4, "day": 1 }),
            json!({ "@type": 7, "month": 4, "day": 1 }),
            json!({}),
            json!("1990-05-15"),
            json!(null),
        ] {
            assert_eq!(read(broken.clone()), None, "{broken}");
        }
        for none in [json!({}), json!({ "anniversaries": null }), json!({ "anniversaries": [1] })] {
            assert_eq!(birthday_of(&none), None);
        }
    }

    #[test]
    fn another_calendar_and_another_kind_give_nothing() {
        let scale = |scale: Value| read(json!({ "month": 4, "day": 15, "calendarScale": scale }));
        assert_eq!(scale(json!("gregorian")), Some((None, 4, 15)));
        assert_eq!(scale(json!("hebrew")), None);
        assert_eq!(scale(json!(3)), None);
        let day = json!({ "month": 4, "day": 15 });
        let beside = json!({ "anniversaries": { "k": { "kind": "birth", "date": day, "calendarScale": "hebrew" } } });
        assert_eq!(birthday_of(&beside), None);
        let mut other = card(day.clone());
        other["anniversaries"]["k1"]["kind"] = json!("wedding");
        assert_eq!(birthday_of(&other), None);
        // A useless entry does not hide a good one.
        other["anniversaries"]["k2"] = json!({ "kind": "birth", "date": { "year": 1990 } });
        other["anniversaries"]["k3"] = json!({ "kind": "birth", "date": day });
        assert_eq!(birthday_of(&other), Some(Birthday { year: None, month: 4, day: 15 }));
    }

    /// The converter Stalwart itself makes its cards with.
    #[test]
    fn what_the_server_makes_of_a_vcard_is_read() {
        let from_vcard = |version: &str, line: &str| {
            let text = format!("BEGIN:VCARD\r\nVERSION:{version}\r\nFN:Ann Example\r\n{line}\r\nEND:VCARD\r\n");
            let card = calcard::vcard::VCard::parse(text).unwrap().into_jscontact::<String, String>();
            let card: Value = serde_json::from_str(&card.to_string_pretty()).unwrap();
            assert!(card["anniversaries"].is_object(), "{card}");
            birthday_of(&card).map(|b| (b.year, b.month, b.day))
        };
        assert_eq!(from_vcard("4.0", "BDAY:19530415"), Some((Some(1953), 4, 15)));
        assert_eq!(from_vcard("4.0", "BDAY:--0415"), Some((None, 4, 15)));
        assert_eq!(from_vcard("4.0", "BDAY:19531015T231000Z"), Some((Some(1953), 10, 15)));
        assert_eq!(from_vcard("3.0", "BDAY:1953-04-15"), Some((Some(1953), 4, 15)));
        assert_eq!(from_vcard("3.0", "BDAY:1953-04-15T00:00:00Z"), Some((Some(1953), 4, 15)));
        assert_eq!(from_vcard("3.0", "BDAY;X-APPLE-OMIT-YEAR=1604:1604-04-15"), Some((None, 4, 15)));
        assert_eq!(from_vcard("4.0", "BDAY:1953"), None);
        assert_eq!(from_vcard("4.0", "BDAY;CALSCALE=gregorian:19530415"), Some((Some(1953), 4, 15)));
        assert_eq!(from_vcard("4.0", "BDAY;CALSCALE=hebrew:19530415"), None);
    }

    #[test]
    fn the_age_is_told_only_from_the_first_year_on() {
        let people = [person("a", "Ann", Some(2026), 5, 1), person("b", "Bo", None, 5, 1)];
        assert_eq!(shown(&people, "2025-01-01", "2026-01-01"), [line("2025-05-01", "b", None)], "Ann was not born");
        assert_eq!(
            shown(&people, "2026-01-01", "2028-01-01"),
            [
                line("2026-05-01", "a", None),
                line("2026-05-01", "b", None),
                line("2027-05-01", "a", Some(1)),
                line("2027-05-01", "b", None)
            ]
        );
    }

    #[test]
    fn a_span_over_the_turn_of_the_year_has_the_birthdays_of_both_sides() {
        let people = [
            person("jan", "Jan", Some(1990), 1, 1),
            person("dec", "Dec", Some(1990), 12, 31),
            person("feb", "Feb", Some(1990), 2, 10),
        ];
        assert_eq!(
            shown(&people, "2026-12-01", "2027-02-10"),
            [line("2026-12-31", "dec", Some(36)), line("2027-01-01", "jan", Some(37))],
            "the end is not part of the span"
        );
        assert_eq!(shown(&people, "2026-12-31", "2027-01-01"), [line("2026-12-31", "dec", Some(36))]);
    }

    #[test]
    fn the_29th_of_february_is_kept_on_the_28th_in_other_years() {
        let people = [person("l", "Leap", Some(2000), 2, 29)];
        assert_eq!(shown(&people, "2027-01-01", "2027-12-31"), [line("2027-02-28", "l", Some(27))]);
        assert_eq!(shown(&people, "2028-01-01", "2028-12-31"), [line("2028-02-29", "l", Some(28))]);
        assert_eq!(shown(&people, "2027-03-01", "2027-03-02"), []);
    }

    #[test]
    fn two_cards_of_one_person_show_once() {
        let all = |people: &[Person]| {
            shown(people, "2027-01-01", "2028-01-01").into_iter().map(|(_, id, age)| (id, age)).collect::<Vec<_>>()
        };
        let ann = |id: &str, name: &str, year| person(id, name, year, 5, 1);
        assert_eq!(
            all(&[ann("1", "Ann Lee", Some(1990)), ann("2", " ann  LEE", Some(1990))]),
            [("1".into(), Some(37))]
        );
        // The card that knows the year is the one shown, wherever it comes.
        assert_eq!(all(&[ann("1", "Ann Lee", None), ann("2", "Ann Lee", Some(1990))]), [("2".into(), Some(37))]);
        assert_eq!(all(&[ann("1", "Ann Lee", Some(1990)), ann("2", "Ann Lee", None)]), [("1".into(), Some(37))]);
        // Another year, another day or another name is another person.
        assert_eq!(all(&[ann("1", "Ann Lee", Some(1990)), ann("2", "Ann Lee", Some(1960))]).len(), 2);
        assert_eq!(all(&[ann("1", "Ann Lee", None), person("2", "Ann Lee", None, 5, 2)]).len(), 2);
        assert_eq!(all(&[ann("1", "Ann Lee", None), ann("2", "Bo Lee", None)]).len(), 2);
    }

    #[test]
    fn a_span_that_makes_no_sense_is_refused() {
        for (from, to) in [
            ("2026-01-02", "2026-01-02"),
            ("2026-01-02", "2026-01-01"),
            ("2026-01-01", "2030-01-01"),
            ("soon", "2026-01-01"),
            ("2026-01-01", ""),
        ] {
            assert!(matches!(in_span(Vec::new(), from, to), Err(Error::Invalid { .. })), "{from} {to}");
        }
    }
}
