//! Keeps the list of the calendars that are filled from a subscription (`jmap::subscribed`) in the cache, so that it
//! holds after a restart and while the server cannot say. It goes with the account.

use std::collections::BTreeSet;

use super::Core;
use crate::jmap::Connection;

/// The calendar ids as a JSON array, in the account's key/value table.
const KEY: &str = "calendar_subscribed";

impl Core {
    /// `account_id`: the app account `conn` is signed in as.
    pub(super) fn keep_subscribed(&self, conn: &Connection, account_id: &str) {
        let kept = self.store.kv_get(account_id, KEY).ok().flatten();
        let known: Option<BTreeSet<String>> = kept.and_then(|text| serde_json::from_str(&text).ok());
        let (store, account_id) = (self.store.clone(), account_id.to_string());
        conn.keep_subscribed(
            known,
            Box::new(move |ids| {
                // Best effort: the connection knows the list either way.
                let _ = store.kv_set(&account_id, KEY, &serde_json::to_string(ids).unwrap_or_default());
            }),
        );
    }
}
