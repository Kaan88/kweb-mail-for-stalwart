//! The access token in memory and the refresh-token rotation behind it.

use std::{
    sync::{Arc, Mutex},
    time::Instant,
};

use crate::{
    secrets::{SecretError, SecretStore, REFRESH_TOKEN},
    Error, Result,
};

use super::{form, http, keep, secure_url, token_request_told, AccessToken, OAuthClient, TokenFailure, TokenResponse};

/// The waits before asking again after a refresh that failed without a word from the server, once a
/// try may have reached it.
const RETRY_AFTER: [std::time::Duration; 2] = [std::time::Duration::from_secs(1), std::time::Duration::from_secs(3)];
/// No retry after this long since the first try: the server's 60 s for a retry with the old
/// token run from its rotation, and a try can take up to 30 s.
const RETRY_WINDOW: std::time::Duration = std::time::Duration::from_secs(25);
/// How long a failed refresh is the answer for the callers that waited for it: they do not each
/// try again in turn (offline, every one of them would wait as long as the first).
const FAILURE_SHARED: std::time::Duration = std::time::Duration::from_secs(2);

/// Cheap to clone. Owns the in-memory access token and the renewal logic.
#[derive(Clone)]
pub struct Tokens {
    inner: Arc<Inner>,
}

struct Inner {
    client: OAuthClient,
    secrets: Arc<dyn SecretStore>,
    /// The cached access token. Held across a refresh: one rotation at a time.
    access: tokio::sync::Mutex<Option<AccessToken>>,
    /// A rotated refresh token the secret store would not take. The server has already retired
    /// the previous one, so this is the only valid grant: used before the store's and saved
    /// again later. Never held across an await, so `is_signed_in` can read it without waiting.
    unsaved: Mutex<Option<String>>,
    /// The last refresh that failed, and when it ended. Written and read only under `access`.
    failed: Mutex<Option<(Instant, Error)>>,
}

impl Tokens {
    /// For a client signed in earlier: the refresh token is read from `secrets` when needed.
    pub fn new(client: OAuthClient, secrets: Arc<dyn SecretStore>) -> Self {
        Self::build(client, secrets, None)
    }

    /// Right after a sign-in: the access token is already in hand.
    pub(super) fn started(
        client: OAuthClient,
        secrets: Arc<dyn SecretStore>,
        token: &TokenResponse,
        refresh: &str,
    ) -> Self {
        let tokens = Self::build(client, secrets, Some(keep(token)));
        // The grant is good even if the store is not: keep it in memory and retry later.
        tokens.inner.save_refresh(refresh);
        tokens
    }

    fn build(client: OAuthClient, secrets: Arc<dyn SecretStore>, access: Option<AccessToken>) -> Self {
        let inner = Inner {
            client,
            secrets,
            access: tokio::sync::Mutex::new(access),
            unsaved: Mutex::new(None),
            failed: Mutex::new(None),
        };
        Tokens { inner: Arc::new(inner) }
    }

    pub fn client(&self) -> &OAuthClient {
        &self.inner.client
    }

    /// False only when there is certainly no grant. A secret store that cannot be read right
    /// now is not a sign-out.
    pub fn is_signed_in(&self) -> bool {
        !self.inner.client.client_id.is_empty() && !matches!(self.inner.current_refresh(), Ok(None))
    }

    /// A valid access token, refreshing (and rotating the stored refresh token) when needed.
    /// The refresh runs as its own task: if the caller gives up half-way (a timeout, a restarted
    /// watcher), a token the server has already rotated is still stored instead of being lost.
    pub async fn access_token(&self) -> Result<AccessToken> {
        let inner = self.inner.clone();
        tokio::spawn(async move { inner.refresh_or_cached().await })
            .await
            .unwrap_or_else(|e| Err(Error::temporary(format!("token task: {e}"))))
    }

    /// The server answered 401 with the cached token: drop it so the next call refreshes. If a
    /// refresh is running, this waits for it and then drops its result too; the cost is one
    /// extra refresh, never a lost token.
    pub async fn invalidate(&self) {
        *self.inner.access.lock().await = None;
    }

    /// Revokes the refresh token on the server (best effort) and forgets everything locally.
    /// Holds the token lock throughout, so a refresh in flight can't store a new grant
    /// afterwards. Returns whether the server confirmed the revocation.
    pub async fn sign_out(&self) -> bool {
        let mut cached = self.inner.access.lock().await;
        let revoked = self.inner.revoke().await;
        self.inner.forget(&mut cached);
        revoked
    }
}

impl Inner {
    fn save_refresh(&self, token: &str) {
        let saved = self.secrets.set(REFRESH_TOKEN.to_string(), token.to_string());
        *self.unsaved.lock().unwrap() = saved.is_err().then(|| token.to_string());
    }

