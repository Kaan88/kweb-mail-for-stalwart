//! What the account keeps on the phone: how far back (the sync window), clearing the cache and
//! fetching it again, and the name the user gave the account.

use super::Core;
use crate::{
    actions,
    jmap::is_unauthorized,
    sync::{self, window::SyncWindow},
    Error, Result,
};

/// The key (in the account's key/value table) of the name the user gave the account.
const NAME_KEY: &str = "account_name";

/// The key of the folders the user wants shown with their subfolders (ids, one per line).
const SUBFOLDERS_KEY: &str = "with_subfolders";

/// The key of the last searches (one per line, newest first).
const RECENT_SEARCHES_KEY: &str = "recent_searches";

/// How many searches are kept.
pub const RECENT_SEARCHES_MAX: usize = 10;

/// The longest an account name is (in characters).
pub const NAME_MAX: usize = 40;

/// The name as it is stored: trimmed, on one line, cut at [`NAME_MAX`]; `None` when nothing is left.
fn clean_name(name: &str) -> Option<String> {
    let one_line = name.split_whitespace().collect::<Vec<_>>().join(" ");
    let cut: String = one_line.chars().take(NAME_MAX).collect();
    let cut = cut.trim().to_string();
    (!cut.is_empty()).then_some(cut)
}

fn parse_ids(value: &str) -> Vec<String> {
    value.lines().filter(|l| !l.is_empty()).map(str::to_string).collect()
}

#[uniffi::export]
impl Core {
    /// The last searches run in this account, newest first (at most 10). Kept on this phone only,
    /// never logged.
    pub fn recent_searches(&self) -> Result<Vec<String>> {
        Ok(self.store.kv_get(&self.account_id()?, RECENT_SEARCHES_KEY)?.map(|v| parse_ids(&v)).unwrap_or_default())
    }

    /// Remembers a search the user ran: first in the list, an earlier copy dropped, ten kept. A search
    /// too short to run, too long or holding a line break is not kept.
    pub fn recent_search_add(&self, query: String) -> Result<()> {
        let account_id = self.account_id()?;
        let query = query.trim().to_string();
        let length = query.chars().count();
        if !(2..=200).contains(&length) || query.contains(['\n', '\r']) {
            return Ok(());
        }
        let mut list = self.recent_searches()?;
        // The same words in another case are the same search; the newest spelling stays.
        let same = query.to_lowercase();
        list.retain(|q| q.to_lowercase() != same);
        list.insert(0, query);
        list.truncate(RECENT_SEARCHES_MAX);
        self.store.kv_set(&account_id, RECENT_SEARCHES_KEY, &list.join("\n"))
    }

    /// Forgets one remembered search, or all of them when `query` is None.
    pub fn recent_search_remove(&self, query: Option<String>) -> Result<()> {
        let account_id = self.account_id()?;
        let Some(query) = query else { return self.store.kv_delete(&account_id, RECENT_SEARCHES_KEY) };
        let mut list = self.recent_searches()?;
        let same = query.to_lowercase();
        list.retain(|q| q.to_lowercase() != same);
        if list.is_empty() {
            self.store.kv_delete(&account_id, RECENT_SEARCHES_KEY)
        } else {
            self.store.kv_set(&account_id, RECENT_SEARCHES_KEY, &list.join("\n"))
        }
    }

    /// How much mail each folder keeps on the phone.
    pub fn sync_window(&self) -> Result<SyncWindow> {
        sync::window::get(&self.store, &self.account_id()?)
    }

    /// Changes how much mail is kept. A bigger window fetches the older mail on the next pass
    /// (this call asks for one); a smaller one removes, at once, the cached mail beyond it that
    /// is read, not starred, not in Drafts and not named by a queued action or a draft.
    pub fn set_sync_window(&self, window: SyncWindow) -> Result<()> {
        let account_id = self.account_id()?;
        let store = &self.store;
        let grew = sync::window::set(store, &account_id, window)?;
        if !grew {
            self.rt.block_on(async {
                let _one_at_a_time = store.pass_lock().lock().await;
                let keep = store.referenced_message_ids(&account_id)?;
                sync::window::prune(store, &account_id, window, &keep)
            })?;
        }
        if grew {
            self.poke();
        }
        Ok(())
    }

