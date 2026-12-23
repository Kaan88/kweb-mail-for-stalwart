//! Calendars that another client of the user fills from an iCal subscription. Its next refresh writes over whatever
//! was changed there, so to this app such a calendar can only be read.
//!
//! The client names them in private metadata of the user's own Inbox: `privateMetadata`, namespace
//! [`NAMESPACE`], value `{ "ids": [calendar ids] }` (an array alone is read too, as that client does). It removes the
//! entry when no calendar is left. Checked on Stalwart 1.1.0 and 1.3.2: `privateMetadata/<namespace>` asks for the
//! one entry, and an Inbox without it answers `"privateMetadata": {}`. An answer without `privateMetadata` is a server
//! that does not keep it, not an empty list.
//!
//! The list is only ever read, in a request of its own; any failure means "not known now" and leaves the last known
//! list in force. Nothing of another user's account is asked or marked.
//!
//! One place says what may be written ([`Connection::mark_subscribed`], which takes `may_write` away) and one place
//! refuses a write ([`Connection::refuse_subscribed`], which every `CalendarEvent/set` passes).

use std::{
    collections::BTreeSet,
    sync::{Mutex, MutexGuard, OnceLock},
    time::{Duration, Instant},
};

use serde_json::{json, Value};

use super::{calendars::CALENDARS_CAPABILITY, jscal, send::response, Connection, MAIL_CAPABILITY};
use crate::{
    model::{Calendar, EventDetail},
    Error, Result,
};

const METADATA_CAPABILITY: &str = "urn:ietf:params:jmap:metadata";
const NAMESPACE: &str = "org.bulwarkmail.calendar.feed-mirrors";
/// The calendars never wait longer than this for the list.
const PATIENCE: Duration = Duration::from_secs(5);
/// The agenda right after the calendars (one refresh of the screen) does not ask a second time.
const FRESH: Duration = Duration::from_secs(15);
/// A server that could not say is left alone this long.
const PAUSE: Duration = Duration::from_secs(300);
/// The refusal of a write, shown to the user as it is.
pub const SUBSCRIBED: &str = "This calendar is filled from a subscription, so it can only be read here.";

/// Keeps a list that was just read beyond this connection.
pub type Keep = Box<dyn Fn(&BTreeSet<String>) + Send + Sync>;

#[derive(Default)]
struct Known {
    /// `None`: never read, by this connection or an earlier one.
    ids: Option<BTreeSet<String>>,
    /// The last question of this connection, and whether it was answered.
    asked: Option<(Instant, bool)>,
}

/// What a connection knows of the user's subscribed calendars.
#[derive(Default)]
pub(super) struct Subscribed {
    known: Mutex<Known>,
    keep: OnceLock<Keep>,
}

impl Subscribed {
    fn known(&self) -> MutexGuard<'_, Known> {
        self.known.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// When the list is asked for again.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Ask {
    /// The device calendar's run, and a write while nothing is known yet.
    Always,
    /// A refresh of the calendars: not while a failure is recent.
    Refresh,
    /// A refresh of the agenda: also not when the list was read a moment ago.
    IfOld,
}

impl Connection {
    /// Starts from the list an earlier connection read, and hands every list read from now on to `keep`.
    pub fn keep_subscribed(&self, known: Option<BTreeSet<String>>, keep: Keep) {
        self.subscribed.known().ids = known;
        let _ = self.subscribed.keep.set(keep);
    }

    fn subscribed_ids(&self) -> BTreeSet<String> {
        self.subscribed.known().ids.clone().unwrap_or_default()
    }

    /// Whether this is the user's own account of calendars: only there the list means anything.
    fn is_own_calendar_account(&self, account: &str) -> bool {
        account == self.calendar_account_id()
    }

