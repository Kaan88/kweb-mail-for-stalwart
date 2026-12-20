//! M14, Sign in with ChatGPT across the bridge (see `assistant::chatgpt`).
//!
//! [`Core::ai_chatgpt_begin`] returns the address to open in the browser; [`Core::ai_chatgpt_finish`]
//! blocks until the browser comes back to the loopback listener (or [`Core::ai_chatgpt_cancel`]),
//! exchanges the code and stores the grant as the service's key. While it waits the host keeps the
//! process awake (a short foreground service), since a frozen process cannot answer the browser.
//! The loopback page sends the browser on to `ovh.kweb.mail:/oauth/chatgpt`, which brings the app
//! back to the front.

use std::sync::Arc;

use tokio::sync::Notify;

use super::Core;
use crate::{
    assistant::{
        self,
        chatgpt::{self, Pending},
        provider::Endpoint,
        settings::key_name,
    },
    model::AiSettings,
    Error, Result,
};

/// A sign-in that waits for the browser.
pub(super) struct Waiting {
    pending: Arc<Pending>,
    cancel: Arc<Notify>,
}

#[uniffi::export]
impl Core {
    /// Starts a sign-in to ChatGPT and returns the address to open in the browser (OpenAI's own
    /// sign-in page). A sign-in that was waiting is dropped. Reads OpenAI's discovery document;
    /// sends nothing about the user but the app's opaque host id.
    pub fn ai_chatgpt_begin(&self) -> Result<String> {
        let account_id = self.account_id()?;
        let host_id = chatgpt::host_id(&self.store, &account_id)?;
        let client_id = self.store.kv_get(&account_id, chatgpt::CLIENT_KEY)?.filter(|c| !c.is_empty());
        let endpoints = self.rt.block_on(chatgpt::discover())?;
        let pending = chatgpt::begin(&endpoints, client_id.as_deref(), &host_id)?;
        let url = pending.url().to_string();
        let mut waiting = self.chatgpt_lock();
        if let Some(old) = waiting.take() {
            old.cancel.notify_one();
        }
        *waiting = Some(Waiting { pending: Arc::new(pending), cancel: Arc::new(Notify::new()) });
        Ok(url)
    }

    /// Waits for the browser of the sign-in [`Core::ai_chatgpt_begin`] started (at most 15
    /// minutes), exchanges the code and stores the grant: for the ChatGPT service `service_id`
    /// (sign in again), or for a new one when it is empty, named "ChatGPT", with no model yet and
    /// nothing agreed to. That service becomes the one in use. Refused when ChatGPT did not grant
    /// the use of the plan (the sign-in alone is not enough), with `Error::Invalid` "cancelled"
    /// after [`Core::ai_chatgpt_cancel`], and when no sign-in waits. Returns the settings with
    /// that service.
    pub fn ai_chatgpt_finish(&self, service_id: String) -> Result<AiSettings> {
        let account_id = self.account_id()?;
        let (pending, cancel) = match &*self.chatgpt_lock() {
            Some(w) => (w.pending.clone(), w.cancel.clone()),
            None => return Err(Error::invalid("no ChatGPT sign-in is waiting; start it again")),
        };
        let result = self.rt.block_on(async {
            let returned = pending.wait(chatgpt::WAIT, &cancel).await;
            if returned.is_err() {
                // The browser never came back: OpenAI may have shown an error page for a registration it no longer
                // knows, without sending the error here. The next sign-in registers the app again (grants keep their
                // own client id), so a stale registration cannot block every later attempt.
                let _ = self.store.kv_delete(&account_id, chatgpt::CLIENT_KEY);
            }
            pending.exchange(returned?).await
        });
        // The sign-in is over, whatever came of it (unless a newer one took its place).
        {
            let mut waiting = self.chatgpt_lock();
            if waiting.as_ref().is_some_and(|w| Arc::ptr_eq(&w.pending, &pending)) {
                *waiting = None;
            }
        }
        let grant = self.chatgpt_registration_check(&account_id, result)?;
        if !grant.uses_plan() {
            // Signed in, but without the plan: end it at OpenAI and keep nothing.
            let _ = self.rt.block_on(chatgpt::revoke(&grant));
            return Err(Error::invalid(
                "ChatGPT signed you in but did not allow kweb mail to use your plan; sign in again and allow it",
            ));
        }
        self.store.kv_set(&account_id, chatgpt::CLIENT_KEY, &grant.client_id)?;
        // Signing in again: the grant it replaces is ended at OpenAI too (best effort).
        let before = match service_id.trim() {
            "" => Vec::new(),
            id => assistant::chatgpt_grants(&self.store, &*self.secrets, &account_id, Some(id)).unwrap_or_default(),
        };
        let after = match assistant::signed_in(&self.store, &*self.secrets, &account_id, service_id.trim(), &grant) {
            Ok(after) => after,
            Err(e) => {
                // Not kept here: not left alive at OpenAI either.
                let _ = self.rt.block_on(async {
                    tokio::time::timeout(std::time::Duration::from_secs(10), chatgpt::revoke(&grant)).await
                });
                return Err(e);
            }
        };
        for old in before.iter().filter(|old| old.refresh != grant.refresh) {
            let _ = self.rt.block_on(async {
                tokio::time::timeout(std::time::Duration::from_secs(10), chatgpt::revoke(old)).await
            });
        }
        Ok(after)
    }