    /// Drops the account's cached mail, bodies and windows and fetches the mail again, all of it
    /// from the server (network). Nothing of another account, of the secrets, of the settings or
    /// of the notification bookkeeping is touched, so mail that was already announced or swiped is
    /// not announced again. Queued actions are sent first; the call is refused, with the reason,
    /// when something is still waiting afterwards: a message to send, or an action that could not
    /// be sent. The cache is replaced only once everything was fetched, so a failure leaves it as
    /// it was.
    pub fn clear_cache_and_resync(&self) -> Result<()> {
        let account_id = self.account_id()?;
        let store = &self.store;
        if !store.pending_sends(&account_id)?.is_empty() {
            return Err(Error::invalid("A message is still waiting to be sent. Try again when it has gone out."));
        }
        let account = &account_id;
        self.with_connection(|conn| async move {
            // No pass runs while the cache is being replaced, so no notification plan is made from
            // a half-filled cache.
            let _one_at_a_time = store.pass_lock().lock().await;
            match actions::flush(&conn, store, account).await {
                Ok(_) => {}
                Err(e @ Error::SignInNeeded { .. }) => return Err(e),
                Err(e) if is_unauthorized(&e) => return Err(e),
                Err(_) => {}
            }
            let waiting = store.outbox_jobs(account)?.len();
            if waiting > 0 {
                return Err(Error::invalid(format!(
                    "{waiting} change{} made on this phone could not be sent yet. Try again when the connection is back.",
                    if waiting == 1 { "" } else { "s" }
                )));
            }
            sync::resync_messages(&conn, store, account).await?;
            store.delete_bodies(account)?;
            actions::reapply_pending(store, account)?;
            Ok(())
        })?;
        self.poke();
        Ok(())
    }

    /// The folders the user keeps showing with their subfolders (the drawer's "Show with subfolders"):
    /// the list of such a folder holds the mail of every folder below it, every time it is opened, until
    /// the choice is switched off. Kept on this phone, per account.
    pub fn folders_with_subfolders(&self) -> Result<Vec<String>> {
        Ok(self.store.kv_get(&self.account_id()?, SUBFOLDERS_KEY)?.map(|v| parse_ids(&v)).unwrap_or_default())
    }

    /// Switches "Show with subfolders" on or off for one folder.
    pub fn set_folder_with_subfolders(&self, mailbox_id: String, on: bool) -> Result<()> {
        let account_id = self.account_id()?;
        let mut ids = self.folders_with_subfolders()?;
        ids.retain(|id| *id != mailbox_id);
        if on && !mailbox_id.trim().is_empty() && !mailbox_id.contains('\n') {
            ids.push(mailbox_id);
        }
        if ids.is_empty() {
            self.store.kv_delete(&account_id, SUBFOLDERS_KEY)
        } else {
            self.store.kv_set(&account_id, SUBFOLDERS_KEY, &ids.join("\n"))
        }
    }

    /// The account's saved sentence templates, in the user's order. Kept on this phone only.
    pub fn compose_templates(&self) -> Result<Vec<crate::templates::ComposeTemplate>> {
        crate::templates::load(&self.store, &self.account_id()?)
    }

    /// Replaces the account's templates with this list (its order is the new order; an entry with an
    /// empty id is new). Returns the list as kept. A bad name or text is `Error::Invalid` and nothing
    /// changes.
    pub fn save_compose_templates(
        &self,
        templates: Vec<crate::templates::ComposeTemplate>,
    ) -> Result<Vec<crate::templates::ComposeTemplate>> {
        crate::templates::save(&self.store, &self.account_id()?, templates)
    }

    /// The account's saved assistant prompt templates, in the user's order. Kept on this phone only;
    /// the texts are the user's own and are never logged. The assistant reset keeps them.
    pub fn ai_prompt_templates(&self) -> Result<Vec<crate::templates::ComposeTemplate>> {
        crate::templates::load_prompts(&self.store, &self.account_id()?)
    }

    /// Replaces the account's prompt templates (at most 50, each text at most 4000 characters; an empty
    /// id is new). Returns the list as kept. A bad name or text is `Error::Invalid`, nothing changes.
    /// Putting one into the chat input sends nothing.
    pub fn save_ai_prompt_templates(
        &self,
        templates: Vec<crate::templates::ComposeTemplate>,
    ) -> Result<Vec<crate::templates::ComposeTemplate>> {
        crate::templates::save_prompts(&self.store, &self.account_id()?, templates)
    }

    /// The name the user gave the account ("Work"), if any.
    pub fn account_name(&self) -> Result<Option<String>> {
        self.store.kv_get(&self.account_id()?, NAME_KEY)
    }

    /// Gives the account a name; blank removes it. Kept on the phone only.
    pub fn set_account_name(&self, name: String) -> Result<()> {
        let account_id = self.account_id()?;
        match clean_name(&name) {
            Some(name) => self.store.kv_set(&account_id, NAME_KEY, &name),
            None => self.store.kv_delete(&account_id, NAME_KEY),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_trimmed_put_on_one_line_and_cut() {
        assert_eq!(clean_name("  Work \n mail "), Some("Work mail".into()));
        assert_eq!(clean_name("   "), None);
        assert_eq!(clean_name(&"x".repeat(100)).unwrap().chars().count(), NAME_MAX);
    }
}