    /// Reads the list again, at most one small request. Never fails and never takes longer than [`PATIENCE`]: when
    /// the server cannot say, what was known stays.
    pub(super) async fn refresh_subscribed(&self, ask: Ask) {
        let session = self.client.session();
        if session.account(&self.account_id).is_none_or(|a| a.capability(METADATA_CAPABILITY).is_none()) {
            return;
        }
        let recent = match self.subscribed.known().asked {
            Some((at, true)) => ask == Ask::IfOld && at.elapsed() < FRESH,
            Some((at, false)) => ask != Ask::Always && at.elapsed() < PAUSE,
            None => false,
        };
        if recent {
            return;
        }
        let read = tokio::time::timeout(PATIENCE, self.read_subscribed()).await.ok().flatten();
        let changed = {
            let mut known = self.subscribed.known();
            known.asked = Some((Instant::now(), read.is_some()));
            match read {
                Some(ids) if known.ids.as_ref() != Some(&ids) => {
                    known.ids = Some(ids.clone());
                    Some(ids)
                }
                _ => None,
            }
        };
        if let (Some(ids), Some(keep)) = (changed, self.subscribed.keep.get()) {
            keep(&ids);
        }
    }

    async fn read_subscribed(&self) -> Option<BTreeSet<String>> {
        let query = json!({ "accountId": self.account_id, "filter": { "role": "inbox" } });
        let get = json!({
            "accountId": self.account_id,
            "#ids": { "resultOf": "c0", "name": "Mailbox/query", "path": "/ids" },
            "properties": ["id", format!("privateMetadata/{NAMESPACE}")],
        });
        let calls = [("Mailbox/query", query), ("Mailbox/get", get)];
        let responses = self.call(&[MAIL_CAPABILITY, METADATA_CAPABILITY], &calls).await.ok()?;
        listed(response(&responses, "Mailbox/get").ok()?)
    }

    /// The calendars of `account` as the server has them now, with the list read alongside when they are the user's.
    pub(super) async fn calendars_refreshed(&self, account: &str, ask: Ask) -> Result<Vec<Calendar>> {
        if !self.is_own_calendar_account(account) {
            return self.calendars_in(account).await;
        }
        let (_, calendars) = tokio::join!(self.refresh_subscribed(ask), self.calendars_unmarked(account));
        let mut calendars = match calendars {
            Ok(calendars) => calendars,
            Err(e) => {
                // The server was out of reach for the calendars too: that says nothing about the list.
                self.subscribed.known().asked = None;
                return Err(e);
            }
        };
        self.mark_subscribed(account, &mut calendars);
        Ok(calendars)
    }

    /// Takes the right to write away from the calendars that are filled from a subscription.
    pub(super) fn mark_subscribed(&self, account: &str, calendars: &mut [Calendar]) {
        if !self.is_own_calendar_account(account) {
            return;
        }
        let ids = self.subscribed_ids();
        for calendar in calendars.iter_mut().filter(|c| ids.contains(&c.id)) {
            calendar.may_write = false;
            calendar.from_subscription = true;
        }
    }

    /// The same for an entry, which may be in several calendars: one of them is enough.
    pub(super) fn mark_entry(&self, account: &str, event: &Value, mut detail: EventDetail) -> EventDetail {
        if self.is_own_calendar_account(account) && self.is_subscribed(&jscal::calendar_ids(event)) {
            detail.may_write = false;
            detail.from_subscription = true;
        }
        detail
    }

    /// Whether one of these calendars of the user is filled from a subscription, as far as is known.
    pub(super) fn is_subscribed(&self, calendars: &[&str]) -> bool {
        self.subscribed.known().ids.as_ref().is_some_and(|ids| calendars.iter().any(|c| ids.contains(*c)))
    }

