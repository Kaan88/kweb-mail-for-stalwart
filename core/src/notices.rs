//! Notices from the server ("invited", "changed", "cancelled", "shared with you"): what the server
//! recorded as `CalendarEventNotification` and `ShareNotification` is handed to the host to show.
//!
//! The rules, so that nothing is shown twice, nothing old floods the phone and nothing is lost:
//! - A notice is shown only if the server made it after this account's baseline (the first look at
//!   it, or the moment the user switched notices on again, less a few minutes), so the notices a
//!   server has kept for months are not shown on the first pass.
//! - The ids shown are remembered on this device (the newest [`KEEP_SEEN`]); that list, not the
//!   server, is what keeps a notice from showing twice.
//! - A notice is not destroyed on the server when it is shown: the same account may be read by a
//!   tablet or the cli as well, and each of them should get it. Only a notice this device showed
//!   that is older than [`CLEANUP_AFTER_SECS`] is destroyed, so the server does not keep them for ever.
//! - The host answers `true` only when it put every notice handed to it on screen (each, or the rest
//!   in one summary); on `false` (notifications off, the account being removed) they are not marked
//!   and the next pass offers them again.
//! - The user can turn the whole thing off per account ([`set_enabled`]); nothing is then read.
//! - Only the user's own account is read; a shared account's notices are not.
//!
//! What is in a notice is a name and a title written by another person: it is shown as text only.

use std::collections::VecDeque;

use crate::{jmap::Connection, model::Notice, push::Listener, store::Store, Result};

const OFF_KEY: &str = "notices_off";
const SINCE_KEY: &str = "notices_since";
const SEEN_KEY: &str = "notices_seen";
/// How many shown ids are remembered.
const KEEP_SEEN: usize = 200;
/// A notice made this long before the first look still counts as new (the server's clock, a slow first pass).
const SLACK_SECS: i64 = 300;
/// A notice this device showed is destroyed on the server once it is this old (seven days), so other
/// clients of the account have had their time to show it too.
pub const CLEANUP_AFTER_SECS: i64 = 7 * 86_400;

/// Whether the user wants these notices for the account (on unless switched off).
pub fn enabled(store: &Store, account_id: &str) -> Result<bool> {
    Ok(store.kv_get(account_id, OFF_KEY)?.as_deref() != Some("1"))
}

/// Switched on again, the baseline moves to `now` (less the slack), so what the server made while
/// they were off is not shown in one burst.
pub fn set_enabled(store: &Store, account_id: &str, on: bool, now: i64) -> Result<()> {
    if on {
        if !enabled(store, account_id)? {
            store.kv_set(account_id, SINCE_KEY, &(now - SLACK_SECS).to_string())?;
        }
        store.kv_delete(account_id, OFF_KEY)
    } else {
        store.kv_set(account_id, OFF_KEY, "1")
    }
}

fn seen(store: &Store, account_id: &str) -> VecDeque<String> {
    let text = store.kv_get(account_id, SEEN_KEY).ok().flatten().unwrap_or_default();
    serde_json::from_str::<Vec<String>>(&text).unwrap_or_default().into()
}

fn baseline(store: &Store, account_id: &str, now: i64) -> Result<i64> {
    if let Some(at) = store.kv_get(account_id, SINCE_KEY)?.and_then(|t| t.parse::<i64>().ok()) {
        return Ok(at);
    }
    let first = now - SLACK_SECS;
    store.kv_set(account_id, SINCE_KEY, &first.to_string())?;
    Ok(first)
}

/// What to do with what the server holds: `show` are the notices to give the host, `cleanup` the ids
/// this device showed before that are older than [`CLEANUP_AFTER_SECS`] (destroyed on the server). Pure.
pub fn sort(held: &[Notice], seen: &VecDeque<String>, since: i64, now: i64) -> (Vec<Notice>, Vec<String>) {
    let show = held.iter().filter(|n| n.at >= since && !seen.contains(&n.id)).cloned().collect();
    let cleanup =
        held.iter().filter(|n| seen.contains(&n.id) && n.at < now - CLEANUP_AFTER_SECS).map(|n| n.id.clone()).collect();
    (show, cleanup)
}