    /// The refresh token in use: one the store refused to take, else the store's. An error
    /// means the store could not be read just now (not that there is no token).
    fn current_refresh(&self) -> std::result::Result<Option<String>, SecretError> {
        if let Some(t) = self.unsaved.lock().unwrap().clone() {
            return Ok(Some(t));
        }
        self.secrets.get(REFRESH_TOKEN.to_string())
    }

    /// Tries again to save a refresh token the store refused earlier.
    fn retry_unsaved(&self) {
        let mut unsaved = self.unsaved.lock().unwrap();
        if let Some(token) = unsaved.as_deref() {
            if self.secrets.set(REFRESH_TOKEN.to_string(), token.to_string()).is_ok() {
                *unsaved = None;
            }
        }
    }

    /// Forgets the grant locally (the caller holds the token lock).
    fn forget(&self, cached: &mut Option<AccessToken>) {
        // If delete fails the token stays in the store, but the next sign-in overwrites it.
        let _ = self.secrets.delete(REFRESH_TOKEN.to_string());
        *self.unsaved.lock().unwrap() = None;
        *cached = None;
    }

    /// The failure of a refresh that ended after `asked` (while this caller waited for the lock)
    /// and not long ago.
    fn failure_since(&self, asked: Instant) -> Option<Error> {
        let failed = self.failed.lock().unwrap();
        failed.as_ref().filter(|(at, _)| *at >= asked && at.elapsed() < FAILURE_SHARED).map(|(_, e)| e.clone())
    }

    async fn refresh_or_cached(&self) -> Result<AccessToken> {
        let asked = Instant::now();
        let mut cached = self.access.lock().await; // held across the refresh: one rotation at a time
        if let Some(t) = cached.as_ref().filter(|t| Instant::now() < t.renew_at) {
            self.retry_unsaved();
            return Ok(t.clone());
        }
        // The refresh this caller waited for failed just now: that is its answer too.
        if let Some(e) = self.failure_since(asked) {
            return Err(e);
        }
        let refresh = match self.current_refresh() {
            Ok(Some(r)) if !self.client.client_id.is_empty() => r,
            Ok(_) => return Err(Error::sign_in_needed("not signed in")),
            Err(e) => return Err(Error::temporary(format!("secret store: {e}"))),
        };
        let started = Instant::now();
        let mut retries = RETRY_AFTER.iter();
        let mut maybe_rotated = false;
        let token = loop {
            let answer = token_request_told(
                &self.client.token_endpoint,
                &[("grant_type", "refresh_token"), ("refresh_token", &refresh), ("client_id", &self.client.client_id)],
            )
            .await;
            match answer {
                Ok(t) => break t,
                Err(TokenFailure { error: e @ Error::SignInNeeded { .. }, .. }) => {
                    // The server no longer takes this grant: drop it, so the app offers sign-in again.
                    self.forget(&mut cached);
                    return Err(e);
                }
                // The answer may have been lost after the server rotated the grant. Stalwart (1.2.2
                // on) takes the old token again as a retry only within 60 s of the rotation and
                // revokes the grant for it later, so the retry comes now, not at the next sync. A
                // request that never reached the server (no connection) cannot have rotated
                // anything: unless an earlier try may have, there is nothing to ask again for.
                Err(TokenFailure { error, reached }) => {
                    maybe_rotated |= reached;
                    match retries.next().filter(|_| maybe_rotated && started.elapsed() < RETRY_WINDOW) {
                        Some(wait) => tokio::time::sleep(*wait).await,
                        None => {
                            *self.failed.lock().unwrap() = Some((Instant::now(), error.clone()));
                            return Err(error);
                        }
                    }
                }
            }
        };
        *self.failed.lock().unwrap() = None;
        // The new access token is good whatever happens to the store below.
        let t = keep(&token);
        *cached = Some(t.clone());
        if let Some(rotated) = token.refresh_token.as_deref() {
            // The server has retired the old refresh token: the rotated one must not be lost.
            self.save_refresh(rotated);
        }
        Ok(t)
    }

    async fn revoke(&self) -> bool {
        let Ok(Some(refresh)) = self.current_refresh() else { return false };
        let Ok(endpoint) = secure_url(&self.client.revocation_endpoint) else { return false };
        let Ok(client) = http() else { return false };
        let resp = client
            .post(endpoint)
            .header(reqwest::header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(form(&[
                ("token", &refresh),
                ("token_type_hint", "refresh_token"),
                ("client_id", &self.client.client_id),
            ]))
            .send()
            .await;
        matches!(resp, Ok(r) if r.status().is_success())
    }
}