    /// Refuses a request that would make, change or delete an entry in a subscribed calendar of the user, before
    /// anything is sent. Every `CalendarEvent/set` comes through here (`Connection::calendar_call`). Where the entries
    /// are now is asked only when there is a subscribed calendar at all.
    pub(super) async fn refuse_subscribed(&self, calls: &[(&str, Value)]) -> Result<()> {
        let own = self.calendar_account_id();
        for (_, args) in calls.iter().filter(|(name, args)| *name == "CalendarEvent/set" && args["accountId"] == own) {
            if self.subscribed.known().ids.is_none() {
                self.refresh_subscribed(Ask::Always).await;
            }
            if self.subscribed_ids().is_empty() {
                continue;
            }
            let objects = |key: &str| args[key].as_object().into_iter().flatten();
            if objects("create").chain(objects("update")).any(|(_, o)| self.is_subscribed(&written_to(o))) {
                return Err(Error::invalid(SUBSCRIBED));
            }
            let mut ids: Vec<&str> = objects("update").map(|(id, _)| id.as_str()).collect();
            ids.extend(args["destroy"].as_array().into_iter().flatten().filter_map(Value::as_str));
            if ids.is_empty() {
                continue;
            }
            let get = json!({ "accountId": own, "ids": ids, "properties": ["id", "calendarIds"] });
            let responses = self.call(&[CALENDARS_CAPABILITY], &[("CalendarEvent/get", get)]).await?;
            let found = response(&responses, "CalendarEvent/get")?["list"].as_array();
            if found.into_iter().flatten().any(|event| self.is_subscribed(&jscal::calendar_ids(event))) {
                return Err(Error::invalid(SUBSCRIBED));
            }
        }
        Ok(())
    }
}

/// The calendars an object of a `CalendarEvent/set` puts its entry in: the whole map, or patched one by one.
fn written_to(object: &Value) -> Vec<&str> {
    let mut out = jscal::calendar_ids(object);
    let patched = object.as_object().into_iter().flatten().filter(|(_, v)| **v == true);
    out.extend(patched.filter_map(|(key, _)| key.strip_prefix("calendarIds/")));
    out
}

/// The list in a `Mailbox/get` answer; `None` when the answer does not say (no metadata, or not a list).
fn listed(get: &Value) -> Option<BTreeSet<String>> {
    let entries = get["list"].get(0)?["privateMetadata"].as_object()?;
    let value = match entries.get(NAMESPACE) {
        None | Some(Value::Null) => return Some(BTreeSet::new()),
        Some(value) => value,
    };
    let ids = value.as_array().or_else(|| value["ids"].as_array())?;
    Some(ids.iter().filter_map(Value::as_str).map(str::trim).filter(|id| !id.is_empty()).map(str::to_string).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(metadata: Value) -> Value {
        json!({ "list": [{ "id": "a", "privateMetadata": metadata }] })
    }

    fn ids(ids: &[&str]) -> Option<BTreeSet<String>> {
        Some(ids.iter().map(|s| s.to_string()).collect())
    }

    #[test]
    fn the_list_is_read_as_the_other_client_writes_and_reads_it() {
        assert_eq!(listed(&answer(json!({ NAMESPACE: { "ids": ["c", " b ", "", 42, "c"] } }))), ids(&["b", "c"]));
        assert_eq!(listed(&answer(json!({ NAMESPACE: ["b"] }))), ids(&["b"]));
        // The last subscription was removed: the entry goes, the metadata still answers.
        assert_eq!(listed(&answer(json!({}))), ids(&[]));
        assert_eq!(listed(&answer(json!({ NAMESPACE: null }))), ids(&[]));
    }

    #[test]
    fn an_answer_that_does_not_say_is_not_an_empty_list() {
        for get in [
            json!({}),
            json!({ "list": [] }),
            json!({ "list": [{ "id": "a" }] }),
            answer(json!(null)),
            answer(json!("x")),
            answer(json!({ NAMESPACE: "b" })),
            answer(json!({ NAMESPACE: { "ids": "b" } })),
            answer(json!({ NAMESPACE: { "other": ["b"] } })),
        ] {
            assert_eq!(listed(&get), None, "{get}");
        }
    }

    #[test]
    fn the_device_calendar_takes_the_refusal_as_final_and_puts_the_edit_back() {
        assert!(super::super::send::refused_for_good(&Error::invalid(SUBSCRIBED)));
    }

    #[test]
    fn a_write_names_its_calendars_whole_or_one_by_one() {
        assert_eq!(written_to(&json!({ "calendarIds": { "b": true } })), ["b"]);
        assert_eq!(written_to(&json!({ "calendarIds/b": true, "calendarIds/c": null, "title": "x" })), ["b"]);
        assert!(written_to(&json!({ "title": "x" })).is_empty());
    }
}