/// One look at the server's notices, for the live loop and for the one-off checks. Best effort: a
/// failure (offline, a refusal) is not the pass's, and the next look tries again. Returns how
/// many notices were handed to the host.
pub async fn deliver(conn: &Connection, store: &Store, account_id: &str, listener: &dyn Listener, now: i64) -> usize {
    look(conn, store, account_id, listener, now).await.unwrap_or_default()
}

async fn look(conn: &Connection, store: &Store, account_id: &str, listener: &dyn Listener, now: i64) -> Result<usize> {
    if !enabled(store, account_id)? {
        return Ok(0);
    }
    let since = baseline(store, account_id, now)?;
    let held = conn.notices().await?;
    let mut known = seen(store, account_id);
    let (show, cleanup) = sort(&held, &known, since, now);
    let mut shown = 0;
    if !show.is_empty() && listener.notices(show.clone()) {
        shown = show.len();
        for notice in &show {
            known.push_back(notice.id.clone());
        }
        while known.len() > KEEP_SEEN {
            known.pop_front();
        }
        let list: Vec<&String> = known.iter().collect();
        store.kv_set(account_id, SEEN_KEY, &serde_json::to_string(&list).unwrap_or_default())?;
    }
    if !cleanup.is_empty() {
        let _ = conn.acknowledge_notices(&cleanup).await;
    }
    Ok(shown)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{NoticeKind, NoticeThing};

    fn notice(id: &str, at: i64) -> Notice {
        Notice {
            id: id.into(),
            kind: NoticeKind::EventAdded,
            thing: NoticeThing::Event,
            who: "Ann".into(),
            title: "Lunch".into(),
            local_start: None,
            time_zone: None,
            all_day: false,
            at,
        }
    }

    #[test]
    fn old_notices_and_those_already_shown_are_not_shown_and_only_old_shown_ones_are_cleaned_up() {
        let now = 10 * CLEANUP_AFTER_SECS;
        let held = [
            notice("ce:old", 100),
            notice("ce:shown-long-ago", now - CLEANUP_AFTER_SECS - 1),
            notice("ce:new", now - 10),
            notice("ce:shown", now - 5),
            notice("sh:new", now),
        ];
        let known: VecDeque<String> = ["ce:shown".to_string(), "ce:shown-long-ago".to_string()].into();
        let (show, cleanup) = sort(&held, &known, now - 500, now);
        assert_eq!(show.iter().map(|n| n.id.as_str()).collect::<Vec<_>>(), ["ce:new", "sh:new"]);
        // A notice shown just now stays on the server for the account's other clients; one this device
        // never showed (the old one) is not destroyed either.
        assert_eq!(cleanup, ["ce:shown-long-ago"]);
    }

    #[test]
    fn switching_notices_on_again_moves_the_baseline() {
        let store = Store::open_in_memory().unwrap();
        let account = crate::model::Account {
            id: "a".into(),
            server_url: "https://mail.example.com".into(),
            username: "u".into(),
            signed_in_at: 1,
        };
        store.save_account(&account).unwrap();
        assert_eq!(baseline(&store, "a", 1_000).unwrap(), 1_000 - SLACK_SECS);
        set_enabled(&store, "a", false, 5_000).unwrap();
        assert!(!enabled(&store, "a").unwrap());
        set_enabled(&store, "a", true, 90_000).unwrap();
        assert!(enabled(&store, "a").unwrap());
        assert_eq!(baseline(&store, "a", 99_000).unwrap(), 90_000 - SLACK_SECS);
        // Switching on what is on already keeps the baseline.
        set_enabled(&store, "a", true, 200_000).unwrap();
        assert_eq!(baseline(&store, "a", 99_000).unwrap(), 90_000 - SLACK_SECS);
    }
}