    /// Stops the sign-in that waits, if any. Does not block.
    pub fn ai_chatgpt_cancel(&self) {
        if let Some(w) = self.chatgpt_lock().take() {
            w.cancel.notify_one();
        }
    }

    /// Where the user sees and manages the apps that use their ChatGPT plan.
    pub fn ai_chatgpt_usage_page(&self) -> String {
        chatgpt::USAGE_PAGE.to_string()
    }
}

impl Core {
    /// Passes `result` on; when it says that ChatGPT no longer knows the app's registration, the
    /// stored client id is dropped first, so that the next sign-in registers the app again.
    fn chatgpt_registration_check<T>(&self, account_id: &str, result: Result<T>) -> Result<T> {
        if matches!(&result, Err(Error::Invalid { msg }) if msg == chatgpt::NOT_REGISTERED) {
            let _ = self.store.kv_delete(account_id, chatgpt::CLIENT_KEY);
        }
        result
    }

    fn chatgpt_lock(&self) -> std::sync::MutexGuard<'_, Option<Waiting>> {
        self.chatgpt.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Where the requests of `settings` go, with a fresh access token for a ChatGPT sign-in
    /// (refreshed first when it ends soon). Every run calls this in place of `assistant::endpoint`.
    pub(super) fn ai_endpoint(&self, settings: &AiSettings) -> Result<Endpoint> {
        let mut endpoint = assistant::endpoint(settings, &*self.secrets)?;
        if settings.chatgpt {
            let name = key_name(&settings.service_id);
            let account_id = self.account_id()?;
            let token = self.rt.block_on(chatgpt::access(&*self.secrets, &name));
            endpoint.key = Some(self.chatgpt_registration_check(&account_id, token)?);
        }
        Ok(endpoint)
    }

    /// The access token of the stored ChatGPT service `service_id`, for its list of models; `None`
    /// when it is not one.
    pub(super) fn ai_chatgpt_token(&self, account_id: &str, service_id: &str) -> Result<Option<String>> {
        if service_id.is_empty() || !assistant::is_chatgpt(&self.store, &*self.secrets, account_id, service_id)? {
            return Ok(None);
        }
        let name = key_name(service_id);
        let token = self.rt.block_on(chatgpt::access(&*self.secrets, &name));
        self.chatgpt_registration_check(account_id, token).map(Some)
    }

    /// Ends at OpenAI the ChatGPT sign-ins of `service_id` (or of every service), best effort and
    /// briefly: the grants are removed locally whatever OpenAI says.
    pub(super) fn ai_chatgpt_end(&self, account_id: &str, service_id: Option<&str>) {
        let Ok(grants) = assistant::chatgpt_grants(&self.store, &*self.secrets, account_id, service_id) else { return };
        for grant in grants {
            let _ = self.rt.block_on(async {
                tokio::time::timeout(std::time::Duration::from_secs(10), chatgpt::revoke(&grant)).await
            });
        }
    }
}
