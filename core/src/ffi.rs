//! The UniFFI interface: the only part of the core the Kotlin side sees.
//!
//! Every function here blocks until it is done, so the host calls them off its main thread
//! (Kotlin: `Dispatchers.IO`). The exceptions are noted. A [`Listener`] callback must not call
//! a blocking function of [`Core`] from inside the callback.

mod admin;
mod admin_actions;
mod admin_link;
mod admin_more;
mod ai_chat;
mod attention;
mod catchup;
mod chatgpt;
mod crypto;
mod crypto_card;
mod crypto_send;
mod crypto_trust;
mod data;
mod devcal;
mod download;
mod enterprise;
mod filter_rules;
mod notices;
mod sparkle;

pub use admin::{
    AdminAccess, AdminSummary, BlockedAddress, LogLine, Maintenance, QueuePage, QueuedMessage, QueuedRecipient,
    ServerAccount, ServerAccountKind, ServerAccountPage, ServerDomain,
};
pub use admin_actions::{ActionOutcome, AuthResult, DmarcCheck, DmarcCheckResult, SpamCheck, SpamCheckResult, SpamTag};
pub use admin_more::{
    ClusterNode, DkimKey, DomainDetail, DomainRow, ReportDetail, ReportFact, ReportGroup, ReportKind, ReportPage,
    ReportRow, TaskPage, TaskRow, TaskState,
};
pub use ai_chat::{ai_parse_findings, ai_parse_ideas, AiChatListener};
pub use download::{DownloadCancel, DownloadListener};
#[doc(hidden)]
pub use enterprise::probe;
pub use enterprise::{
    ChartPoint, DashboardHistory, DeletedItem, DeletedKind, DeletedPage, Delivery, DeliveryDetail, DeliveryPage,
    DeliveryStatus, DeliveryStep, LiveFigures, LiveListener, RecoveryState, ServerAlert, Tenant,
};
pub use filter_rules::{ExternalBlock, FilterCapabilities, FiltersState, RuleMove};

use std::{
    collections::{HashMap, HashSet},
    fs,
    future::Future,
    path::Path,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex, MutexGuard,
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use tokio::{net::TcpListener, runtime::Runtime};

use crate::{
    actions, assistant,
    auth::{self, loopback, OAuthClient, PendingSignIn, Tokens},
    compose, contacts, filters, folders,
    jmap::{self, is_unauthorized, Connection},
    model::{
        Account, AccountFeatures, AccountSecurity, Action, Address, AddressBook, Agenda, AiModelList, AiPreview,
        AiSettings, AiTask, Attachment, AwayMessage, Calendar, ConnectionStatus, Contact, ContactDetail, ContactList,
        ContactRow, DeleteInfo, DeleteOutcome, DeleteTarget, DeletedEvents, Draft, DraftKind, EventDeletion,
        EventDetail, EventInput, EventRole, FileEntry, FileListing, FileSpace, FilterRule, Filters, Identity,
        IdentityDetail, Label, ListFilter, Mailbox, MaskedAddress, MaskedAddresses, MessageBody, MessageHeader,
        MessageLabels, NewSecret, Notice, OutgoingKind, OutgoingMark, PendingSend, Person, PublicLink,
        PublicLinkLimits, Quota, RefusedRecipient, Reminder, ScheduledSend, SearchFilter, SearchResult, Share,
        ShareKind, ShareLevel, SharedAccount, SharedAction, SharedMailbox, SharedMessage, SharedMessages, Snippet,
        ThreadRow, TwoStepSetup, UndoReport, Unsubscribe, UpdateGuest,
    },
    notify::{self, OnScreen, Plan},
    push::{self, Deps, Listener, Timing},
    secrets::SecretStore,
    store::{DraftState, Store, Threading},
    sync, Error, Result,
};

/// Where the serialized [`OAuthClient`] of an account is kept in the store.
const OAUTH_CLIENT_KEY: &str = "oauth_client";
/// Named on the page the browser shows after a sign-in.
const APP_NAME: &str = "kweb mail";

/// Proves the bridge in M0: the first Compose screen shows this string.
#[uniffi::export]
pub fn core_version() -> String {
    format!("kweb-core {}", env!("CARGO_PKG_VERSION"))
}

/// What the host knows about the notification shade when it asks for a check.
#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum Shade {
    /// Nothing is known: trust what the core remembers.
    Unknown,
    /// The shade was emptied behind the back of the app (the phone restarted).
    Cleared,
    /// The Android ids of the notifications that are really there.
    Ids { ids: Vec<i32> },
}

/// Push through Google as an option to the permanent connection (dev/notes/google-push-contract.md).
mod webpush;
pub use webpush::*;

struct Session {
    account: Account,
    tokens: Tokens,
}

#[derive(Default)]
struct Inner {
    /// A sign-in the browser has not come back from yet, with the socket it will come back
    /// to (none when it comes back through a redirect the host catches itself).
    pending: Option<(PendingSignIn, Option<TcpListener>)>,
    session: Option<Session>,
    listener: Option<Arc<dyn Listener>>,
    watcher: Option<push::Handle>,
    /// The connection the reading calls share, with the access token it was made with.
    reader: Option<(String, Arc<Connection>)>,
    /// The contact each form was last opened with, by contact id: what `save_contact` compares
    /// the saved form with, so that only what the user changed is written.
    contact_bases: HashMap<String, Contact>,
    /// The state of the filter scripts when `filters` last read them: what a save compares with,
    /// so that a change made elsewhere since is noticed.
    filters_state: Option<String>,
}

/// The key (in the account's key/value table) of the sender new messages start with.
const DEFAULT_IDENTITY_KEY: &str = "default_identity";

/// The longest a send waits for the server to take over the hold: a connection that is not
/// there should not keep the user waiting, and the message is held here meanwhile. It does not
/// depend on the undo time: the window is counted from when the server took the message (or,
/// when it did not, from the end of the call), so a slow hand-over no longer eats into it.
const HAND_OVER_BUDGET: Duration = Duration::from_secs(8);

/// [`HAND_OVER_BUDGET`] for a signed or encrypted message, whose whole finished bytes (files
/// included) go up in the call.
const HAND_OVER_BUDGET_PROTECTED: Duration = Duration::from_secs(15);

/// The longest a reply or forward waits for the delivery headers of its source: they only
/// improve the choice of the sender, so a slow or absent server must not hold the draft back.
const DELIVERY_HEADERS_BUDGET: Duration = Duration::from_secs(4);

/// One per process. Owns the cache, the sign-in and the live connection.
#[derive(uniffi::Object)]
pub struct Core {
    rt: Runtime,
    store: Arc<Store>,
    secrets: Arc<dyn SecretStore>,
    /// Shared with the tasks that poke the live loop when a held-back message is due.
    inner: Arc<Mutex<Inner>>,
    /// The assistant task that is running, if any.
    ai: assistant::Slot,
    /// The one conversation with the assistant, of the signed-in account. Memory only: it holds
    /// the suggestions and what can be undone, and goes on sign-out (see `ffi/ai_chat.rs`).
    chat: Mutex<Option<assistant::chat::Chat>>,
    /// The cards of the sparkle runs (`ffi/sparkle.rs`): one list for all runs of the signed-in account
    /// and the service in use, each card named after its run. Memory only, like `chat`.
    runs: Mutex<Option<assistant::chat::Chat>>,
    /// What `ai_apply_all` did, so that `ai_undo_batch` can take all of it back.
    batches: Mutex<sparkle::Batches>,
    /// What the encryption feature keeps in memory (see `ffi/crypto.rs`).
    crypto: crate::crypto::State,
    /// A ChatGPT sign-in that waits for the browser (see `ffi/chatgpt.rs`).
    chatgpt: Mutex<Option<chatgpt::Waiting>>,
}

#[uniffi::export]
impl Core {
    /// Opens (or creates) the cache at `db_path` and picks up the signed-in account, if any.
    #[uniffi::constructor]
    pub fn new(db_path: String, secrets: Arc<dyn SecretStore>) -> Result<Arc<Self>> {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .thread_name("kweb-core")
            .build()
            .map_err(|e| Error::temporary(format!("starting the core: {e}")))?;
        let store = Arc::new(Store::open(Path::new(&db_path))?);
        let session = match store.load_account()? {
            Some(account) => stored_client(&store, &account.id)?
                .map(|client| Session { account, tokens: Tokens::new(client, secrets.clone()) }),
            None => None,
        };
        Ok(Arc::new(Core {
            rt,
            store,
            secrets,
            inner: Arc::new(Mutex::new(Inner { session, ..Inner::default() })),
            ai: assistant::Slot::default(),
            chat: Mutex::new(None),
            runs: Mutex::new(None),
            batches: Mutex::default(),
            crypto: crate::crypto::State::default(),
            chatgpt: Mutex::new(None),
        }))
    }

    /// The signed-in account. Does not block.
    pub fn account(&self) -> Option<Account> {
        self.lock().session.as_ref().map(|s| s.account.clone())
    }

    /// Starts a sign-in and returns the URL to open in the browser. The browser comes back to
    /// a socket on this device (`http://127.0.0.1:<port>/callback`); [`Core::finish_sign_in`]
    /// waits for it.
    pub fn begin_sign_in(&self, server_url: String) -> Result<String> {
        let previous = match self.store.load_account()? {
            Some(account) => stored_client(&self.store, &account.id)?,
            None => None,
        };
        let (pending, listener) = self.rt.block_on(async {
            let (listener, redirect_uri) = loopback::bind().await?;
            let pending = auth::begin_sign_in(&server_url, &redirect_uri, previous.as_ref()).await?;
            Ok::<_, Error>((pending, listener))
        })?;
        let url = pending.authorize_url.clone();
        self.lock().pending = Some((pending, Some(listener)));
        Ok(url)
    }

    /// Starts a sign-in whose answer the host catches itself and returns the URL to open in
    /// the browser. `redirect_uri` is a private-use scheme the host is registered for, such
    /// as `ovh.kweb.mail:/oauth/callback`. This is the way on Android: a socket in the app
    /// cannot be relied on while the browser is in front, because Android may freeze the
    /// process. Finish with [`Core::complete_sign_in`].
    pub fn begin_sign_in_with_redirect(&self, server_url: String, redirect_uri: String) -> Result<String> {
        let previous = match self.store.load_account()? {
            Some(account) => stored_client(&self.store, &account.id)?,
            None => None,
        };
        let pending = self.rt.block_on(auth::begin_sign_in(&server_url, &redirect_uri, previous.as_ref()))?;
        let url = pending.authorize_url.clone();
        self.lock().pending = Some((pending, None));
        Ok(url)
    }

    /// Finishes a sign-in started with [`Core::begin_sign_in_with_redirect`]. `callback_url`
    /// is the full URL the browser was sent back to. A URL that does not belong to the
    /// sign-in in progress is refused and the sign-in stays open.
    pub fn complete_sign_in(&self, callback_url: String) -> Result<Account> {
        let pending = {
            let mut inner = self.lock();
            match inner.pending.take() {
                Some((pending, _)) if belongs_to(&callback_url, pending.state()) => pending,
                other => {
                    inner.pending = other;
                    return Err(Error::invalid("this is not the answer to the sign-in in progress"));
                }
            }
        };
        self.signed_in(pending, callback_url)
    }

    /// Waits (up to five minutes) for the browser to come back, finishes the sign-in and
    /// returns the account. The live connection starts if a listener was given to
    /// [`Core::start`] before.
    pub fn finish_sign_in(&self) -> Result<Account> {
        let (pending, listener) = {
            let mut inner = self.lock();
            match inner.pending.take() {
                Some((pending, Some(listener))) => (pending, listener),
                other => {
                    inner.pending = other;
                    return Err(Error::invalid("no sign-in is waiting for the browser on this device"));
                }
            }
        };
        let state = pending.state().to_string();
        let callback = self.rt.block_on(async {
            let wait = loopback::wait_for_callback(listener, &state, APP_NAME);
            tokio::time::timeout(auth::SIGN_IN_TIMEOUT, wait)
                .await
                .map_err(|_| Error::temporary("no answer from the browser within 5 minutes"))?
        })?;
        self.signed_in(pending, callback)
    }
    /// Revokes the grant on the server (best effort) and wipes the cache.
    pub fn sign_out(&self) -> Result<()> {
        self.stop();
        // The user's private keys and kept passphrases go with the account, before it is forgotten.
        if let Ok(account_id) = self.account_id() {
            self.crypto_wipe_secrets(&account_id);
            // A ChatGPT sign-in is ended at OpenAI too (best effort, a few seconds at most).
            self.ai_chatgpt_end(&account_id, None);
        }
        self.ai_chatgpt_cancel();
        // The subscription for push through Google is destroyed on the server while the grant
        // still works (best effort, bounded): a dead one is never dropped by the server itself.
        let _ = self.web_push_drop_within(Some(webpush::SIGN_OUT_BUDGET));
        let session = {
            let mut inner = self.lock();
            inner.pending = None;
            inner.reader = None;
            inner.contact_bases.clear();
            inner.filters_state = None;
            inner.session.take()
        };
        // With the session gone a new `ai_run` fails, and one that already holds the slot is
        // stopped here. The provider key stays on the device only as long as the account does,
        // so it goes before the (slow) revoke; both steps are tried and the first error is returned.
        self.ai.cancel_all();
        self.ai_chat_forget();
        let key = assistant::forget_key(&*self.secrets).and(self.admin_disconnect());
        // The keys of the push subscription go with the account.
        let push_keys = crate::webpush::forget(None, &*self.secrets);
        let deleted = match session {
            Some(session) => {
                self.rt.block_on(session.tokens.sign_out());
                self.store.delete_account(&session.account.id)
            }
            None => Ok(()),
        };
        key.and(push_keys).and(deleted)
    }

    /// Starts the live connection and reports to `listener` from now on. Without an account
    /// it only remembers the listener; the connection starts once a sign-in finishes.
    /// Does not block.
    pub fn start(&self, listener: Arc<dyn Listener>) {
        let mut inner = self.lock();
        inner.listener = Some(listener);
        if inner.watcher.is_none() {
            self.spawn_watcher(&mut inner);
        }
    }

    /// Remembers `listener` without starting the live connection, so that every pass, also one
    /// of [`Core::check_once`] or of a push message in a process that never started the
    /// connection, hands its plan to the listener while it still holds the pass lock. The host
    /// that registers one shows what the listener is given and does not apply a returned plan
    /// again: one pass, one application, in the order of the passes. Does not block.
    pub fn listen(&self, listener: Arc<dyn Listener>) {
        self.lock().listener = Some(listener);
    }

    /// Ends the live connection. The listener is kept for the next [`Core::start`] or sign-in.
    pub fn stop(&self) {
        let watcher = self.lock().watcher.take();
        if let Some(watcher) = watcher {
            self.rt.block_on(watcher.stop());
        }
    }

    /// Asks the live connection for a pass now (the app came to the foreground). Does not block.
    pub fn poke(&self) {
        if let Some(watcher) = &self.lock().watcher {
            watcher.poke();
        }
    }

    /// The state of the live connection. Does not block.
    pub fn status(&self) -> ConnectionStatus {
        let inner = self.lock();
        match (&inner.session, &inner.watcher) {
            (None, _) => ConnectionStatus::SignedOut,
            (Some(_), Some(watcher)) => watcher.status(),
            (Some(_), None) => ConnectionStatus::Offline { reason: "not started".into() },
        }
    }

    /// One pass without the live connection: for the 15-minute job and the boot receiver.
    /// Returns what to post and cancel; the listener, if any, is told as well, inside the pass.
    /// A host with a listener ([`Core::listen`]) shows what the listener got and not the returned
    /// plan, which comes back only after the bodies were fetched.
    pub fn check_once(&self, shade: Shade) -> Result<Plan> {
        let deps = {
            let inner = self.lock();
            let session = inner.session.as_ref().ok_or_else(not_signed_in)?;
            self.deps(session, inner.listener.clone().unwrap_or_else(|| Arc::new(Silent)))
        };
        let on_screen = match &shade {
            Shade::Unknown => OnScreen::Unknown,
            Shade::Cleared => OnScreen::Cleared,
            Shade::Ids { ids } => OnScreen::Ids(ids),
        };
        self.rt.block_on(push::check_once(&deps, on_screen))
    }

    /// Mailboxes from the cache.
    pub fn mailboxes(&self) -> Result<Vec<Mailbox>> {
        self.store.list_mailboxes(&self.account_id()?)
    }

    /// Message headers of a mailbox from the cache, newest first.
    pub fn messages(&self, mailbox_id: String, limit: u32, offset: u32) -> Result<Vec<MessageHeader>> {
        self.store.list_messages(&self.account_id()?, &mailbox_id, limit, offset)
    }

    /// Applies an action to the cache at once and sends it to the server as soon as possible.
    /// Works offline and when the live connection is not running (the next check sends it).
    pub fn submit(&self, action: Action) -> Result<()> {
        actions::submit(&self.store, &self.account_id()?, &action)?;
        self.poke();
        Ok(())
    }

    /// The user swiped a mail notification away: it is not shown again.
    pub fn notification_swiped(&self, message_id: String) -> Result<()> {
        notify::swiped(&self.store, &self.account_id()?, &message_id)
    }

    // ---- M3: reading ----

    /// Several actions at once (a swipe on a conversation), in order. Stops at the first one
    /// that fails and returns its error; the ones before it stay applied and queued. Each is
    /// its own cache change, so a list read in between can show some of them.
    pub fn submit_all(&self, actions: Vec<Action>) -> Result<()> {
        let result = actions::submit_all(&self.store, &self.account_id()?, &actions);
        self.poke();
        result
    }

    /// Marks every unread message of the mailboxes (a folder, or a folder with the folders in it)
    /// as read. The cached ones go through the action path, so they work offline and the
    /// notifications go; their ids are returned, so that the caller can offer Undo
    /// (`MarkUnread` on exactly those). When the server can be reached the unread mail older than
    /// the folder's cache window is marked there too, at most `MARK_ALL_SERVER_CAP` messages a
    /// folder: best effort, not undone, and a failure there is not an error. Mail newer than the
    /// window that the cache does not hold yet arrived after the last pass: the user has not seen
    /// it, so it is left unread (it comes in with the next pass, notification and all).
    pub fn mark_all_read(&self, mailbox_ids: Vec<String>) -> Result<Vec<String>> {
        check_mailbox_set(&mailbox_ids)?;
        let account_id = self.account_id()?;
        let cached = self.store.unread_ids_in(&account_id, &mailbox_ids)?;
        // One by one, so that an error part-way still says which were marked: Undo must cover them.
        let mut done = Vec::with_capacity(cached.len());
        let mut failure = None;
        for id in &cached {
            match actions::submit(&self.store, &account_id, &Action::MarkRead { message_id: id.clone() }) {
                Ok(()) => done.push(id.clone()),
                Err(e) => {
                    failure = Some(e);
                    break;
                }
            }
        }
        self.poke();
        if let Some(e) = failure {
            // Nothing done: the error. Some done: those ids (the rest stay unread), so Undo is offered.
            return if done.is_empty() { Err(e) } else { Ok(done) };
        }
        let (store, account) = (&self.store, &account_id);
        let mailboxes = &mailbox_ids;
        let _ = self.with_connection_within(Some(Duration::from_secs(30)), |conn| async move {
            let mut rest = Vec::new();
            for mailbox in mailboxes {
                // No window: the cache holds the whole folder, so there is nothing older to mark.
                let Some(oldest) = store.get_window(account, mailbox)? else { continue };
                // `before` is strict: one second more also takes the mail with the window's own oldest
                // time that the cache does not hold (a cached one is skipped below).
                let before = crate::compose::rules::iso_utc(oldest + 1);
                for id in conn.unread_ids_before(mailbox, &before, MARK_ALL_SERVER_CAP).await? {
                    // A cached message is the cache's and the queue's business.
                    if store.get_message(account, &id)?.is_none() && !rest.contains(&id) {
                        rest.push(id);
                    }
                }
            }
            conn.mark_seen(&rest).await
        });
        Ok(cached)
    }

    /// One cached message header, e.g. to find the thread of a tapped notification.
    pub fn message(&self, message_id: String) -> Result<Option<MessageHeader>> {
        self.store.get_message(&self.account_id()?, &message_id)
    }

    /// The conversations of a mailbox from the cache, newest first. Only the part of the
    /// mailbox the cache holds without gaps is listed; [`Core::load_older`] extends it.
    pub fn threads(&self, mailbox_id: String, filter: ListFilter, limit: u32, offset: u32) -> Result<Vec<ThreadRow>> {
        self.store.list_threads(&self.account_id()?, &mailbox_id, filter, limit, offset)
    }

    /// The conversations of several mailboxes at once, newest first: a folder and the folders
    /// inside it. A conversation counts once however many of them it is in, and only the part
    /// that every one of the mailboxes holds without gaps is listed ([`Core::load_older_in`]
    /// extends it). At least one and at most 500 mailboxes, else `Error::Invalid`.
    pub fn threads_in(
        &self,
        mailbox_ids: Vec<String>,
        filter: ListFilter,
        limit: u32,
        offset: u32,
    ) -> Result<Vec<ThreadRow>> {
        check_mailbox_set(&mailbox_ids)?;
        self.store.list_threads_in(&self.account_id()?, &mailbox_ids, filter, limit, offset)
    }

    /// Whether the server may have older mail in one of these mailboxes than the cache lists.
    pub fn has_older_in(&self, mailbox_ids: Vec<String>) -> Result<bool> {
        check_mailbox_set(&mailbox_ids)?;
        Ok(self.store.window_limit(&self.account_id()?, &mailbox_ids)?.is_some())
    }

    /// Fetches the next older page into the cache for the mailbox of the set that limits the
    /// list (network), then says whether any mailbox of the set may still have older mail.
    pub fn load_older_in(&self, mailbox_ids: Vec<String>) -> Result<bool> {
        check_mailbox_set(&mailbox_ids)?;
        let account_id = self.account_id()?;
        let Some((limiting, _)) = self.store.window_limit(&account_id, &mailbox_ids)? else { return Ok(false) };
        let (store, account, mailbox) = (&self.store, &account_id, &limiting);
        self.with_connection(|conn| async move { sync::load_older(&conn, store, account, mailbox).await })?;
        Ok(self.store.window_limit(&account_id, &mailbox_ids)?.is_some())
    }

    /// Whether the server may have older mail in this mailbox than the cache lists. From the cache.
    pub fn has_older(&self, mailbox_id: String) -> Result<bool> {
        Ok(self.store.get_window(&self.account_id()?, &mailbox_id)?.is_some())
    }

    /// Fetches the next older page of a mailbox into the cache (network). Returns whether there
    /// may be still more. The listener's `cache_changed` is not called: the caller reloads.
    pub fn load_older(&self, mailbox_id: String) -> Result<bool> {
        let account_id = self.account_id()?;
        if self.store.get_window(&account_id, &mailbox_id)?.is_none() {
            return Ok(false);
        }
        let (store, account_id, mailbox_id) = (&self.store, &account_id, &mailbox_id);
        self.with_connection(|conn| async move { sync::load_older(&conn, store, account_id, mailbox_id).await })
    }

    /// Every cached message of a thread, in all mailboxes, oldest first.
    pub fn thread_messages(&self, thread_id: String) -> Result<Vec<MessageHeader>> {
        self.store.thread_messages(&self.account_id()?, &thread_id)
    }

    /// Asks the server which messages the thread has and caches the headers that are missing
    /// (network). Returns whether the cache changed.
    pub fn refresh_thread(&self, thread_id: String) -> Result<bool> {
        let account_id = self.account_id()?;
        let (store, account_id, thread_id) = (&self.store, &account_id, &thread_id);
        self.with_connection(|conn| async move { sync::refresh_thread(&conn, store, account_id, thread_id).await })
    }

    /// The body of a message: from the cache when it is there, else from the server (and then
    /// cached). Offline with nothing cached is `Error::Temporary`; a message the server does
    /// not have is `Error::Invalid`.
    pub fn message_body(&self, message_id: String) -> Result<MessageBody> {
        let account_id = self.account_id()?;
        if let Some(body) = self.store.get_body(&account_id, &message_id)? {
            return Ok(body);
        }
        let ids = [message_id];
        let ids = &ids;
        let fetched = self.with_connection(|conn| async move { conn.bodies(ids).await })?;
        let body = fetched
            .into_iter()
            .next()
            .ok_or_else(|| Error::invalid(format!("the server has no message '{}'", ids[0])))?;
        self.store.put_body(&account_id, &body)?;
        Ok(body)
    }

    /// Searches on the server (all mail, or one mailbox), newest first. When the server cannot
    /// be reached the cached headers are searched instead and `from_cache` is set. A blank
    /// query finds nothing and asks nothing.
    pub fn search(&self, query: String, mailbox_id: Option<String>, limit: u32) -> Result<SearchResult> {
        self.search_with(query, SearchFilter::in_mailbox(mailbox_id.as_deref()), limit)
    }

    /// Like [`Core::search`], narrowed by a folder, a sender, an attachment, a date and unread (the
    /// server's own filter conditions; offline, the same over the cached headers).
    pub fn search_with(&self, query: String, mut narrow: SearchFilter, limit: u32) -> Result<SearchResult> {
        let account_id = self.account_id()?;
        let query = query.trim();
        // No words and no chip: nothing is asked for. Chips alone (unread, attachments, a sender, a date) are a search.
        if query.is_empty() && !narrow.narrows() {
            return Ok(SearchResult { messages: Vec::new(), from_cache: false });
        }
        // A folder that is gone (deleted elsewhere) is not searched: the server would refuse the
        // condition and the answer would look like a lost connection. Nothing of the scope left is
        // an error the caller can say in words, not a search of all mail it did not ask for.
        if !narrow.mailbox_ids.is_empty() {
            let known: Vec<String> = self.store.list_mailboxes(&account_id)?.into_iter().map(|m| m.id).collect();
            narrow.mailbox_ids.retain(|id| known.contains(id));
            if narrow.mailbox_ids.is_empty() {
                return Err(Error::invalid("that folder no longer exists"));
            }
        }
        let (store, id, narrowed) = (&self.store, &account_id, &narrow);
        let found = self.with_connection(|conn| async move {
            sync::search_with(&conn, store, id, query, narrowed, limit as usize).await
        });
        match found {
            Ok(messages) => Ok(SearchResult { messages, from_cache: false }),
            Err(e @ (Error::SignInNeeded { .. } | Error::Invalid { .. })) => Err(e),
            Err(_) => {
                let messages = self.store.search_messages_with(&account_id, query, &narrow, limit)?;
                Ok(SearchResult { messages, from_cache: true })
            }
        }
    }

    /// Downloads a blob (an attachment, an inline picture) to `dest_path` (network). The file
    /// appears only when complete: it is written next to it under a name of its own and
    /// renamed, so two downloads of the same file at once do not disturb each other.
    pub fn download_blob(&self, blob_id: String, dest_path: String) -> Result<()> {
        self.download_to_path(None, &blob_id, &dest_path)
    }
}

impl Core {
    /// Streams a blob to `dest_path` through a part file. `space` is `None` for mail and
    /// `Some(account)` for a file space (`Some(None)`: the user's own). The part file is made
    /// anew for each try, so a retry after a 401 starts from an empty file.
    fn download_to_path(&self, space: Option<Option<&str>>, blob_id: &str, dest_path: &str) -> Result<()> {
        self.download_to_path_tracked(space, blob_id, dest_path, &jmap::DownloadWatch::default(), None).map(|_| ())
    }

    /// [`Core::download_to_path`] with progress and a way to stop. `Ok(false)` when it was cancelled; the part
    /// file is removed then, as it is after any failure, and `dest_path` is not touched.
    fn download_to_path_tracked(
        &self,
        space: Option<Option<&str>>,
        blob_id: &str,
        dest_path: &str,
        watch: &jmap::DownloadWatch,
        listener: Option<&dyn download::DownloadListener>,
    ) -> Result<bool> {
        static SERIAL: AtomicU64 = AtomicU64::new(0);
        self.account_id()?;
        let part = format!("{dest_path}.{}-{}.part", std::process::id(), SERIAL.fetch_add(1, Ordering::Relaxed));
        let part_path = &part;
        let done = self
            .with_connection(|conn| async move {
                let url_account = match space {
                    None => conn.account_id(),
                    Some(account) => conn.file_download_account(account).await?,
                };
                if watch.is_cancelled() {
                    return Ok(jmap::DownloadOutcome::Cancelled);
                }
                let mut file =
                    fs::File::create(part_path).map_err(|e| Error::store(format!("saving the file: {e}")))?;
                let mut report = |done: u64, total: Option<u64>| {
                    if let Some(listener) = listener {
                        listener.progress(done, total);
                    }
                };
                conn.download_tracked(&url_account, blob_id, &mut file, watch, &mut report).await
            })
            .and_then(|outcome| match outcome {
                jmap::DownloadOutcome::Complete => fs::rename(&part, dest_path)
                    .map(|()| true)
                    .map_err(|e| Error::store(format!("saving the file: {e}"))),
                jmap::DownloadOutcome::Cancelled => Ok(false),
            });
        if !matches!(done, Ok(true)) {
            let _ = fs::remove_file(&part);
        }
        done
    }
}

/// The phone's zone for the dates a quote or a forward carries. A fixed offset ("GMT+03:00",
/// "UTC-05:30") is used as it is, since no IANA name carries it; UTC when the name cannot be
/// read, so a draft is still made.
fn draft_zone(time_zone: &str) -> compose::rules::Zone {
    let name = time_zone.trim();
    if let Some(offset) = fixed_offset(name) {
        return compose::rules::Zone::Offset(offset);
    }
    name.parse::<chrono_tz::Tz>().map_or(compose::rules::Zone::default(), compose::rules::Zone::Named)
}

/// `GMT+03:00`, `GMT-5`, `UTC+05:30`: a sign, hours to two digits, and a half hour.
fn fixed_offset(name: &str) -> Option<chrono::FixedOffset> {
    let rest = name.strip_prefix("GMT").or_else(|| name.strip_prefix("UTC"))?;
    let (sign, rest) = match rest.as_bytes().first()? {
        b'+' => (1, &rest[1..]),
        b'-' => (-1, &rest[1..]),
        _ => return None,
    };
    let (hours, minutes) = match rest.split_once(':') {
        Some((h, m)) => (h, Some(m)),
        None => (rest, None),
    };
    let number = |text: &str| {
        (!text.is_empty() && text.len() <= 2 && text.bytes().all(|b| b.is_ascii_digit()))
            .then(|| text.parse::<i32>().ok())
            .flatten()
    };
    let hours = number(hours)?;
    let minutes = match minutes {
        None => 0,
        Some(m) if m.len() == 2 => number(m)?,
        Some(_) => return None,
    };
    if hours > 18 || minutes > 59 {
        return None;
    }
    chrono::FixedOffset::east_opt(sign * (hours * 3600 + minutes * 60))
}

// ---- M4: sending ----
#[uniffi::export]
impl Core {
    /// The addresses the user can send as, from the cache (a pass keeps them current). The
    /// first is the default (see [`Core::set_default_identity`]).
    pub fn identities(&self) -> Result<Vec<Identity>> {
        self.ordered_identities(&self.account_id()?)
    }

    /// Starts a draft and stores it in the cache. A reply or forward is filled in from its
    /// source: recipients, subject ("Re: ", "Fwd: " added once), the original quoted in the
    /// text, and for a forward the original's attachments. The source's body is fetched when
    /// the cache does not have it (network, only then). `Existing` opens a server draft.
    /// `time_zone` is the zone the phone is in (an IANA name, or a fixed offset the phone names
    /// as "GMT+03:00"): the quote and the forward header carry the original's moment in it (UTC
    /// when the name can be read as neither).
    pub fn new_draft(&self, kind: DraftKind, time_zone: String) -> Result<Draft> {
        let zone = draft_zone(&time_zone);
        let account_id = self.account_id()?;
        self.refresh_identities_for_draft(&account_id);
        let identities = self.ordered_identities(&account_id)?;
        let (id, at) = (compose::new_id()?, now());
        // (the source was encrypted, its text was decrypted for the quote)
        let mut encrypted = (false, false);
        let mut quote = None;
        let mut draft = match kind {
            DraftKind::New => compose::blank(&identities, id, at),
            DraftKind::Reply { message_id } => {
                let (header, body) = self.source(&account_id, &message_id)?;
                let (body, was, opened) = self.answer_source(&message_id, body);
                encrypted = (was, opened);
                let delivered = self.delivered_to(&identities, &header, &body);
                let (draft, kept) =
                    compose::answer(false, (&header, &body), &identities, Some(&delivered), id, at, zone);
                quote = kept;
                draft
            }
            DraftKind::ReplyAll { message_id } => {
                let (header, body) = self.source(&account_id, &message_id)?;
                let (body, was, opened) = self.answer_source(&message_id, body);
                encrypted = (was, opened);
                let delivered = self.delivered_to(&identities, &header, &body);
                let (draft, kept) =
                    compose::answer(true, (&header, &body), &identities, Some(&delivered), id, at, zone);
                quote = kept;
                draft
            }
            DraftKind::Forward { message_id } => {
                let (header, body) = self.source(&account_id, &message_id)?;
                let (body, was, opened) = self.answer_source(&message_id, body);
                encrypted = (was, opened);
                let delivered = self.delivered_to(&identities, &header, &body);
                let (draft, kept) = compose::forward((&header, &body), &identities, Some(&delivered), id, at, zone);
                quote = kept;
                draft
            }
            DraftKind::Existing { message_id } => {
                // The draft this copy is of, as the phone has it, is the one opened (it is newer than the
                // copy while still to be saved). One that is being sent is not opened for writing: the
                // user takes it back first. One that was thrown away is not made again from its copy,
                // which goes with the next pass.
                if let Some(known) = self.store.draft_row_by_copy(&account_id, &message_id)? {
                    if known.discarded {
                        return Err(Error::invalid("this draft was thrown away"));
                    }
                    if known.state != DraftState::Draft {
                        return Err(Error::invalid("this message is being sent: undo the send to change it"));
                    }
                }
                return self.open_draft(&account_id, &message_id, &identities, id, at);
            }
        };
        draft.protection = self.starting_protection(&account_id, &draft.identity_id, encrypted.0);
        draft.protection.quotes_decrypted = encrypted.1;
        // A message that was encrypted is quoted as text: what was decrypted here is never kept.
        if encrypted.0 {
            quote = None;
        }
        self.store.draft_insert_quoted(&account_id, &draft, quote.as_ref(), None, false)?;
        Ok(draft)
    }

    /// Stores the draft in the cache at once and has the next pass put it in Drafts on the
    /// server. Never needs the network. Returns the draft as stored. A draft that was thrown
    /// away, or that is being sent, is `Error::Invalid`.
    pub fn save_draft(&self, draft: Draft) -> Result<Draft> {
        check_draft_id(&draft.id)?;
        let account_id = self.account_id()?;
        let draft = self.prepared_draft(&account_id, draft)?;
        let saved = self.store.draft_save(&account_id, &draft, now())?;
        self.poke();
        Ok(saved)
    }

    /// The user chose another sender: the draft as the screen shows it, with `identity_id` as its
    /// sender and, when the signature of the sender it had stands there untouched, the new
    /// sender's signature in its place (the formatting below it moves with the text). The result is
    /// stored like [`Core::save_draft`], so the screen, the cache and what is sent are one text.
    /// Never needs the network.
    pub fn change_sender(&self, draft: Draft, identity_id: String) -> Result<Draft> {
        check_draft_id(&draft.id)?;
        let account_id = self.account_id()?;
        // Whatever the screen did before (a sender changed elsewhere) is settled first.
        let draft = self.prepared_draft(&account_id, draft)?;
        let identities = self.store.identities_list(&account_id)?;
        let quote = self.store.draft_get(&account_id, &draft.id)?.and_then(|row| row.quote);
        let draft = with_sender(&identities, draft, identity_id, quote.as_ref().map(|q| q.plain.as_str()));
        let saved = self.store.draft_save(&account_id, &draft, now())?;
        self.poke();
        Ok(saved)
    }

    /// The drafts in the cache that are not waiting to be sent, newest first.
    pub fn drafts(&self) -> Result<Vec<Draft>> {
        self.store.drafts_list(&self.account_id()?)
    }

    /// What each of `message_ids` is on its way out, from the cache only (never the network): a
    /// draft (the server copy of a draft here that is not thrown away, or a message in Drafts the
    /// phone has no draft of), a thrown-away draft whose copy is still to go, or a message sent
    /// from here that is not settled. Messages that are none of these are left out. A message
    /// the server holds for a later time is not known here (see [`Core::scheduled_sends`]).
    pub fn outgoing_marks(&self, message_ids: Vec<String>) -> Result<Vec<OutgoingMark>> {
        let account_id = self.account_id()?;
        let drafts = self.store.mailbox_by_role(&account_id, "drafts")?.map(|m| m.id);
        let mut marks = Vec::new();
        for message_id in message_ids {
            let in_drafts = || -> Result<bool> {
                Ok(match (&drafts, self.store.get_message(&account_id, &message_id)?) {
                    (Some(drafts), Some(header)) => header.mailbox_ids.contains(drafts),
                    _ => false,
                })
            };
            let kind = match self.store.draft_row_by_copy(&account_id, &message_id)? {
                // Only a copy in Drafts is a thrown-away draft: one in Sent (a held message thrown away) may have left
                // after all, and stays shown as it is until the pass knows.
                Some(row) if row.discarded => in_drafts()?.then_some(OutgoingKind::Discarded),
                Some(row) if row.state == DraftState::Draft => Some(OutgoingKind::Draft),
                Some(_) => Some(OutgoingKind::Sending),
                None => in_drafts()?.then_some(OutgoingKind::Draft),
            };
            if let Some(kind) = kind {
                marks.push(OutgoingMark { message_id, kind });
            }
        }
        Ok(marks)
    }

    /// One draft from the cache.
    pub fn draft(&self, draft_id: String) -> Result<Option<Draft>> {
        Ok(self.store.draft_get(&self.account_id()?, &draft_id)?.map(|row| row.draft))
    }

    /// Throws a draft away, here at once and on the server with the next pass.
    ///
    /// A message the server holds back and that has not left yet is taken back from the server
    /// first, as by [`Core::undo_send`]: without a connection this is `Error::Temporary` and
    /// nothing is thrown away (the message would still leave at its time); one that has left in
    /// the meantime is `Error::Invalid`.
    pub fn discard_draft(&self, draft_id: String) -> Result<()> {
        let account_id = self.account_id()?;
        if let Some(row) = self.store.draft_get(&account_id, &draft_id)? {
            if row.state == DraftState::Held && row.send_at.is_some_and(|at| at > now()) {
                self.undo_send(draft_id.clone())?;
            }
        }
        self.store.draft_discard(&account_id, &draft_id)?;
        self.poke();
        Ok(())
    }

    /// Uploads a file and adds it to the draft (network). Returns the draft with it.
    /// A file larger than the server takes is `Error::Invalid`.
    pub fn add_attachment(
        &self,
        draft_id: String,
        file_path: String,
        name: String,
        mime_type: String,
    ) -> Result<Draft> {
        let file = self.upload_attachment(draft_id.clone(), file_path, name, mime_type)?;
        self.add_uploaded(draft_id, file)
    }

    /// The first half of [`Core::add_attachment`] (network, may take minutes): uploads a file for
    /// the draft and changes nothing in it, so the draft can be saved meanwhile. What it returns
    /// goes to [`Core::add_uploaded`].
    pub fn upload_attachment(
        &self,
        draft_id: String,
        file_path: String,
        name: String,
        mime_type: String,
    ) -> Result<Attachment> {
        let account_id = self.account_id()?;
        match self.store.draft_get(&account_id, &draft_id)? {
            Some(row) if row.state == DraftState::Draft => {}
            _ => return Err(Error::invalid("no such draft is being written")),
        }
        let name = if name.is_empty() {
            Path::new(&file_path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
        } else {
            name
        };
        let mime_type = if mime_type.trim().is_empty() { "application/octet-stream".to_string() } else { mime_type };
        let (path, mime) = (&file_path, &mime_type);
        // No pass lock is held while the file goes up: it may take minutes.
        let uploaded = self.with_connection(|conn| async move {
            let (limit, size) = (conn.max_upload(), fs::metadata(path).map_err(read_error)?.len());
            if limit > 0 && size > limit {
                return Err(Error::invalid(format!("the file is larger than the server takes ({limit} bytes)")));
            }
            conn.upload(fs::read(path).map_err(read_error)?, mime).await
        })?;
        Ok(Attachment {
            blob_id: uploaded.blob_id,
            name,
            mime_type,
            size: uploaded.size,
            content_id: None,
            is_inline: false,
        })
    }

    /// Adds a file from [`Core::upload_attachment`] to the draft as it is stored now. Never needs
    /// the network. A draft that was thrown away, or that is being sent, is `Error::Invalid`.
    pub fn add_uploaded(&self, draft_id: String, file: Attachment) -> Result<Draft> {
        let account_id = self.account_id()?;
        let draft = self.store.draft_add_attachment(&account_id, &draft_id, file, now())?;
        self.poke();
        Ok(draft)
    }

    /// Real attachments of the original message that can be carried into a reply draft: empty
    /// for a new message, a forward, a reply to a shared message (no local source), an encrypted
    /// original, or when the original has no non-inline files.
    pub fn reply_source_attachments(&self, draft_id: String) -> Result<Vec<Attachment>> {
        let account_id = self.account_id()?;
        let Some(row) = self.store.draft_get(&account_id, &draft_id)? else { return Ok(Vec::new()) };
        if row.discarded
            || row.state != DraftState::Draft
            || row.draft.is_forward
            || row.draft.protection.quotes_decrypted
        {
            return Ok(Vec::new());
        }
        let Some(source_id) = row.draft.source_message_id else { return Ok(Vec::new()) };
        let (_header, body) = self.source(&account_id, &source_id)?;
        if self.source_is_encrypted(&source_id, &body) {
            return Ok(Vec::new());
        }
        Ok(compose::files(&body))
    }

    /// Carries the original message's real attachments into a reply draft by reusing their
    /// existing server blob ids (the same way a forward carries them: no download or re-upload).
    /// Files already on the draft (same `blob_id`) are skipped; inline pictures, signatures and
    /// encrypted originals are refused. Checks the server's upload size limit like `add_attachment`.
    pub fn attach_original_files(&self, draft_id: String) -> Result<Draft> {
        let account_id = self.account_id()?;
        let row = match self.store.draft_get(&account_id, &draft_id)? {
            Some(row) if !row.discarded && row.state == DraftState::Draft => row,
            _ => return Err(Error::invalid("no such draft is being written")),
        };
        if row.draft.is_forward {
            return Err(Error::invalid("only a reply can attach the original's files"));
        }
        let Some(source_id) = row.draft.source_message_id.clone() else {
            return Err(Error::invalid("only a reply can attach the original's files"));
        };
        if row.draft.protection.quotes_decrypted {
            return Err(Error::invalid("attachments of an encrypted message cannot be carried into a reply"));
        }
        let (_header, body) = self.source(&account_id, &source_id)?;
        if self.source_is_encrypted(&source_id, &body) {
            return Err(Error::invalid("attachments of an encrypted message cannot be carried into a reply"));
        }
        let files: Vec<Attachment> = compose::files(&body)
            .into_iter()
            .filter(|file| !row.draft.attachments.iter().any(|existing| existing.blob_id == file.blob_id))
            .collect();
        if files.is_empty() {
            return Ok(row.draft);
        }
        // Check the server's size limit as for other attachments (without downloading or uploading).
        let limit = self.with_connection(|conn| async move { Ok(conn.max_upload()) })?;
        if limit > 0 {
            if let Some(too_big) = files.iter().find(|f| f.size > limit) {
                return Err(Error::invalid(format!(
                    "'{}' is larger than the server takes ({limit} bytes)",
                    too_big.name
                )));
            }
        }
        let draft = self.store.draft_add_attachments(&account_id, &draft_id, &files, now(), true)?;
        self.poke();
        Ok(draft)
    }

    /// Hands the draft over for sending in `delay_secs` seconds, during which
    /// [`Core::undo_send`] takes it back. When the server can be reached it is handed to the
    /// server at once, to be held back for those seconds (at most seven days): it leaves even if
    /// this device dies meanwhile, and the undo is a real one. Without a connection it is held
    /// here and goes out with the first pass after that. A draft with no recipient or a
    /// malformed address is `Error::Invalid`. If the server refuses it, it is a draft again with
    /// `send_error` set (at once when the server was reached, else with a later pass, and the
    /// listener's `cache_changed` is called).
    pub fn send(&self, draft: Draft, delay_secs: u32) -> Result<PendingSend> {
        self.send_with(draft, delay_secs, &crypto_send::Typed::default())
    }
}

impl Core {
    /// For tests: as if the time had passed in which a submission request without an answer may
    /// still be carried out by the server (`Store::submit_quiet_passed`).
    #[cfg(feature = "test-hooks")]
    pub fn submit_quiet_passed(&self) {
        self.store.submit_quiet_passed();
    }

    /// A message whose hand-over got no answer waits for its quiet time (`store::SUBMIT_QUIET`)
    /// before anything is done about it again: a pass is poked for when that ends. Returns the
    /// time until which its fate is not known (Unix seconds), or 0.
    fn poke_when_known(&self, account_id: &str, draft_id: &str) -> i64 {
        let Some(left) = self.store.submit_quiet_left(account_id, draft_id) else { return 0 };
        let secs = u32::try_from(left.as_secs()).unwrap_or(u32::MAX).saturating_add(1);
        self.poke_in(secs);
        now() + i64::from(secs)
    }

    /// [`Core::send`], with the passphrase typed for it (see `crypto_send`).
    fn send_with(&self, draft: Draft, delay_secs: u32, typed: &crypto_send::Typed) -> Result<PendingSend> {
        let account_id = self.account_id()?;
        check_draft_id(&draft.id)?;
        // Decrypted text never goes out unencrypted without the user's own yes (M9).
        if draft.protection.quotes_decrypted && !draft.protection.encrypt && !draft.protection.plain_confirmed {
            return Err(Error::invalid(
                "This reply quotes a message that was encrypted. Encrypt it, or confirm that it may go out unencrypted.",
            ));
        }
        compose::rules::check_recipients(&draft)?;
        if !self.store.identities_list(&account_id)?.iter().any(|i| i.id == draft.identity_id) {
            return Err(Error::invalid("choose an address to send from"));
        }
        let draft = self.prepared_draft(&account_id, draft)?;
        let at = now();
        // A second tap on a message that is on its way already changes nothing (its time included).
        let on_its_way =
            self.store.draft_get(&account_id, &draft.id)?.is_some_and(|r| !r.discarded && r.state != DraftState::Draft);
        let hand_over = (1..=jmap::MAX_HOLD_SECS).contains(&delay_secs) && !on_its_way;
        let budget = if draft.protection.any() { HAND_OVER_BUDGET_PROTECTED } else { HAND_OVER_BUDGET };
        // Until the hand-over below is done the row waits longer than the window and its budget, so no pass sends it
        // meanwhile; the hand-over or the end of the call sets the real time (the window counted from then).
        let provisional = if hand_over { budget.as_secs() as i64 + 1 } else { 0 };
        let send_at = |t: i64| t + i64::from(delay_secs) + provisional;
        // A signed or encrypted message is made now, before anything is stored as sending: when it cannot be
        // made (a key, a passphrase, a recipient's key is missing) the error is returned and the draft stays as it is.
        let mut pending = if draft.protection.any() {
            let raw = self.protected_message(&account_id, &draft, typed)?;
            self.store.draft_send_protected(&account_id, &draft, &raw, send_at(now()), at)?
        } else {
            self.store.draft_send(&account_id, &draft, send_at(now()), at)?
        };
        if hand_over {
            self.hand_over(&account_id, &draft.id, delay_secs, budget);
            // Not taken by the server (no connection, a refusal that may pass, too slow): held here for the
            // whole window from now. A row the hand-over did take has its time already (`compose::later`).
            self.store.draft_wait_here(&account_id, &draft.id, now() + 1 + i64::from(delay_secs))?;
            match self.store.draft_get(&account_id, &draft.id)? {
                // The server refused it: the user is told now, and has the draft back.
                Some(row) if row.state == DraftState::Draft => {
                    if let Some(why) = row.draft.send_error {
                        return Err(Error::invalid(why));
                    }
                }
                Some(row) if row.state != DraftState::Scheduling => {
                    pending = PendingSend { send_at: row.send_at.unwrap_or(pending.send_at), ..pending };
                    if row.state == DraftState::Submitting {
                        pending.unsure_until = self.poke_when_known(&account_id, &draft.id);
                    }
                }
                _ => {}
            }
        }
        let wait = u32::try_from((pending.send_at - now()).max(0)).unwrap_or(u32::MAX);
        self.poke_in(wait);
        // The server's release is not to the second: once more a little later, for the row.
        self.poke_in(wait.saturating_add(3));
        Ok(pending)
    }
}

#[uniffi::export]
impl Core {
    /// Takes a message back before it has gone and returns it as a draft. One the server holds
    /// back is cancelled there and put back in Drafts (this needs the connection: without it
    /// the call fails and the message still leaves at its time). Too late is `Error::Invalid`.
    ///
    /// A message whose hand-over is not settled yet (its answer did not come, so the server may
    /// still take it, or the server cannot be asked) cannot be taken back now: the call fails with
    /// `Error::Temporary`, the wish is kept with the row ([`PendingSend::taking_back`]) and a pass
    /// takes it back as soon as that is known; [`Core::undo_reports`] then says how it went.
    pub fn undo_send(&self, draft_id: String) -> Result<Draft> {
        let account_id = self.account_id()?;
        match self.store.draft_get(&account_id, &draft_id)? {
            Some(row) if matches!(row.state, DraftState::Held | DraftState::Submitting) => {
                let (store, account, id) = (&self.store, &account_id, &draft_id);
                let back = self.with_connection(|conn| async move {
                    let _sending = store.send_lock().lock().await;
                    compose::later::take_back(&conn, store, account, id).await
                });
                let unsettled =
                    self.store.draft_get(&account_id, &draft_id)?.filter(|r| r.state == DraftState::Submitting);
                let back = match back {
                    // Settled by a pass in between when the wish cannot be kept: the plain "try again" below.
                    Err(Error::Temporary { msg })
                        if unsettled.is_some() && self.store.draft_want_back(&account_id, &draft_id)? =>
                    {
                        self.poke_when_known(&account_id, &draft_id);
                        self.poke();
                        return Err(Error::temporary(format!(
                            "it is not known yet whether the server has the message ({msg}): it is taken back as soon as it is, and you are told how it went"
                        )));
                    }
                    Err(Error::Temporary { msg }) => Err(Error::temporary(format!(
                        "the server could not be reached to take the message back ({msg}): try again before it leaves"
                    ))),
                    other => other,
                }?;
                self.poke();
                Ok(back)
            }
            _ => self.store.draft_undo_send(&account_id, &draft_id),
        }
    }

    /// How the take-backs that had to wait ended (see [`Core::undo_send`]), each once: the app says
    /// so ("taken back, it is in Drafts" or "it had already gone out").
    pub fn undo_reports(&self) -> Result<Vec<UndoReport>> {
        self.store.undo_reports_take(&self.account_id()?)
    }

    /// The messages that are still held back (here or by the server) or waiting for a connection.
    pub fn pending_sends(&self) -> Result<Vec<PendingSend>> {
        self.store.pending_sends(&self.account_id()?)
    }

    /// The recipients the server refused when it took this message from the user (a message in
    /// Sent that went to the others): empty for any other message. From the cache only. The
    /// thread says "not delivered to ..." from it.
    pub fn refused_recipients(&self, message_id: String) -> Result<Vec<RefusedRecipient>> {
        let found = compose::refused_recipients(&self.store, &self.account_id()?, &message_id);
        Ok(found.into_iter().map(|(address, reply)| RefusedRecipient { address, reply }).collect())
    }

    /// Addresses that match what the user typed in a recipient field, best first: the address
    /// book (kept in the cache by a pass, when the server has one) and the people in cached
    /// mail. From the cache only.
    pub fn suggest_recipients(&self, text: String, limit: u32) -> Result<Vec<Address>> {
        compose::suggest(&self.store, &self.account_id()?, &text, limit)
    }

    /// Display names from this account's cached contacts for the given addresses (trimmed,
    /// case-insensitive). Returned entries carry the lower-case trimmed address in `email` and
    /// the contact's display name in `name`; addresses with no named contact are omitted.
    /// Display only, from the local cache, never touches the network or another account.
    pub fn contact_names(&self, emails: Vec<String>) -> Result<Vec<Address>> {
        let found = self.store.contact_names_for(&self.account_id()?, &emails)?;
        Ok(found.into_iter().map(|(email, name)| Address { name, email }).collect())
    }

    /// Suggests a corrected recipient address when `email`'s domain looks like a misspelt common
    /// mail provider, skipping the user's own domains and addresses already known from contacts
    /// or cached mail. Cache only: no network, no DNS.
    pub fn suggest_recipient_typo(&self, email: String) -> Result<Option<String>> {
        compose::suggest_typo(&self.store, &self.account_id()?, &email)
    }

    /// How much of the account's storage is used (network).
    pub fn quota(&self) -> Result<Vec<Quota>> {
        self.with_connection(|conn| async move { conn.quotas().await })
    }
}

/// A draft id is made by the core: hex. Anything of that kind is taken.
fn check_draft_id(id: &str) -> Result<()> {
    let fine =
        !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if fine {
        Ok(())
    } else {
        Err(Error::invalid("not a draft id"))
    }
}

/// `draft` (whose sender is still the one it had) with `identity_id` as its sender: the old
/// sender's signature, if it stands there untouched, becomes the new one's, and the formatting
/// below it moves with the text. The one place a sender change touches the body. `quoted` is the
/// quoted original the draft holds (a signature inside it is never swapped).
fn with_sender(identities: &[Identity], mut draft: Draft, identity_id: String, quoted: Option<&str>) -> Draft {
    let signature_of = |id: &str| identities.iter().find(|i| i.id == id).map_or(String::new(), |i| i.signature.clone());
    let (old, new) = (signature_of(&draft.identity_id), signature_of(&identity_id));
    if draft.identity_id != identity_id {
        if let Some(swapped) = compose::rules::swap_signature_beside(&draft.body, &old, &new, quoted) {
            // The ranges count UTF-16 units, the swap counts bytes: the moved text keeps its formats.
            let (at, removed, inserted) = swapped.units(&draft.body);
            draft.formats = compose::html::shift(&draft.formats, at, removed, inserted);
            draft.body = swapped.body;
        }
    }
    draft.identity_id = identity_id;
    draft
}

fn read_error(e: std::io::Error) -> Error {
    Error::invalid(format!("the file cannot be read: {e}"))
}

impl Core {
    /// Exchanges the code, finds the account and starts the live connection if a listener
    /// is waiting. Shared by both ways of coming back from the browser.
    fn signed_in(&self, pending: PendingSignIn, callback: String) -> Result<Account> {
        let (client, tokens, account) = self.rt.block_on(async {
            let signed = auth::complete_sign_in(pending, &callback, self.secrets.clone()).await?;
            let token = signed.tokens.access_token().await?;
            let conn = Connection::connect(&signed.client.server_url, &token.token).await?;
            let username = if signed.username.is_empty() { conn.username() } else { signed.username };
            let account = Account {
                id: conn.account_id(),
                server_url: signed.client.server_url.clone(),
                username,
                signed_in_at: now(),
            };
            Ok::<_, Error>((signed.client, signed.tokens, account))
        })?;

        self.stop();
        let account = self.remember(account, &client)?;
        let mut inner = self.lock();
        inner.session = Some(Session { account: account.clone(), tokens });
        inner.reader = None;
        self.spawn_watcher(&mut inner);
        Ok(account)
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        // Nothing is left half-done under this lock, so a panic elsewhere does not poison the state.
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The header and the body of a message to answer or pass on. The header must be in the
    /// cache; the body comes from the cache, else from the server.
    fn source(&self, account_id: &str, message_id: &str) -> Result<(MessageHeader, MessageBody)> {
        let header = self
            .store
            .get_message(account_id, message_id)?
            .ok_or_else(|| Error::invalid(format!("the message '{message_id}' is not in the cache")))?;
        Ok((header, self.message_body(message_id.to_string())?))
    }

    /// The addresses the server delivered `header`'s message to, for choosing the identity of a
    /// reply or forward. Asked only when To and Cc do not already name an identity (a reply
    /// whose answer is known costs no request), within a short budget, and never fails: without
    /// an answer the choice is made from To, Cc and the default, as before.
    fn delivered_to(&self, identities: &[Identity], header: &MessageHeader, body: &MessageBody) -> Vec<String> {
        let recipients = [body.to.as_slice(), body.cc.as_slice()].concat();
        if compose::rules::is_sent_to_an_identity(identities, &recipients) {
            return Vec::new();
        }
        let id = header.id.as_str();
        self.with_connection_within(
            Some(DELIVERY_HEADERS_BUDGET),
            |conn| async move { conn.delivery_addresses(id).await },
        )
        .unwrap_or_default()
    }

    /// A draft that is in Drafts on the server, as a local draft. One that was opened before is
    /// the same local draft, not a second one.
    fn open_draft(
        &self,
        account_id: &str,
        message_id: &str,
        identities: &[Identity],
        id: String,
        at: i64,
    ) -> Result<Draft> {
        if let Some(known) = self.store.draft_by_server_id(account_id, message_id)? {
            return Ok(known);
        }
        let ids = [message_id.to_string()];
        let ids = &ids;
        let (headers, bodies, header_ids) = self.with_connection(|conn| async move {
            let (headers, _) = conn.messages(ids).await?;
            Ok((headers, conn.bodies(ids).await?, conn.header_ids(&ids[0]).await?))
        })?;
        let (Some(header), Some(body)) = (headers.first(), bodies.first()) else {
            return Err(Error::invalid(format!("the server has no draft '{message_id}'")));
        };
        // Only a message the server has in Drafts is opened for writing. The cache can still show a
        // copy in Drafts for a moment after it was sent or scheduled (the row goes at once, the
        // cache with the next sync); opening that one and saving it would destroy the sent copy
        // and could send it again.
        let drafts = self.store.mailbox_by_role(account_id, "drafts")?.map(|m| m.id);
        if !drafts.is_some_and(|drafts| header.mailbox_ids.contains(&drafts)) {
            return Err(Error::invalid(format!("'{message_id}' is no longer a draft")));
        }
        // Saving it would put the part that was fetched in the place of the whole.
        if body.is_truncated {
            return Err(Error::invalid("this draft is too long to be changed here"));
        }
        let draft = compose::opened((header, body), identities, id, at);
        let threading = header_ids.map(|h| Threading { in_reply_to: h.in_reply_to, references: h.references });
        self.store.draft_insert(account_id, &draft, Some(&threading.unwrap_or_default()), false)?;
        Ok(draft)
    }

    /// Pokes the live loop in `delay_secs` seconds, so a message held back leaves on time.
    /// The loop is looked up when the time comes: it may have been restarted meanwhile.
    fn poke_in(&self, delay_secs: u32) {
        if delay_secs == 0 {
            return self.poke();
        }
        let inner = self.inner.clone();
        self.rt.spawn(async move {
            tokio::time::sleep(Duration::from_secs(u64::from(delay_secs))).await;
            if let Some(watcher) = &inner.lock().unwrap_or_else(|e| e.into_inner()).watcher {
                watcher.poke();
            }
        });
    }

    /// The cached identities, the default first.
    fn ordered_identities(&self, account_id: &str) -> Result<Vec<Identity>> {
        let mut list = self.store.identities_list(account_id)?;
        if let Some(default) = self.store.kv_get(account_id, DEFAULT_IDENTITY_KEY)? {
            if let Some(at) = list.iter().position(|i| i.id == default) {
                let first = list.remove(at);
                list.insert(0, first);
            }
        }
        Ok(list)
    }

    /// The draft as it is to be stored or sent: one kind of line ending, with the formatting moved
    /// with it, and the signature of the sender swapped when the sender was changed since the draft
    /// was stored and the old signature stands there untouched (the formatting below it moves too).
    fn prepared_draft(&self, account_id: &str, draft: Draft) -> Result<Draft> {
        let (body, formats) = compose::html::normalize(&draft.body, &draft.formats);
        let mut draft = Draft { body, formats, ..draft };
        let Some(stored) = self.store.draft_get(account_id, &draft.id)? else { return Ok(draft) };
        if stored.draft.identity_id == draft.identity_id {
            return Ok(draft);
        }
        // The sender was changed without `change_sender` (the CLI, an older caller): the swap is
        // made here, from the sender the cache has.
        let identities = self.store.identities_list(account_id)?;
        let new = std::mem::take(&mut draft.identity_id);
        draft.identity_id = stored.draft.identity_id;
        Ok(with_sender(&identities, draft, new, stored.quote.as_ref().map(|q| q.plain.as_str())))
    }

    /// Asks the server to hold a message that was just sent for the time it has left. Best
    /// effort and bounded: without a connection, or when anything fails, the row stays as it is
    /// and the message is held here and settled by the passes.
    ///
    /// One budget covers all of it (waiting for a pass that is running, renewing the token,
    /// making the connection, the work, and a second try after a 401). The server is asked to hold
    /// the message for the whole window counted from the request that hands it over, so the time
    /// all this took is not taken from the user's undo.
    fn hand_over(&self, account_id: &str, draft_id: &str, delay_secs: u32, budget: Duration) {
        let (store, account, id) = (&self.store, account_id, draft_id);
        let _ = self.with_connection_within(Some(budget), |conn| async move {
            let _sending = store.send_lock().lock().await;
            compose::later::hand_over(&conn, store, account, id, now(), delay_secs).await
        });
    }

    /// Runs `f` with a live connection. One connection is kept for as long as its access token
    /// is the current one. A 401 renews the token and runs `f` once more on a new connection;
    /// any other error is `f`'s own.
    fn with_connection<T, F, Fut>(&self, f: F) -> Result<T>
    where
        F: Fn(Arc<Connection>) -> Fut,
        Fut: Future<Output = Result<T>>,
    {
        self.with_connection_within(None, f)
    }

    /// [`Core::with_connection`], given up as `Error::Temporary` when it takes longer than
    /// `budget` in all (token, connection and work together).
    fn with_connection_within<T, F, Fut>(&self, budget: Option<Duration>, f: F) -> Result<T>
    where
        F: Fn(Arc<Connection>) -> Fut,
        Fut: Future<Output = Result<T>>,
    {
        let (tokens, server_url) = {
            let inner = self.lock();
            let session = inner.session.as_ref().ok_or_else(not_signed_in)?;
            (session.tokens.clone(), session.account.server_url.clone())
        };
        let run = async {
            let first = async { f(self.reader(&tokens, &server_url).await?).await }.await;
            match first {
                Err(e) if is_unauthorized(&e) => {
                    tokens.invalidate().await;
                    self.lock().reader = None;
                    f(self.reader(&tokens, &server_url).await?).await
                }
                other => other,
            }
        };
        self.rt.block_on(async {
            match budget {
                Some(budget) => tokio::time::timeout(budget, run)
                    .await
                    .unwrap_or_else(|_| Err(Error::temporary("the server did not answer in time"))),
                None => run.await,
            }
        })
    }

    /// The shared connection, made again when the access token is not the one it was made with.
    async fn reader(&self, tokens: &Tokens, server_url: &str) -> Result<Arc<Connection>> {
        let token = tokens.access_token().await?;
        if let Some((used, conn)) = &self.lock().reader {
            if *used == token.token {
                return Ok(conn.clone());
            }
        }
        let conn = Arc::new(Connection::connect(server_url, &token.token).await?);
        self.lock().reader = Some((token.token, conn.clone()));
        Ok(conn)
    }

    /// Fetches every contact card and keeps them in the cache. `Some` is why the server could
    /// not be reached, which leaves the cache as it is; a listing that a save or a delete
    /// overtook is not kept and made once more.
    fn refresh_contacts(&self, account_id: &str) -> Result<Option<Error>> {
        for _ in 0..2 {
            let generation = self.store.contact_generation();
            match self.with_connection(|conn| async move { conn.contact_cards().await }) {
                Ok(cards) if self.store.contact_cards_replace(account_id, &cards, generation)? => return Ok(None),
                Ok(_) => {}
                Err(e @ (Error::SignInNeeded { .. } | Error::Invalid { .. })) => return Err(e),
                Err(e) => return Ok(Some(e)),
            }
        }
        Ok(None)
    }

    /// The server says the contact is gone: it leaves the cache and the suggestions. Returns `e`.
    fn forget_contact(&self, account_id: &str, contact_id: &str, e: Error) -> Error {
        self.lock().contact_bases.remove(contact_id);
        match self.store.contact_card_forget(account_id, contact_id) {
            Ok(()) => e,
            Err(store_error) => store_error,
        }
    }

    /// Makes the notification plan from the cache alone and hands it to the listener. Without
    /// a listener nothing is done: the plan would be recorded as delivered to nobody.
    fn replan_from_cache(&self) -> Result<()> {
        let (account, listener) = {
            let inner = self.lock();
            let Some(session) = inner.session.as_ref() else { return Ok(()) };
            let Some(listener) = inner.listener.clone() else { return Ok(()) };
            (session.account.clone(), listener)
        };
        let plan = self.rt.block_on(async {
            let _one_at_a_time = self.store.pass_lock().lock().await;
            notify::run(&self.store, &account, OnScreen::Unknown, now())
        })?;
        if !plan.is_empty() {
            listener.notifications(plan);
        }
        Ok(())
    }

    fn account_id(&self) -> Result<String> {
        self.lock().session.as_ref().map(|s| s.account.id.clone()).ok_or_else(not_signed_in)
    }

    fn deps(&self, session: &Session, listener: Arc<dyn Listener>) -> Deps {
        Deps {
            store: self.store.clone(),
            tokens: session.tokens.clone(),
            account: session.account.clone(),
            listener,
            timing: Timing::default(),
        }
    }

    fn spawn_watcher(&self, inner: &mut Inner) {
        if let (Some(session), Some(listener)) = (&inner.session, &inner.listener) {
            let _runtime = self.rt.enter();
            inner.watcher = Some(push::spawn(self.deps(session, listener.clone())));
        }
    }

    /// Saves the account and its OAuth client. Signing in again to the same account keeps its
    /// cache and its sign-in time, so mail that is already on screen stays; another account
    /// replaces the old one (phase 1 has one account).
    fn remember(&self, mut account: Account, client: &OAuthClient) -> Result<Account> {
        if let Some(old) = self.store.load_account()? {
            if old.id == account.id {
                account.signed_in_at = old.signed_in_at;
            } else {
                self.store.delete_account(&old.id)?;
                // The admin key was the old account's: it is not kept for the new one.
                let _ = self.drop_admin_key();
            }
        }
        self.store.save_account(&account)?;
        let json = serde_json::to_string(client).map_err(|e| Error::store(e.to_string()))?;
        self.store.kv_set(&account.id, OAUTH_CLIENT_KEY, &json)?;
        Ok(account)
    }
}

/// Whether `callback_url` carries the `state` of the pending sign-in.
fn belongs_to(callback_url: &str, state: &str) -> bool {
    url::Url::parse(callback_url).is_ok_and(|url| url.query_pairs().any(|(k, v)| k == "state" && v == state))
}

fn stored_client(store: &Store, account_id: &str) -> Result<Option<OAuthClient>> {
    // An unreadable entry is treated as none: the user signs in again.
    Ok(store.kv_get(account_id, OAUTH_CLIENT_KEY)?.and_then(|json| serde_json::from_str(&json).ok()))
}

/// A set of mailboxes for a combined list: not empty, not absurdly big.
fn check_mailbox_set(ids: &[String]) -> Result<()> {
    if ids.is_empty() || ids.len() > MAX_MAILBOX_SET {
        return Err(Error::invalid("A list needs between 1 and 500 folders."));
    }
    Ok(())
}

/// The most unread messages one folder has marked on the server beyond the cache.
const MARK_ALL_SERVER_CAP: usize = 5000;

/// The most folders one combined list may span.
const MAX_MAILBOX_SET: usize = 500;

fn not_signed_in() -> Error {
    Error::sign_in_needed("not signed in")
}

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// For a check that runs with no listener registered: the caller gets the plan back anyway.
struct Silent;

impl Listener for Silent {
    fn calendar_changed(&self) {}
    fn notices(&self, _: Vec<Notice>) -> bool {
        false
    }
    fn status(&self, _: ConnectionStatus) {}
    fn notifications(&self, _: Plan) {}
    fn cache_changed(&self) {}
    fn reminder(&self, _: Reminder) {}
}

// ---- M5: calendar ----
#[uniffi::export]
impl Core {
    /// The user's calendars (network; the cached list when the server cannot be reached).
    pub fn calendars(&self) -> Result<Vec<Calendar>> {
        let account_id = self.account_id()?;
        match self.with_connection(|conn| async move { conn.calendars().await }) {
            Ok(list) => {
                self.store.calendars_replace(&account_id, &list)?;
                Ok(list)
            }
            Err(e @ (Error::SignInNeeded { .. } | Error::Invalid { .. })) => Err(e),
            Err(e) => match self.store.calendars_list(&account_id)? {
                // An empty cache says nothing: the list was never fetched, or the user has no calendar.
                list if list.is_empty() => Err(e),
                list => Ok(list),
            },
        }
    }

    /// Everything between `from` and `to` (Unix seconds, `to` exclusive) in the visible
    /// calendars, repeating events expanded, tasks included (a task with no due date has no
    /// place in time and is left out). `time_zone` is the IANA zone the phone is in: all-day
    /// entries and floating times are placed in it. The answer is kept in the cache; when the
    /// server cannot be reached the cache answers and `from_cache` is set (what it holds was
    /// placed in the zone that was asked for at the time). A span that ends before it starts, an
    /// unknown zone or a span longer than the server expands (a year) is `Error::Invalid`.
    pub fn agenda(&self, from: i64, to: i64, time_zone: String) -> Result<Agenda> {
        let account_id = self.account_id()?;
        let zone = jmap::check_span(from, to, &time_zone)?;
        match self.with_connection(|conn| async move { conn.agenda(from, to, zone).await }) {
            Ok((calendars, entries)) => {
                self.store.calendars_replace(&account_id, &calendars)?;
                self.store.agenda_replace(&account_id, from, to, &entries)?;
                Ok(Agenda { entries, from_cache: false })
            }
            Err(e @ (Error::SignInNeeded { .. } | Error::Invalid { .. })) => Err(e),
            Err(_) => {
                let mut entries = self.store.agenda_list(&account_id, from, to)?;
                jmap::sort_agenda(&mut entries, zone);
                Ok(Agenda { entries, from_cache: true })
            }
        }
    }

    /// One event or task in full (network). With `recurrence_id` (that of the [`Occurrence`]) it
    /// is that occurrence of a repeating event: the start (a task: due time), length, title,
    /// place, description and the user's answer as the agenda shows them, an override applied;
    /// `input.repeat` and the rest are the series'. An occurrence the series does not have, or
    /// that is excluded, is `Error::Invalid`.
    pub fn event(&self, event_id: String, recurrence_id: Option<String>) -> Result<EventDetail> {
        let (id, recurrence) = (&event_id, recurrence_id.as_deref());
        self.with_connection(|conn| async move { conn.event_detail(id, recurrence).await })
    }

    /// Creates an event or task (`event_id` is `None`) or changes one, the whole series when
    /// it repeats (network). Returns its id. A title that is blank, a start that is not a
    /// local date-time, an unknown zone, an all-day entry that is not whole days from
    /// midnight, a repeat rule that makes no sense or a calendar that is unknown or cannot be
    /// written is `Error::Invalid` with a message the user can read; a value the user did not change
    /// is not checked again. Moving the start of a repeating event moves its changed and deleted
    /// occurrences with it, and an event in several calendars stays in the others when its
    /// calendar is changed. An event someone else changed while it was being saved is read again
    /// once; a second clash is `Error::Temporary`. What the app cannot edit
    /// (participants, a complex repeat rule, other properties) is left as it is on the server.
    /// A task has no length; its `start` is its due time, empty for a task with no due date.
    pub fn save_event(&self, event_id: Option<String>, input: EventInput) -> Result<String> {
        let account_id = self.account_id()?;
        let (id, input) = (event_id.as_deref(), &input);
        let saved = self.with_connection(|conn| async move { conn.save_event(id, input).await })?;
        self.store.agenda_forget_event(&account_id, &saved)?;
        Ok(saved)
    }

    /// Changes an event like [`Core::save_event`]; `told` (the addresses from [`Core::event_update_guests`] the user
    /// agreed to) makes the server also send those guests an update (network). Empty `told` tells nobody. When the
    /// event's guests are no longer exactly `told`, nothing is written and the error is `Error::Invalid`: ask again.
    pub fn save_event_telling(&self, event_id: String, input: EventInput, told: Vec<String>) -> Result<String> {
        let account_id = self.account_id()?;
        let (id, input, told) = (&event_id, &input, &told);
        let saved = self.with_connection(|conn| async move { conn.save_event_telling(id, input, told).await })?;
        self.store.agenda_forget_event(&account_id, &saved)?;
        Ok(saved)
    }

    /// Who an update goes to if the user saves `input` as a change to this event (network): empty unless the user
    /// organises it with guests and the change is one they see. A server that cannot say who the user is is an error.
    pub fn event_update_guests(&self, event_id: String, input: EventInput) -> Result<Vec<UpdateGuest>> {
        let (id, input) = (&event_id, &input);
        self.with_connection(|conn| async move { conn.event_update_guests(id, input).await })
    }

    /// Deletes an event or task: the whole series, or with `recurrence_id` (the `recurrence_id`
    /// of the [`Occurrence`]) that one occurrence only (network). `agreed_guests` are the addresses
    /// the user agreed would be told. If anyone else would be told on a fresh read, nothing is
    /// deleted, nobody is told, and [`DeleteOutcome::GuestsChanged`] returns the current guests.
    pub fn delete_event(
        &self,
        event_id: String,
        recurrence_id: Option<String>,
        agreed_guests: Vec<String>,
    ) -> Result<DeleteOutcome> {
        let account_id = self.account_id()?;
        let (id, recurrence, agreed) = (&event_id, recurrence_id.as_deref(), &agreed_guests);
        let outcome = self.with_connection(|conn| async move { conn.delete_event(id, recurrence, agreed).await })?;
        if outcome == DeleteOutcome::Deleted {
            self.store.agenda_forget_event(&account_id, &event_id)?;
        }
        Ok(outcome)
    }

    /// Deletes several entries at once (network). Entries whose guests include someone not in
    /// `agreed_guests` are left alone and counted in `not_done`. Entries deleted without telling
    /// guests come back as `undo` snapshots for [`Core::restore_events`].
    pub fn delete_events(&self, items: Vec<EventDeletion>) -> Result<DeletedEvents> {
        let account_id = self.account_id()?;
        let items = &items;
        let done = self.with_connection(|conn| async move { conn.delete_events_keeping(items).await })?;
        for id in &done.deleted_ids {
            self.store.agenda_forget_event(&account_id, id)?;
        }
        Ok(done)
    }

    /// Who is on each target (whole event or one occurrence), with the guests who would be told
    /// (network). One the server could not be asked about is `Unknown`; one already gone is `Alone`.
    pub fn delete_roles(&self, targets: Vec<DeleteTarget>) -> Result<Vec<EventRole>> {
        let targets = &targets;
        self.with_connection(|conn| async move { conn.delete_roles(targets).await })
    }

    /// How the user stands to one event (and optionally one occurrence of a repeating event) when
    /// deleting it, with the guests who would be told (network).
    pub fn delete_role(&self, event_id: String, recurrence_id: Option<String>) -> Result<DeleteInfo> {
        let (id, rid) = (&event_id, recurrence_id.as_deref());
        self.with_connection(|conn| async move { conn.delete_role(id, rid).await })
    }

    /// Puts back what [`Core::delete_events`] kept (network): an event is made again with the same `uid`, an
    /// occurrence is let back into its series. Returns how many could not be put back.
    pub fn restore_events(&self, undo: Vec<String>) -> Result<u32> {
        let undo = &undo;
        self.with_connection(|conn| async move { conn.restore_events(undo).await })
    }

    /// Answers an invitation: `status` is "accepted", "tentative" or "declined". The server
    /// tells the organizer (network). An event the user is not invited to, or another answer,
    /// is `Error::Invalid`.
    pub fn respond_to_event(&self, event_id: String, status: String) -> Result<()> {
        let account_id = self.account_id()?;
        let (id, status) = (&event_id, &status);
        self.with_connection(|conn| async move { conn.respond_to_event(id, status).await })?;
        self.store.agenda_forget_event(&account_id, &event_id)
    }

    /// Moves a task to the due time `due` (a local date-time in the task's own zone), keeping the span to its start when
    /// it has one (network). An event or a repeating task is `Error::Invalid`; nothing else of the task changes.
    pub fn move_task_due(&self, event_id: String, due: String) -> Result<()> {
        let account_id = self.account_id()?;
        let (id, due) = (&event_id, &due);
        self.with_connection(|conn| async move { conn.move_task_due(id, due).await })?;
        self.store.agenda_forget_event(&account_id, &event_id)
    }

    /// Marks a task done or not done (network). An event is `Error::Invalid`.
    pub fn set_task_done(&self, event_id: String, done: bool) -> Result<()> {
        let account_id = self.account_id()?;
        let id = &event_id;
        self.with_connection(|conn| async move { conn.set_task_done(id, done).await })?;
        self.store.agenda_forget_event(&account_id, &event_id)
    }
}

// ---- M6: contacts and the away message ----
#[uniffi::export]
impl Core {
    /// The user's address books (network; the cached list when the server cannot be reached).
    pub fn address_books(&self) -> Result<Vec<AddressBook>> {
        let account_id = self.account_id()?;
        match self.with_connection(|conn| async move { conn.address_books().await }) {
            Ok(list) => {
                self.store.address_books_replace(&account_id, &list)?;
                Ok(list)
            }
            Err(e @ (Error::SignInNeeded { .. } | Error::Invalid { .. })) => Err(e),
            Err(e) => match self.store.address_books_list(&account_id)? {
                // An empty cache says nothing: the list was never fetched, or the user has none.
                list if list.is_empty() => Err(e),
                list => Ok(list),
            },
        }
    }

    /// The contacts whose name, organization, mail address or phone number contains `query`
    /// (all of them when it is blank), kept in the cache; from the cache with `from_cache` set
    /// when the server cannot be reached. A blank query lists the server's cards (the call to
    /// refresh the cache with); a search is answered from the cache once a listing is in it,
    /// as a listing downloads every card. Sorted by name without regard to case and accents as
    /// far as the core can tell (see `contacts::fold`: it does not cover other scripts or any
    /// language's own order of letters). Every word of the query must be found; a query of only
    /// digits and phone punctuation also finds a phone number by its digits. A cache that holds
    /// nothing is not an answer: that is the server's error.
    pub fn contacts(&self, query: String) -> Result<ContactList> {
        let account_id = self.account_id()?;
        let cached = !query.trim().is_empty() && self.store.contacts_listed(&account_id);
        let failure = if cached { None } else { self.refresh_contacts(&account_id)? };
        let index = self.store.contact_index(&account_id)?;
        match failure {
            Some(e) if index.is_empty() => Err(e),
            failure => Ok(ContactList { rows: contacts::select(index, &query), from_cache: failure.is_some() }),
        }
    }

    /// One contact in full (network; the cached card when the server cannot be reached). The
    /// contact is remembered as what the form was opened with (see `save_contact`).
    pub fn contact(&self, contact_id: String) -> Result<ContactDetail> {
        let account_id = self.account_id()?;
        let id = &contact_id;
        let fetched =
            self.with_connection(|conn| async move { Ok((conn.contact_card(id).await?, conn.address_books().await?)) });
        let (contact, books) = match fetched {
            Ok((entry, books)) => {
                self.store.contact_card_put(&account_id, &entry)?;
                self.store.address_books_replace(&account_id, &books)?;
                (entry.contact, books)
            }
            Err(e) if jmap::is_no_such_contact(&e) => return Err(self.forget_contact(&account_id, &contact_id, e)),
            Err(e @ (Error::SignInNeeded { .. } | Error::Invalid { .. })) => return Err(e),
            Err(e) => match self.store.contact_card_get(&account_id, &contact_id)? {
                Some(contact) => (contact, self.store.address_books_list(&account_id)?),
                None => return Err(e),
            },
        };
        self.lock().contact_bases.insert(contact_id.clone(), contact.clone());
        let may_write = books.iter().any(|b| b.id == contact.address_book_id && b.may_write);
        Ok(ContactDetail { id: contact_id, contact, may_write })
    }

    /// Creates a contact (`contact_id` is `None`) or changes one (network). Returns its id. A
    /// contact with neither a name nor a mail address, a malformed mail address or an unknown
    /// address book is `Error::Invalid`. What the app does not show stays on the card, and so
    /// does what was changed elsewhere since `contact` opened the form: of the saved contact
    /// only what differs from the one `contact` handed out last is written (a contact never
    /// opened is compared with the card as it is now).
    pub fn save_contact(&self, contact_id: Option<String>, contact: Contact) -> Result<String> {
        let account_id = self.account_id()?;
        let base = contact_id.as_deref().and_then(|id| self.lock().contact_bases.get(id).cloned());
        let (id, contact, base) = (contact_id.as_deref(), &contact, base.as_ref());
        let saved = self.with_connection(|conn| async move {
            let saved = conn.save_contact(id, contact, base).await?;
            // The write is done: a card that cannot be read back must not make it a failure.
            let fresh = conn.contact_card(&saved).await.ok();
            Ok((saved, fresh))
        });
        let (saved, fresh) = match (saved, &contact_id) {
            (Err(e), Some(id)) if jmap::is_no_such_contact(&e) => return Err(self.forget_contact(&account_id, id, e)),
            (saved, _) => saved?,
        };
        self.lock().contact_bases.remove(&saved);
        match fresh {
            Some(entry) => self.store.contact_card_put(&account_id, &entry)?,
            None => self.store.contact_card_forget(&account_id, &saved)?,
        }
        Ok(saved)
    }

    /// Deletes a contact (network).
    pub fn delete_contact(&self, contact_id: String) -> Result<()> {
        let account_id = self.account_id()?;
        let id = &contact_id;
        self.with_connection(|conn| async move { conn.delete_contact(id).await })?;
        self.store.contact_card_forget(&account_id, &contact_id)
    }

    /// The away message as the server has it (network).
    pub fn away_message(&self) -> Result<AwayMessage> {
        self.with_connection(|conn| async move { crate::filters::bulwark::store::away_as_it_answers(&conn).await })
    }

    /// Switches the away message on or off and sets its dates and text (network). An end
    /// before the start, or an enabled message without text, is `Error::Invalid`. A subject and
    /// text that are as the server has them are not written, so formatting another client gave
    /// the message stays; a text that is written replaces the HTML version.
    pub fn set_away_message(&self, message: AwayMessage) -> Result<()> {
        let message = &message;
        self.with_connection(|conn| async move { conn.set_away_message(message).await })
    }

    /// [`Core::set_away_message`], and the filters that ran before run again afterwards (Stalwart
    /// stops them when the away message is switched on; they are switched on again with the away
    /// message included). Switching them on again is best effort: the away message is saved.
    pub fn set_away_message_keeping_filters(&self, message: AwayMessage) -> Result<()> {
        self.account_id()?;
        let message = &message;
        let result = self.with_connection(|conn| async move {
            crate::filters::bulwark::store::away_keeping_filters(&conn, message, false).await
        });
        // The filter screen reads again before its next write.
        self.lock().filters_state = None;
        result.map(|_| ())
    }
}

// ---- M7: the AI assistant ----

/// Hears the answer of the assistant as it is written. Called on a core thread; it must not
/// call a blocking function of [`Core`] from inside.
#[uniffi::export(with_foreign)]
pub trait AiListener: Send + Sync {
    /// The next piece of the answer.
    fn text(&self, piece: String);
}

#[uniffi::export]
impl Core {
    /// How the assistant is set up: the service in use. From the cache; never the key.
    pub fn ai_settings(&self) -> Result<AiSettings> {
        assistant::load(&self.store, &*self.secrets, &self.account_id()?)
    }

    /// What [`Core::ai_settings`] would be if the service `service_id` were the one in use: that
    /// service's own stored name, address, model, effort, `has_key` and `consented`, with
    /// `enabled`, the `allow_` switches, the actions and the instructions as they are now, and
    /// the list of services. An empty `service_id` gives a new, empty service (`service_id`
    /// empty, nothing agreed to) for the screen to fill in. Changes nothing. An id that names no
    /// service is `Error::Invalid`. The settings screen calls this when the user picks another
    /// service, so each one shows what was entered for it.
    pub fn ai_service(&self, service_id: String) -> Result<AiSettings> {
        assistant::service(&self.store, &*self.secrets, &self.account_id()?, &service_id)
    }

    /// The models the service at `settings.base_url` offers, for the picker (`settings.service_id`
    /// and the address are read, nothing else). Sends no mail and needs no consent. `key`: a key
    /// the user just typed and has not saved; `None` uses the key stored for the service
    /// `settings.service_id`, and only when the address has the scheme, host and port stored for
    /// it (a stored key is never sent to an address it was not entered for, nor to another
    /// service's). `GET {base}/models`, without the models that cannot answer a chat request,
    /// with the effort levels the service lists (`reasoning.supported_efforts`, OpenRouter); of
    /// the answer only those levels are kept (for that service and address), so an effort is
    /// sent only where the service listed it. A service that cannot be asked is
    /// `Error::Temporary`.
    pub fn ai_models(&self, settings: AiSettings, key: Option<String>) -> Result<AiModelList> {
        let mut base_url = settings.base_url.trim().trim_end_matches('/').to_string();
        // The address first: a bad one is refused before the secret store is looked at.
        assistant::settings::check_base_url(&base_url)?;
        let account_id = self.account_id()?;
        let key = match self.ai_chatgpt_token(&account_id, settings.service_id.trim())? {
            // A ChatGPT sign-in has no address to type: its list comes from OpenAI with its token,
            // and the token goes to OpenAI whatever address the caller passed.
            Some(token) if key.is_none() => {
                base_url = assistant::chatgpt::API.to_string();
                Some(token)
            }
            _ => assistant::models_key(&self.store, &*self.secrets, &account_id, &settings, key)?,
        };
        let list = self.rt.block_on(assistant::models::list(&base_url, key.as_deref()))?;
        let service_id = settings.service_id.trim();
        assistant::remember_levels(&self.store, &*self.secrets, &account_id, service_id, &base_url, &list)?;
        Ok(list)
    }

    /// Stores the settings of the service `settings.service_id` and makes it the one in use; an
    /// empty `service_id` adds a new service (at most 20; a new one with no address stores only
    /// the shared switches). What is stored for every other service (name, address, model,
    /// effort, key, consent) stays as it is. `key`: `None` keeps this service's stored key, an
    /// empty string removes it, any other text replaces it (it goes to the secret store, never
    /// to the cache or a log). `consented` is stored as true only when this service's address
    /// and model are the ones already stored for it: a call that changes either clears it, and
    /// the host grants it by saving again with the same values after it showed what goes where.
    /// Switching to a service that was agreed to before, with its values unchanged, keeps its
    /// consent. A key that is kept (`None`) is removed when the scheme, host or port of this
    /// service's address changes. An empty name becomes one made from the address. An address
    /// that is not https (or plain http to this device or a private network address) and an id
    /// that names no service are `Error::Invalid`. Returns the settings as stored.
    pub fn set_ai_settings(&self, settings: AiSettings, key: Option<String>) -> Result<AiSettings> {
        assistant::save(&self.store, &*self.secrets, &self.account_id()?, settings, key)
    }

    /// Removes the service `service_id` with its key and its consent. When it was the one in use,
    /// the first service that is left becomes the one in use, with its own stored consent; with
    /// none left no service is in use. The conversation in memory is dropped when it was held
    /// with this service. Sends nothing. Refused with `Error::Invalid` while a task or the chat
    /// runs ("the assistant is working on something: stop it first"), and for an id that names no
    /// service. When the key cannot be removed from the secret store nothing changes. Returns
    /// the settings as they are now.
    pub fn ai_service_remove(&self, service_id: String) -> Result<AiSettings> {
        let account_id = self.account_id()?;
        let _slot = self
            .ai
            .begin("remove")
            .map_err(|_| Error::invalid("the assistant is working on something: stop it first"))?;
        self.ai_chatgpt_end(&account_id, Some(&service_id));
        // No refresh may store a new grant once it is removed.
        let _quiet = self.rt.block_on(assistant::chatgpt::quiet());
        let after = assistant::remove(&self.store, &*self.secrets, &account_id, &service_id)?;
        self.ai_chat_forget_service(&service_id);
        Ok(after)
    }

    /// What `task` would send, without sending anything. Reads the cache, and the server for a
    /// body the cache does not have.
    pub fn ai_preview(&self, task: AiTask) -> Result<AiPreview> {
        let account_id = self.account_id()?;
        let settings = assistant::load(&self.store, &*self.secrets, &account_id)?;
        if settings.base_url.is_empty() {
            return Err(Error::invalid("no service is set up for the assistant yet"));
        }
        let host = assistant::settings::host_label(&assistant::settings::check_base_url(&settings.base_url)?);
        let prepared = self.ai_prepare(&account_id, &task, &settings)?;
        Ok(AiPreview {
            host,
            model: settings.model,
            messages: prepared.messages,
            characters: prepared.characters,
            is_cut: prepared.is_cut,
        })
    }

    /// Runs `task`: sends it to the service and returns the whole answer; `listener` hears it
    /// piece by piece meanwhile. Blocks until the answer is complete, the service fails
    /// (`Error::Temporary` with a message the user can read; a refused key says so) or
    /// [`Core::ai_cancel`] is called with the same `run_id` (`Error::Invalid`). `run_id` is a
    /// name the host makes up for this run, new each time (a UUID): a cancel names the run it
    /// means, so a Stop that arrives late never hits the next run, and one that arrives before
    /// the run took its place still stops it. An answer the service cut off at its
    /// length limit is `Error::Temporary` too, never returned as if complete. Refused with
    /// `Error::Invalid` when the assistant is off, not consented to, or this kind of task is
    /// switched off.
    pub fn ai_run(&self, task: AiTask, run_id: String, listener: Arc<dyn AiListener>) -> Result<String> {
        // The slot first: from here on `ai_cancel` and `sign_out` see this run, and the account
        // is looked at only afterwards, so a run that starts once the session is gone fails.
        let running = self.ai.begin(&run_id)?;
        let account_id = self.account_id()?;
        let settings = assistant::load(&self.store, &*self.secrets, &account_id)?;
        assistant::check_allowed(&settings, &task)?;
        let prepared = self.ai_prepare(&account_id, &task, &settings)?;
        let endpoint = self.ai_endpoint(&settings)?;
        let mut on_text = |piece: &str| listener.text(piece.to_string());
        let (answer, usage) = self.rt.block_on(async {
            tokio::select! {
                biased;
                () = running.cancel.notified() => Err(Error::invalid("cancelled")),
                answer = assistant::provider::complete_with_usage(
                    &endpoint,
                    &prepared.system,
                    &prepared.user,
                    assistant::provider::TIMEOUTS,
                    &mut on_text,
                    true,
                ) => answer,
            }
        })?;
        running.note_usage(usage);
        Ok(answer)
    }

    /// In-memory counts for the current or most recent run, cleared on sign-out.
    pub fn ai_last_usage(&self) -> Option<crate::model::AiUsage> {
        self.ai.usage().reported()
    }

    /// Stops the run `run_id`: now if it is running, or as soon as it starts if it has not yet
    /// (remembered for a short list of recent ids). Another run is never touched. Does not block.
    pub fn ai_cancel(&self, run_id: String) {
        self.ai.cancel(&run_id);
    }

    /// Puts the assistant's settings of this account back to their defaults (off, no service,
    /// nothing agreed to) and removes every service with its key and every consent, the chat's included.
    /// The conversation in memory is dropped too. Sends nothing. Refused with `Error::Invalid`
    /// ("the assistant is working on something: stop it first") while a task or the chat runs:
    /// the reset holds the slot meanwhile, so nothing can start in the middle of it. When a key
    /// cannot be removed from the secret store the call fails and nothing else is changed.
    /// Returns the settings as they are now.
    pub fn ai_reset_settings(&self) -> Result<AiSettings> {
        let account_id = self.account_id()?;
        let _slot = self
            .ai
            .begin("reset")
            .map_err(|_| Error::invalid("the assistant is working on something: stop it first"))?;
        self.ai_chatgpt_end(&account_id, None);
        // No refresh may store a new grant once it is removed.
        let _quiet = self.rt.block_on(assistant::chatgpt::quiet());
        let after = assistant::reset(&self.store, &*self.secrets, &account_id)?;
        self.ai_chat_forget();
        // The earlier chats go with the rest of the assistant's settings.
        self.store.chat_delete_all(&account_id)?;
        Ok(after)
    }
}

impl Core {
    /// The request for `task`, with the mail it needs from the cache (the server for a body the
    /// cache lacks). A thread contributes its newest messages only.
    fn ai_prepare(
        &self,
        account_id: &str,
        task: &AiTask,
        settings: &AiSettings,
    ) -> Result<assistant::request::Prepared> {
        // An explanation of a text the user gave sends that text only, even when a message is named.
        let about_text = matches!(task, AiTask::Explain { text, .. } if !text.trim().is_empty());
        let (mails, earlier) = match task {
            // No mail goes with these (`request::build` refuses an Explain that has nothing).
            AiTask::Rewrite { .. } | AiTask::Explain { message_id: None, .. } => (Vec::new(), 0),
            AiTask::Explain { .. } if about_text => (Vec::new(), 0),
            AiTask::SummarizeMessage { message_id }
            | AiTask::DraftReply { message_id, .. }
            | AiTask::ReplyIdeas { message_id }
            | AiTask::Extract { message_id, .. }
            | AiTask::Explain { message_id: Some(message_id), .. } => {
                let (header, body) = self.source(account_id, message_id)?;
                (vec![assistant::request::mail_input(&header, &body)], 0)
            }
            AiTask::SummarizeThread { thread_id } | AiTask::ExtractThread { thread_id, .. } => {
                self.thread_mails(account_id, thread_id)?.0
            }
        };
        let mut limits = assistant::request::Limits::of(settings.context_size);
        let prefix = assistant::prompts::instruction_prefix(&settings.instructions);
        limits.request = limits.request.saturating_sub(prefix.chars().count());
        let mut prepared = assistant::request::build(task, mails, earlier, limits)?;
        prepared.prepend(&prefix);
        Ok(prepared)
    }

    /// The newest messages of a thread as the assistant reads them (oldest first) and how many
    /// were left out, with the subject of the thread. The same for a task and a chat about it.
    pub(crate) fn thread_mails(
        &self,
        account_id: &str,
        thread_id: &str,
    ) -> Result<((Vec<assistant::request::MailInput>, usize), String)> {
        let headers = self.store.thread_messages(account_id, thread_id)?;
        if headers.is_empty() {
            return Err(Error::invalid(format!("the conversation '{thread_id}' is not in the cache")));
        }
        let skip = headers.len().saturating_sub(assistant::request::THREAD_MESSAGES);
        let wanted = &headers[skip..];
        let bodies = self.bodies_of(account_id, wanted.iter().map(|h| h.id.clone()).collect())?;
        let mails: Vec<_> = wanted
            .iter()
            .filter_map(|h| bodies.iter().find(|b| b.message_id == h.id).map(|b| assistant::request::mail_input(h, b)))
            .collect();
        // A message whose body is gone counts as left out, so the preview says so.
        let missing = wanted.len() - mails.len();
        Ok(((mails, skip + missing), headers[0].subject.clone()))
    }

    /// The bodies of these messages, from the cache, the missing ones fetched in one go. A
    /// message the server no longer has is left out.
    fn bodies_of(&self, account_id: &str, ids: Vec<String>) -> Result<Vec<MessageBody>> {
        let mut found = Vec::new();
        let mut missing = Vec::new();
        for id in ids {
            match self.store.get_body(account_id, &id)? {
                Some(body) => found.push(body),
                None => missing.push(id),
            }
        }
        if !missing.is_empty() {
            let missing = &missing;
            let fetched = self.with_connection(|conn| async move { conn.bodies(missing).await })?;
            for body in fetched {
                self.store.put_body(account_id, &body)?;
                found.push(body);
            }
        }
        Ok(found)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secrets::MemorySecrets;

    #[test]
    fn version_names_the_crate() {
        assert!(core_version().starts_with("kweb-core "));
    }

    #[test]
    fn a_new_core_is_signed_out() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cache.db").to_string_lossy().into_owned();
        let core = Core::new(path, Arc::new(MemorySecrets::default())).unwrap();
        assert_eq!(core.account(), None);
        assert_eq!(core.status(), ConnectionStatus::SignedOut);
        assert!(matches!(core.mailboxes(), Err(Error::SignInNeeded { .. })));
        assert!(matches!(core.check_once(Shade::Unknown), Err(Error::SignInNeeded { .. })));
        assert!(matches!(core.finish_sign_in(), Err(Error::Invalid { .. })));
        core.sign_out().unwrap();
    }
}

// ---- M7: files ----

#[uniffi::export]
impl Core {
    /// The places that hold files: the user's own storage first, then one for every other user
    /// who shared a folder. Empty when the server has no file storage. Asks the server.
    pub fn file_spaces(&self) -> Result<Vec<FileSpace>> {
        self.with_connection(|conn| async move { conn.file_spaces().await })
    }

    /// What is in the folder `folder_id` of the space `account` (`None`: the user's own);
    /// `folder_id` `None` is the top level. Always from the server: files are not cached.
    /// A folder that is gone is `Error::Invalid`.
    pub fn files(&self, account: Option<String>, folder_id: Option<String>) -> Result<FileListing> {
        let (account, folder_id) = (account.as_deref(), folder_id.as_deref());
        self.with_connection(|conn| async move { conn.file_list(account, folder_id).await })
    }

    /// Files and folders of the space whose name or content has `text`, at most 200, best
    /// match first as the server orders them. A blank text is an empty list.
    pub fn file_search(&self, account: Option<String>, text: String) -> Result<Vec<FileEntry>> {
        let (account, text) = (account.as_deref(), text.as_str());
        self.with_connection(|conn| async move { conn.file_search(account, text).await })
    }

    /// Makes a folder named `name` in `parent_id` (`None`: the top level). A name the server
    /// does not take, a name that is already there, or a place the user may not add to is
    /// `Error::Invalid` with words for the user.
    pub fn file_create_folder(
        &self,
        account: Option<String>,
        parent_id: Option<String>,
        name: String,
    ) -> Result<FileEntry> {
        let (account, parent_id, name) = (account.as_deref(), parent_id.as_deref(), name.as_str());
        let done = std::sync::Mutex::new(None);
        let done = &done;
        self.with_connection(|conn| async move { conn.file_create_folder(account, parent_id, name, done).await })
    }

    /// Uploads the file at `source_path` (read as a stream, never whole into memory) and puts
    /// it into `parent_id` as `name` with `media_type` (empty: `application/octet-stream`).
    /// When a file of that name is already there: with `replace` its content is replaced (and
    /// its changed-time set to now), without it this is `Error::Invalid` and nothing is
    /// changed; a folder of that name is always `Error::Invalid`. A file larger than the server
    /// takes is `Error::Invalid` before anything is sent; a full quota is `Error::Invalid`;
    /// "no more uploads for now" (the server's upload budget) is `Error::Temporary` and says
    /// for how long. The source file is left as it is.
    pub fn file_upload(
        &self,
        account: Option<String>,
        parent_id: Option<String>,
        name: String,
        media_type: String,
        source_path: String,
        replace: bool,
    ) -> Result<FileEntry> {
        let (account, parent_id) = (account.as_deref(), parent_id.as_deref());
        let (name, media_type, path) = (name.as_str(), media_type.as_str(), std::path::Path::new(&source_path));
        // The blob made by a first run is kept, so a retry after a 401 does not send the file again.
        // What a first run uploaded or made is kept for the run after a 401.
        let resume = std::sync::Mutex::new(crate::jmap::UploadResume::default());
        let resume = &resume;
        self.with_connection(|conn| async move {
            conn.file_upload(account, parent_id, (name, media_type), path, replace, resume).await
        })
    }

    /// Gives the file or folder `id` the name `name`. Errors as [`Core::file_create_folder`].
    pub fn file_rename(&self, account: Option<String>, id: String, name: String) -> Result<()> {
        let (account, id, name) = (account.as_deref(), id.as_str(), name.as_str());
        self.with_connection(|conn| async move { conn.file_rename(account, id, name).await })
    }

    /// Moves the file or folder `id` into `parent_id` (`None`: the top level) of the same
    /// space. Into itself or a folder inside itself, or onto a name that is already there, is
    /// `Error::Invalid`.
    pub fn file_move(&self, account: Option<String>, id: String, parent_id: Option<String>) -> Result<()> {
        let (account, id, parent_id) = (account.as_deref(), id.as_str(), parent_id.as_deref());
        self.with_connection(|conn| async move { conn.file_move(account, id, parent_id).await })
    }

    /// Deletes the file, or the folder with everything in it. For good: the server has no
    /// bin. Something that is already gone is not an error.
    pub fn file_delete(&self, account: Option<String>, id: String) -> Result<()> {
        let (account, id) = (account.as_deref(), id.as_str());
        self.with_connection(|conn| async move { conn.file_delete(account, id).await })
    }

    /// Downloads the content `blob_id` of a file in the space `account` to `dest_path`, as
    /// [`Core::download_blob`] does (a stream to a part file beside it, renamed when complete).
    pub fn file_download(&self, account: Option<String>, blob_id: String, dest_path: String) -> Result<()> {
        self.download_to_path(Some(account.as_deref()), &blob_id, &dest_path)
    }

    /// What the server allows for public links, or `None` when it has none (official
    /// Stalwart): then the app offers no public links. Asked each time, not cached.
    pub fn public_link_limits(&self) -> Result<Option<PublicLinkLimits>> {
        self.with_connection(|conn| async move { conn.public_link_limits().await })
    }

    /// The live public links of one of the user's own files, newest first. A file of a
    /// shared space or a folder is `Error::Invalid`.
    pub fn public_links(&self, file: FileEntry) -> Result<Vec<PublicLink>> {
        let file = &file;
        self.with_connection(|conn| async move { conn.public_links(file).await })
    }

    /// Makes a public link to one of the user's own files, valid for `expires_in` seconds
    /// (kept within [`PublicLinkLimits`] by the server). A refusal (too many links, a file
    /// that changed) is `Error::Invalid` with the server's words.
    pub fn public_link_create(&self, file: FileEntry, expires_in: u64) -> Result<PublicLink> {
        let file = &file;
        self.with_connection(|conn| async move { conn.public_link_create(file, expires_in).await })
    }

    /// Revokes a public link: it stops working at once.
    pub fn public_link_revoke(&self, file: FileEntry, link_id: String) -> Result<()> {
        let (file, link_id) = (&file, link_id.as_str());
        self.with_connection(|conn| async move { conn.public_link_revoke(file, link_id).await })
    }
}

// ---- M7: shared with me ----

#[uniffi::export]
impl Core {
    /// The accounts of other users from which a mail folder, calendar or address book is shared
    /// with the signed-in user, by name. Accounts that share only files are left out (they are
    /// in [`Core::file_spaces`]). Asks the server: a fresh session, then each account for each
    /// kind. Empty when nothing is shared.
    pub fn shared_accounts(&self) -> Result<Vec<SharedAccount>> {
        self.with_connection(|conn| async move { conn.shared_accounts().await })
    }

    /// The mail folders shared from `account`, by name. An account the session does not list
    /// is `Error::Invalid` (the share may have been taken back).
    pub fn shared_mailboxes(&self, account: String) -> Result<Vec<SharedMailbox>> {
        let account = account.as_str();
        self.with_connection(|conn| async move { conn.shared_mailboxes(account).await })
    }

    /// Messages of a shared folder, newest first: `limit` of them (at most 100) from `offset`.
    pub fn shared_messages(
        &self,
        account: String,
        mailbox_id: String,
        offset: u32,
        limit: u32,
    ) -> Result<SharedMessages> {
        let (account, mailbox_id) = (account.as_str(), mailbox_id.as_str());
        self.with_connection(|conn| async move { conn.shared_messages(account, mailbox_id, offset, limit).await })
    }

    /// A shared message with its body, as [`Core::message_body`] gives one of the user's own
    /// (same sanitising, same attachment list). Does not mark it read. Its attachments are
    /// downloaded with [`Core::file_download`] and the same `account`.
    pub fn shared_message(&self, account: String, message_id: String) -> Result<SharedMessage> {
        let (account, message_id) = (account.as_str(), message_id.as_str());
        self.with_connection(|conn| async move { conn.shared_message(account, message_id).await })
    }

    /// Does `action` to a shared message, now. What the user may not do there is
    /// `Error::Invalid` with words for the user; a message that is gone is not an error for
    /// Delete and is `Error::Invalid` otherwise.
    pub fn shared_act(&self, account: String, message_id: String, action: SharedAction) -> Result<()> {
        let (account, message_id, action) = (account.as_str(), message_id.as_str(), &action);
        self.with_connection(|conn| async move { conn.shared_act(account, message_id, action).await })
    }

    /// The calendars shared from `account`, as [`Core::calendars`] gives the user's own
    /// (`may_write` from the rights the user has there).
    pub fn shared_calendars(&self, account: String) -> Result<Vec<Calendar>> {
        let account = account.as_str();
        self.with_connection(|conn| async move { conn.shared_calendars(account).await })
    }

    /// The events of the calendars shared from `account` in the span, as [`Core::agenda`]
    /// gives the user's own (repeating events expanded the same way). Not cached: without a
    /// connection this is an error, never an old list.
    pub fn shared_agenda(&self, account: String, from: i64, to: i64, time_zone: String) -> Result<Agenda> {
        let zone = jmap::check_span(from, to, &time_zone)?;
        let account = account.as_str();
        self.with_connection(|conn| async move { conn.shared_agenda(account, from, to, zone).await })
    }

    /// One event of a shared calendar, as [`Core::event`]; `may_write` says whether the user may
    /// change it (see [`Core::shared_save_event`]).
    pub fn shared_event(
        &self,
        account: String,
        event_id: String,
        recurrence_id: Option<String>,
    ) -> Result<EventDetail> {
        let (account, id, recurrence) = (account.as_str(), event_id.as_str(), recurrence_id.as_deref());
        self.with_connection(|conn| async move { conn.shared_event(account, id, recurrence).await })
    }

    /// The contacts of the address books shared from `account`, by name; `query` narrows them
    /// as in [`Core::contacts`] (blank: all). Not cached and never used for suggestions.
    pub fn shared_contacts(&self, account: String, query: String) -> Result<Vec<ContactRow>> {
        let (account, query) = (account.as_str(), query.as_str());
        self.with_connection(|conn| async move { conn.shared_contacts(account, query).await })
    }

    /// One shared contact, as [`Core::contact`]; `may_write` says whether its address book may
    /// be written.
    pub fn shared_contact(&self, account: String, contact_id: String) -> Result<ContactDetail> {
        let (account, id) = (account.as_str(), contact_id.as_str());
        self.with_connection(|conn| async move { conn.shared_contact(account, id).await })
    }
}

// ---- M8: mail filters ----

impl Core {
    /// The state of the last [`Core::filters`] read, or a refusal when there was none.
    fn filters_base(&self) -> Result<String> {
        self.account_id()?;
        self.lock().filters_state.clone().ok_or_else(|| Error::invalid("Read the filters first."))
    }

    /// Keeps the new state of a write. When the write went through but could not be read back,
    /// the old state is wrong, so it is dropped and the host has to read again.
    fn filters_result(&self, result: Result<filters::Loaded>) -> Result<Filters> {
        match result {
            Ok(loaded) => {
                self.lock().filters_state = Some(loaded.state);
                Ok(loaded.filters)
            }
            Err(Error::Temporary { msg }) if msg == filters::SAVED_NOT_READ => {
                self.lock().filters_state = None;
                Err(Error::Temporary { msg })
            }
            Err(e) => Err(e),
        }
    }
}

#[uniffi::export]
impl Core {
    /// The mail filters as the server has them now. A server without filter scripts is
    /// `Error::Invalid` ("this server has no mail filters"). Asks the server and the folder list.
    pub fn filters(&self) -> Result<Filters> {
        let loaded = self.with_connection(|conn| async move { filters::load(&conn).await })?;
        self.lock().filters_state = Some(loaded.state);
        Ok(loaded.filters)
    }

    /// Only the filter editor may call this while it is open: the one state kept for the
    /// change check moves with every read. A save or a switch-on with no earlier read in this
    /// process is `Error::Invalid` ("read the filters first"), so nothing is written blind.
    /// If the write went through but could not be read back, the error is `Temporary` and
    /// says so; the host then reads again.
    ///
    /// Stores `rules` as the app's filter script (named `kweb-filters`) and, with `activate`,
    /// makes it the one the server runs; without it the script keeps the state it has (a new
    /// one starts inactive). The rules are checked first (`Error::Invalid` naming the rule and
    /// what is wrong: no condition, a blank value, a header name that is not one, delete
    /// together with move, no action at all, a folder that is gone, more than 200 rules), then
    /// the generated script is checked by the server, and only then written. Nothing is
    /// changed when anything fails. If the script on the server changed since [`Core::filters`]
    /// read it, this is `Error::Invalid` ("the filters changed elsewhere") and the host reads
    /// again. When the app's script was edited by hand ([`Filters::is_edited`]) the save is
    /// refused unless `overwrite` is true. Activating switches off the away message or another
    /// active script; the host warns before, from what [`Core::filters`] said. An empty list
    /// with `activate` false removes nothing and writes an empty script.
    pub fn save_filters(&self, rules: Vec<FilterRule>, activate: bool, overwrite: bool) -> Result<Filters> {
        let base = self.filters_base()?;
        let (rules, base) = (&rules, base.as_str());
        let result = self
            .with_connection(|conn| async move { filters::save(&conn, Some(base), rules, activate, overwrite).await });
        self.filters_result(result)
    }

    /// Switches the app's filter script on or off without changing it. On: as `activate` in
    /// [`Core::save_filters`]. Off: the server then runs no script. No script of the app's yet
    /// is `Error::Invalid`.
    pub fn set_filters_active(&self, active: bool) -> Result<Filters> {
        let base = if active { Some(self.filters_base()?) } else { self.lock().filters_state.clone() };
        let base = base.as_deref();
        let result = self.with_connection(|conn| async move { filters::set_active(&conn, base, active).await });
        self.filters_result(result)
    }

    /// A rule to start from for the message `message_id` of the user's own mail: its sender's
    /// address as the one condition (the mailing list's List-Id when it has one), no action
    /// yet, on. Nothing is stored. Reads the cache, and the server for the List-Id.
    pub fn filter_from_message(&self, message_id: String) -> Result<FilterRule> {
        let message = self
            .store
            .get_message(&self.account_id()?, &message_id)?
            .ok_or_else(|| Error::invalid("That message is not in the cache."))?;
        let id = message_id.as_str();
        // Without the server the rule starts from the sender, which is always there.
        let list_id = match self.with_connection(|conn| async move { conn.list_id(id).await }) {
            Ok(list_id) => list_id,
            Err(Error::Temporary { .. }) => None,
            Err(e) => return Err(e),
        };
        filters::rule_from(&message, list_id.as_deref())
    }
}

// ---- M7: sharing with others, and working in what is shared ----

#[uniffi::export]
impl Core {
    /// Users of the server whose name or address has `text`, at most 20, for choosing whom to
    /// share with. A server that does not let apps look users up (the default) is
    /// `Error::Invalid` with words that say so; a blank text is an empty list.
    pub fn share_people(&self, text: String) -> Result<Vec<Person>> {
        let text = text.as_str();
        self.with_connection(|conn| async move { conn.share_people(text).await })
    }

    /// Whom the user's own folder, calendar, address book or file folder `id` is shared with.
    pub fn shares(&self, kind: ShareKind, id: String) -> Result<Vec<Share>> {
        let id = id.as_str();
        self.with_connection(|conn| async move { conn.share_list(kind, id).await })
    }

    /// Shares the user's own `id` with `person_id` at `level`, changes the level, or with
    /// `None` takes the share back. Only that person's entry is touched. Returns the shares as
    /// they are afterwards. Sharing with oneself, the Inbox's special folders that must stay
    /// private (Drafts), and an id that is not the user's own are `Error::Invalid`.
    pub fn set_share(
        &self,
        kind: ShareKind,
        id: String,
        person_id: String,
        level: Option<ShareLevel>,
    ) -> Result<Vec<Share>> {
        let (id, person) = (id.as_str(), person_id.as_str());
        self.with_connection(|conn| async move { conn.set_share(kind, id, person, level).await })
    }

    /// A draft that answers or forwards a message of a shared folder, as [`Core::new_draft`]
    /// makes one for the user's own mail: `kind` names the message (its `message_id` is an id
    /// in `account`) and must be a reply, reply to all or forward. The draft is the user's own,
    /// sent from the user's own address; attachments of a forwarded message are copied into
    /// the user's own account so they can be sent. `time_zone`: as [`Core::new_draft`].
    pub fn new_draft_from_shared(&self, account: String, kind: DraftKind, time_zone: String) -> Result<Draft> {
        let zone = draft_zone(&time_zone);
        let (all, forward, message_id) = match kind {
            DraftKind::Reply { message_id } => (false, false, message_id),
            DraftKind::ReplyAll { message_id } => (true, false, message_id),
            DraftKind::Forward { message_id } => (false, true, message_id),
            DraftKind::New | DraftKind::Existing { .. } => {
                return Err(Error::invalid("a message of a shared folder can be answered or forwarded"))
            }
        };
        let account_id = self.account_id()?;
        let identities = self.store.identities_list(&account_id)?;
        let (id, at) = (compose::new_id()?, now());
        let (shared, mid) = (account.as_str(), message_id.as_str());
        // Nothing of the shared message is cached: it is read here and only the draft is kept.
        let (message, ids) = self.with_connection(|conn| async move {
            Ok((conn.shared_message(shared, mid).await?, conn.shared_header_ids(shared, mid).await?))
        })?;
        let source = (&message.header, &message.body);
        let (mut draft, mut quote) = if forward {
            compose::forward(source, &identities, None, id, at, zone)
        } else {
            compose::answer(all, source, &identities, None, id, at, zone)
        };
        // The source is not a message of the user's own account: sending must not mark an own
        // message of the same id as answered, and the threading is taken from here.
        draft.source_message_id = None;
        if forward {
            let files = std::mem::take(&mut draft.attachments);
            if !files.is_empty() {
                let files = &files;
                draft.attachments =
                    self.with_connection(|conn| async move { conn.shared_copy_files(shared, files).await })?;
            }
        }
        // The pictures of the original are files of the shared account, not of the one that
        // sends: the HTML is kept without them, so no picture arrives broken.
        if let Some(kept) = &mut quote {
            kept.html = compose::clean::clean(&kept.html, &[]);
            kept.inline.clear();
        }
        let threading = if forward { Threading::default() } else { compose::answer_threading(&ids) };
        // Copied files are referenced by nothing on the server yet: a dirty draft makes the
        // Drafts copy at once, which pins them (as `add_attachment` does).
        let copied = !draft.attachments.is_empty();
        self.store.draft_insert_quoted(&account_id, &draft, quote.as_ref(), Some(&threading), copied)?;
        if copied {
            self.poke();
        }
        Ok(draft)
    }

    /// Creates (`event_id` `None`) or changes an event in a calendar shared from `account`, as
    /// [`Core::save_event`] does for the user's own, with the same rule: only what the app owns
    /// is patched. Where the user may not write, `Error::Invalid` with words for the user.
    /// From now on [`Core::shared_calendars`] and [`Core::shared_event`] report `may_write`
    /// as the rights really are.
    pub fn shared_save_event(&self, account: String, event_id: Option<String>, input: EventInput) -> Result<String> {
        let (account, id, input) = (account.as_str(), event_id.as_deref(), &input);
        self.with_connection(|conn| async move { conn.shared_save_event(account, id, input).await })
    }

    /// Deletes an event, or one occurrence of it, in a shared calendar, as [`Core::delete_event`].
    pub fn shared_delete_event(&self, account: String, event_id: String, recurrence_id: Option<String>) -> Result<()> {
        let (account, id, recurrence) = (account.as_str(), event_id.as_str(), recurrence_id.as_deref());
        self.with_connection(|conn| async move { conn.shared_delete_event(account, id, recurrence).await })
    }

    /// The address books shared from `account`, with `may_write` as the rights are.
    pub fn shared_address_books(&self, account: String) -> Result<Vec<AddressBook>> {
        let account = account.as_str();
        self.with_connection(|conn| async move { conn.shared_address_books(account).await })
    }

    /// Creates or changes a contact in an address book shared from `account`, as
    /// [`Core::save_contact`] (a change keeps what the app does not show). From now on
    /// [`Core::shared_contact`] reports whether it may be changed as the rights really are.
    pub fn shared_save_contact(&self, account: String, contact_id: Option<String>, contact: Contact) -> Result<String> {
        // The base is the card as it is now: nothing of a shared card is remembered between calls.
        let (account, id, contact) = (account.as_str(), contact_id.as_deref(), &contact);
        self.with_connection(|conn| async move { conn.shared_save_contact(account, id, contact, None).await })
    }

    pub fn shared_delete_contact(&self, account: String, contact_id: String) -> Result<()> {
        let (account, id) = (account.as_str(), contact_id.as_str());
        self.with_connection(|conn| async move { conn.shared_delete_contact(account, id).await })
    }
}

// ---- M10: folders, their notifications, spam and blocking ----

#[uniffi::export]
impl Core {
    /// Whether new mail in the folder notifies. Kept on this device. The notification rule
    /// becomes: what is on screen equals the unread mail, in the Inbox and in every folder
    /// switched on here, that arrived after sign-in (for such a folder: after it was switched
    /// on) and was not swiped. Switching off takes that folder's notifications away. The
    /// Inbox cannot be switched off here (`Error::Invalid`); Drafts, Sent, Trash and Junk
    /// cannot be switched on.
    pub fn set_mailbox_notify(&self, mailbox_id: String, notify: bool) -> Result<()> {
        folders::set_notify(&self.store, &self.account_id()?, &mailbox_id, notify, now())?;
        // Withdrawing what this changes needs nothing from the server, so it is done from the
        // cache now: offline, or with no live loop, it would wait for a pass. Showing is left
        // to the next pass.
        if !notify {
            self.replan_from_cache()?;
        }
        self.poke();
        Ok(())
    }

    /// The user's own addresses (the identities, from the cache) with what happens to mail that
    /// came to each: notify (the default), notify without sound, or do not notify. Kept on this
    /// device. Which address a mail came to is decided from its cached To and Cc lists and delivery headers: the address
    /// itself or with a plus tag; a mail to several of them takes the loudest choice, and one
    /// that matches none notifies.
    pub fn address_notify(&self) -> Result<Vec<notify::AddressChoice>> {
        let account_id = self.account_id()?;
        Ok(notify::choices(&self.store.identities_list(&account_id)?, &self.store.address_modes(&account_id)?))
    }

    /// Sets the choice for one of the user's addresses (`Error::Invalid` for an address that is
    /// not an identity of the account). Mail that is now off is withdrawn from the notifications
    /// shown, at once and from the cache; it is not counted as swiped, so it comes back if the
    /// address is switched on again while the mail is still unread.
    pub fn set_address_notify(&self, address: String, mode: notify::AddressMode) -> Result<()> {
        let account_id = self.account_id()?;
        let key = notify::choice_key(&address);
        if !self.store.identities_list(&account_id)?.iter().any(|i| notify::choice_key(&i.email) == key) {
            return Err(Error::invalid("That is not one of this account's addresses."));
        }
        self.store.set_address_mode(&account_id, &key, mode)?;
        self.replan_from_cache()?;
        self.poke();
        Ok(())
    }

    /// Makes a folder named `name` in `parent_id` (`None`: the top level). Needs the server.
    /// A blank name, a name with "/" or a control character, a name that is already there, too
    /// deep, or a parent that is Drafts, Trash or Junk is `Error::Invalid` with words for the
    /// user. The folder is in the cache when this returns.
    pub fn create_mailbox(&self, name: String, parent_id: Option<String>) -> Result<Mailbox> {
        let account_id = self.account_id()?;
        let (store, account, name, parent) = (&self.store, &account_id, &name, parent_id.as_deref());
        let made =
            self.with_connection(|conn| async move { folders::create(&conn, store, account, name, parent).await })?;
        self.poke();
        Ok(made)
    }

    /// Renames a folder the user made. Folders with a role (Inbox, Sent, Trash, ...) cannot be
    /// renamed, moved or deleted here although the server would allow some of it.
    pub fn rename_mailbox(&self, mailbox_id: String, name: String) -> Result<()> {
        let account_id = self.account_id()?;
        let (store, account, id, name) = (&self.store, &account_id, &mailbox_id, &name);
        self.with_connection(|conn| async move { folders::rename(&conn, store, account, id, name).await })?;
        self.poke();
        Ok(())
    }

    /// Moves a folder under `parent_id` (`None`: the top level). Not into itself or a folder
    /// inside itself.
    pub fn move_mailbox(&self, mailbox_id: String, parent_id: Option<String>) -> Result<()> {
        let account_id = self.account_id()?;
        let (store, account, id, parent) = (&self.store, &account_id, &mailbox_id, parent_id.as_deref());
        self.with_connection(|conn| async move { folders::move_to(&conn, store, account, id, parent).await })?;
        self.poke();
        Ok(())
    }

    /// Deletes a folder the user made. One that has folders inside is refused
    /// (`Error::Invalid`: delete those first). With `with_mail` false a folder that still holds
    /// mail is refused; with true its mail is moved to the Trash first, never destroyed (mail
    /// that is also in another folder just leaves this one). Filter rules that move mail into
    /// it are not changed: the filters then show the folder as missing.
    pub fn delete_mailbox(&self, mailbox_id: String, with_mail: bool) -> Result<()> {
        let account_id = self.account_id()?;
        let (store, account, id) = (&self.store, &account_id, &mailbox_id);
        let result =
            self.with_connection(|conn| async move { folders::delete(&conn, store, account, id, with_mail).await });
        // Mail may have moved even when the delete did not finish: a pass brings the counts.
        self.poke();
        result
    }

    /// Marks the messages as spam (`is_spam` true: into the Junk folder with the `$junk`
    /// keyword set and `$notjunk` cleared) or as not spam (back to the Inbox with `$notjunk`
    /// set and `$junk` cleared). Applied to the cache at once and queued like the other
    /// actions, so it works without a connection. No Junk folder is `Error::Invalid`.
    pub fn report_spam(&self, message_ids: Vec<String>, is_spam: bool) -> Result<()> {
        let result = actions::submit_spam(&self.store, &self.account_id()?, &message_ids, is_spam);
        self.poke();
        result
    }

    /// Blocks the sender of a message of the user's own mail: a filter rule "Blocked: <address>"
    /// (From contains that address, delete, stop) is put first in the mail filters and the
    /// filters are switched on, and the message itself goes to the Trash. A sender that is
    /// already blocked changes nothing. Refused with `Error::Invalid` and words for the user
    /// when the server has no filters, when the away message or another script is active (the
    /// user decides that in the filters screen), when the app's script was edited by hand, or
    /// when the sender is one of the user's own addresses. Returns the filters afterwards.
    pub fn block_sender(&self, message_id: String) -> Result<Filters> {
        let account_id = self.account_id()?;
        let message = self
            .store
            .get_message(&account_id, &message_id)?
            .ok_or_else(|| Error::invalid("That message is not in the cache."))?;
        // Everything that can be refused without the server is, before anything is changed.
        filters::block_rule(&message)?;
        let trash = self.store.mailbox_by_role(&account_id, "trash")?;
        let trash = trash.ok_or_else(|| Error::invalid("The account has no Trash folder."))?;
        let mut own: HashSet<String> =
            self.store.identities_list(&account_id)?.iter().map(|i| i.email.trim().to_lowercase()).collect();
        if let Some(account) = self.account() {
            own.insert(account.username.trim().to_lowercase());
        }
        let (message, own) = (&message, &own);
        let result = self.with_connection(|conn| async move { filters::block(&conn, message, own).await });
        let filters = self.filters_result(result)?;
        // The rule is in place. A message that is in the Trash already stays there: deleting it
        // there would destroy it.
        if !message.mailbox_ids.contains(&trash.id) {
            actions::submit(&self.store, &account_id, &Action::Delete { message_id })?;
            self.poke();
        }
        Ok(filters)
    }
}

// ---- M10: unsubscribe, labels, search highlights ----

#[uniffi::export]
impl Core {
    /// How the list that sent `message_id` (one of the user's own mail) can be left; `None`
    /// when the message says nothing usable. Asks the server for the two headers.
    pub fn unsubscribe_info(&self, message_id: String) -> Result<Option<Unsubscribe>> {
        self.account_id()?;
        Ok(self.unsubscribe_options(&message_id)?.info())
    }

    /// What the user's own server found out about the sender of `message_id`: its SPF, DKIM and
    /// DMARC results, read from the header the server wrote (never one the sender wrote). Asks
    /// the server for the headers each time and keeps nothing. Not for shared mail.
    pub fn sender_check(&self, message_id: String) -> Result<crate::model::SenderCheck> {
        self.account_id()?;
        let message_id = &message_id;
        let (headers, from) = self.with_connection(|conn| async move { conn.check_headers(message_id).await })?;
        Ok(crate::sender_check::evaluate(&headers, &from))
    }

    /// Leaves the list: the one-click request when the list takes one (an https POST from the
    /// core, no redirects followed, nothing of the user's sent along), else the request by
    /// mail, sent from the identity the message came to (or the user's default identity when
    /// none matches) like any message. Neither possible is `Error::Invalid`; a list that refuses
    /// or cannot be reached is `Error::Temporary`.
    pub fn unsubscribe(&self, message_id: String) -> Result<()> {
        let options = self.unsubscribe_options(&message_id)?;
        // The request goes out of the core and no lock is held while it does.
        let mut refused = false;
        if let Some(address) = &options.one_click {
            match self.rt.block_on(crate::unsubscribe::post_one_click(address))? {
                crate::unsubscribe::Posted::Done => return Ok(()),
                crate::unsubscribe::Posted::NotAllowed => refused = true,
            }
        }
        let Some(mail) = options.mail else {
            return Err(Error::invalid(match (refused, options.web.is_some()) {
                (true, _) => "The list's address is on a private network, so the app does not ask it.",
                (false, true) => "This list can only be left on its web page.",
                (false, false) => "This message has no way to leave the list.",
            }));
        };
        self.send_unsubscribe_mail(&message_id, mail)
    }

    /// The user's labels, by name. Kept in the account's own settings on this device and
    /// completed from the labels found on mail the app has seen.
    pub fn labels(&self) -> Result<Vec<Label>> {
        self.label_list(&self.account_id()?)
    }

    /// Makes a label. The name is one line, not blank, at most 60 characters; a name that is
    /// already there (case ignored) is `Error::Invalid`.
    pub fn create_label(&self, name: String) -> Result<Label> {
        let name = crate::labels::check_name(&name)?;
        let id = crate::labels::keyword_for(&name);
        self.create_label_with_id(&name, &id)
    }
}

impl Core {
    /// Makes a label with this name and keyword (the assistant gives `$label:` ones, which filters
    /// can set too). The name is checked as in [`Core::create_label`].
    pub(crate) fn create_label_with_id(&self, name: &str, id: &str) -> Result<Label> {
        let account_id = self.account_id()?;
        let name = crate::labels::check_name(name)?;
        let id = id.to_string();
        let existing = self.label_list(&account_id)?;
        let lower = name.to_lowercase();
        if existing.iter().any(|l| l.id == id || l.name.to_lowercase() == lower) {
            return Err(Error::invalid("There is a label with that name already."));
        }
        let label = Label { id, name };
        let mut kept = self.kept_labels(&account_id)?;
        kept.push(label.clone());
        self.write_json(&account_id, crate::labels::LABELS_KEY, &kept)?;
        let mut hidden = self.hidden_labels(&account_id)?;
        if hidden.remove(&label.id) {
            self.write_json(&account_id, crate::labels::HIDDEN_KEY, &hidden)?;
        }
        Ok(label)
    }
}

#[uniffi::export]
impl Core {
    /// Removes the label from the list. Messages that carry it keep the keyword on the server.
    pub fn delete_label(&self, label_id: String) -> Result<()> {
        let account_id = self.account_id()?;
        let mut kept = self.kept_labels(&account_id)?;
        kept.retain(|l| l.id != label_id);
        self.write_json(&account_id, crate::labels::LABELS_KEY, &kept)?;
        // Mail that carries the keyword must not bring the label back.
        let mut hidden = self.hidden_labels(&account_id)?;
        if hidden.insert(label_id) {
            self.write_json(&account_id, crate::labels::HIDDEN_KEY, &hidden)?;
        }
        Ok(())
    }

    /// The labels of the given messages of the user's own mail, from the cache.
    pub fn message_labels(&self, message_ids: Vec<String>) -> Result<Vec<MessageLabels>> {
        let account_id = self.account_id()?;
        let labels = self.label_list(&account_id)?;
        let keywords = self.store.message_keywords(&account_id, &message_ids)?;
        Ok(message_ids
            .into_iter()
            .map(|message_id| {
                let carried = keywords.get(&message_id).map(Vec::as_slice).unwrap_or_default();
                let label_ids = labels.iter().filter(|l| carried.contains(&l.id)).map(|l| l.id.clone()).collect();
                MessageLabels { message_id, label_ids }
            })
            .collect())
    }

    /// Puts the label on the messages or takes it off. Applied to the cache at once and queued
    /// like the other actions, so it works without a connection.
    pub fn set_label(&self, message_ids: Vec<String>, label_id: String, on: bool) -> Result<()> {
        let account_id = self.account_id()?;
        self.known_label(&account_id, &label_id)?;
        // Another program's label is known only from mail that carries it: once the user has
        // worked with it here it is kept, so taking it off the last message does not lose it.
        let mut kept = self.kept_labels(&account_id)?;
        if crate::labels::is_foreign(&label_id) && !kept.iter().any(|l| l.id == label_id) {
            kept.push(Label { name: crate::labels::name_for(&label_id), id: label_id.clone() });
            self.write_json(&account_id, crate::labels::LABELS_KEY, &kept)?;
        }
        let mut seen = HashSet::new();
        let ids: Vec<String> = message_ids.into_iter().filter(|id| seen.insert(id.clone())).collect();
        let result = actions::submit_labels(&self.store, &account_id, &ids, &label_id, on);
        self.poke();
        result
    }

    /// The messages that carry the label, newest first, as [`Core::search`] gives its hits
    /// (from the cache when the server cannot be reached).
    pub fn label_messages(&self, label_id: String, limit: u32) -> Result<SearchResult> {
        let account_id = self.account_id()?;
        self.known_label(&account_id, &label_id)?;
        let (store, id, keyword) = (&self.store, &account_id, label_id.as_str());
        let found = self
            .with_connection(|conn| async move { sync::with_keyword(&conn, store, id, keyword, limit as usize).await });
        match found {
            Ok(messages) => Ok(SearchResult { messages, from_cache: false }),
            Err(e @ (Error::SignInNeeded { .. } | Error::Invalid { .. })) => Err(e),
            Err(_) => {
                let messages = self.store.messages_with_keyword(&account_id, &label_id, limit)?;
                Ok(SearchResult { messages, from_cache: true })
            }
        }
    }

    /// Where `query` is found in each of the messages (ids from a [`Core::search`] with the
    /// same query). Needs the server; without it, or for a message without a hit in subject or
    /// text, there is simply no entry. Never an error for the search screen to show.
    pub fn search_snippets(&self, query: String, message_ids: Vec<String>) -> Result<Vec<Snippet>> {
        let query = query.trim();
        if query.is_empty() || message_ids.is_empty() || self.account_id().is_err() {
            return Ok(Vec::new());
        }
        let ids = &message_ids;
        let Ok(found) = self.with_connection(|conn| async move { conn.search_snippets(query, ids).await }) else {
            return Ok(Vec::new());
        };
        let place: HashMap<&str, usize> = message_ids.iter().enumerate().map(|(i, id)| (id.as_str(), i)).collect();
        let mut snippets: Vec<(usize, Snippet)> = found
            .into_iter()
            .filter_map(|(message_id, subject, preview)| {
                let at = *place.get(message_id.as_str())?;
                let subject = subject.map(|s| crate::snippets::marked(&s, false));
                let preview = preview.map(|p| crate::snippets::marked(&p, true));
                (subject.is_some() || preview.is_some()).then_some((at, Snippet { message_id, subject, preview }))
            })
            .collect();
        snippets.sort_by_key(|(at, _)| *at);
        Ok(snippets.into_iter().map(|(_, s)| s).collect())
    }
}

impl Core {
    /// What the unsubscribe headers of a message offer (network).
    /// Leaves the list by its one-click request only (the assistant's card showed no mail):
    /// refused when the list takes none, or its address is on a private network.
    pub(crate) fn unsubscribe_one_click_only(&self, message_id: &str) -> Result<()> {
        let options = self.unsubscribe_options(message_id)?;
        let Some(address) = &options.one_click else {
            return Err(Error::invalid("This list takes no one-click request."));
        };
        match self.rt.block_on(crate::unsubscribe::post_one_click(address))? {
            crate::unsubscribe::Posted::Done => Ok(()),
            crate::unsubscribe::Posted::NotAllowed => {
                Err(Error::invalid("The list's address is on a private network, so the app does not ask it."))
            }
        }
    }

    /// How the list that sent the message can be left, for the assistant's card.
    pub(crate) fn unsubscribe_options_for(&self, message_id: &str) -> Result<crate::unsubscribe::Options> {
        self.unsubscribe_options(message_id)
    }

    fn unsubscribe_options(&self, message_id: &str) -> Result<crate::unsubscribe::Options> {
        let (urls, post) = self.with_connection(|conn| async move { conn.unsubscribe_headers(message_id).await })?;
        Ok(crate::unsubscribe::read(&urls, post.as_deref()))
    }

    /// The request by mail: a plain message from the identity the mail came to (matched as a reply
    /// matches it), with no delay. When that cannot be found out, or the mail came to an address the
    /// user cannot send from (a masked address, a catch-all), nothing is sent: the list is never
    /// given another of the user's addresses.
    fn send_unsubscribe_mail(&self, message_id: &str, mail: crate::unsubscribe::MailRequest) -> Result<()> {
        let account_id = self.account_id()?;
        self.refresh_identities_for_draft(&account_id);
        let identities = self.ordered_identities(&account_id)?;
        if identities.is_empty() {
            return Err(Error::invalid("The account has no address to send from."));
        }
        let identity = self.unsubscribe_identity(&account_id, message_id, &identities)?;
        let (id, at) = (compose::new_id()?, now());
        let mut draft = compose::plain_from(Some(identity), id.clone(), at);
        draft.to = vec![Address { name: String::new(), email: mail.to }];
        draft.subject = mail.subject;
        draft.body = mail.body;
        draft.protection = self.starting_protection(&account_id, &draft.identity_id, false);
        self.store.draft_insert_quoted(&account_id, &draft, None, None, false)?;
        self.send(draft, 0).map(drop).inspect_err(|_| {
            // Nothing was sent: the blank draft must not stay behind in Drafts.
            let _ = self.discard_draft(id);
        })
    }

    /// Which identity sends an unsubscribe mail for `message_id`. Checks cached recipients first;
    /// asks the server for delivery headers (or recipients + delivery headers when the message is
    /// not in the cache). Refuses with `Error::Invalid` when the lookup failed or no identity
    /// matched, rather than telling the list another address of the user.
    fn unsubscribe_identity<'a>(
        &self,
        account_id: &str,
        message_id: &str,
        identities: &'a [Identity],
    ) -> Result<&'a Identity> {
        let unknown = || Error::invalid("Could not find out which address the list wrote to. Try again.");
        let cached = self.store.get_body(account_id, message_id).map_err(|_| unknown())?;
        let (recipients, delivered) = match cached {
            Some(body) => {
                let recipients = [body.to.as_slice(), body.cc.as_slice()].concat();
                if compose::rules::is_sent_to_an_identity(identities, &recipients) {
                    (recipients, Vec::new())
                } else {
                    let delivered = match self
                        .with_connection_within(Some(DELIVERY_HEADERS_BUDGET), |conn| async move {
                            conn.delivery_addresses_strict(message_id).await
                        }) {
                        Ok(Some(list)) => list,
                        Ok(None) => return Err(unknown()),
                        Err(e @ Error::SignInNeeded { .. }) => return Err(e),
                        Err(_) => return Err(unknown()),
                    };
                    (recipients, delivered)
                }
            }
            None => match self.with_connection_within(Some(DELIVERY_HEADERS_BUDGET), |conn| async move {
                conn.delivery_recipients(message_id).await
            }) {
                Ok(Some((recipients, delivered))) => (recipients, delivered),
                Ok(None) => return Err(unknown()),
                Err(e @ Error::SignInNeeded { .. }) => return Err(e),
                Err(_) => return Err(unknown()),
            },
        };
        compose::rules::matching_identity(identities, &recipients, &delivered).ok_or_else(|| {
            Error::invalid(
                "This mail did not come to an address you can send from. Nothing was sent, so the list does not learn your other address.",
            )
        })
    }

    /// The labels the user made, as kept.
    fn kept_labels(&self, account_id: &str) -> Result<Vec<Label>> {
        let text = self.store.kv_get(account_id, crate::labels::LABELS_KEY)?;
        // A value that cannot be read is no labels: the user makes them again, mail keeps its keywords.
        Ok(text.and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default())
    }

    fn hidden_labels(&self, account_id: &str) -> Result<HashSet<String>> {
        let text = self.store.kv_get(account_id, crate::labels::HIDDEN_KEY)?;
        Ok(text.and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default())
    }

    fn write_json<T: serde::Serialize>(&self, account_id: &str, key: &str, value: &T) -> Result<()> {
        let text = serde_json::to_string(value).map_err(|e| Error::store(e.to_string()))?;
        self.store.kv_set(account_id, key, &text)
    }

    /// The user's labels: the kept ones, completed from the keywords of cached mail.
    fn label_list(&self, account_id: &str) -> Result<Vec<Label>> {
        let found = self.store.known_keywords(account_id)?;
        Ok(crate::labels::merge(self.kept_labels(account_id)?, &self.hidden_labels(account_id)?, &found))
    }

    fn known_label(&self, account_id: &str, label_id: &str) -> Result<()> {
        match self.label_list(account_id)?.iter().any(|l| l.id == label_id) {
            true => Ok(()),
            false => Err(Error::invalid("That label is not there any more.")),
        }
    }
}

// ---- M10: send later, sender names and signatures ----

/// The longest a name of a sender can be, in characters (what the server takes).
const IDENTITY_NAME_MAX: usize = 254;
/// The longest a signature can be, in characters.
const IDENTITY_SIGNATURE_MAX: usize = 2047;

#[uniffi::export]
impl Core {
    /// Hands the draft to the server now, to be sent at `send_at` (Unix seconds; at least a
    /// minute and at most seven days from now, else `Error::Invalid`). Needs the server:
    /// without a connection this is `Error::Temporary` and the draft stays a draft. The same
    /// checks as [`Core::send`]. The message can be taken back with [`Core::cancel_scheduled`]
    /// until it leaves.
    pub fn schedule_send(&self, draft: Draft, send_at: i64) -> Result<ScheduledSend> {
        self.schedule_with(draft, send_at, &crypto_send::Typed::default())
    }
}

impl Core {
    fn schedule_with(&self, draft: Draft, send_at: i64, typed: &crypto_send::Typed) -> Result<ScheduledSend> {
        let account_id = self.account_id()?;
        check_draft_id(&draft.id)?;
        // Decrypted text never goes out unencrypted without the user's own yes (M9).
        if draft.protection.quotes_decrypted && !draft.protection.encrypt && !draft.protection.plain_confirmed {
            return Err(Error::invalid(
                "This reply quotes a message that was encrypted. Encrypt it, or confirm that it may go out unencrypted.",
            ));
        }
        compose::rules::check_recipients(&draft)?;
        if !self.store.identities_list(&account_id)?.iter().any(|i| i.id == draft.identity_id) {
            return Err(Error::invalid("choose an address to send from"));
        }
        let at = now();
        compose::later::check_schedule(send_at, at)?;
        let draft = self.prepared_draft(&account_id, draft)?;
        // The lock first: a pass that is running would take the row for a call that died and
        // make it a draft again. The row is written only once nothing else works on the mail.
        let _sending = self.rt.block_on(self.store.send_lock().lock());
        if draft.protection.any() {
            let raw = self.protected_message(&account_id, &draft, typed)?;
            self.store.draft_schedule_protected(&account_id, &draft, &raw, send_at, at)?;
        } else {
            self.store.draft_schedule(&account_id, &draft, send_at, at)?;
        }
        let (store, account, id) = (&self.store, &account_id, &draft.id);
        let result = self
            .with_connection(|conn| async move { compose::later::schedule(&conn, store, account, id, send_at).await });
        // Not even tried (no connection) or given up before anything was asked of the server:
        // it is a draft again. A scheduling whose answer was lost stays for the pass to settle.
        match self.store.draft_get(&account_id, &draft.id)? {
            Some(row) if row.state == DraftState::Scheduling => self.store.draft_revert(&account_id, &draft.id)?,
            // Its answer did not come: a pass settles it once the server can no longer take it.
            Some(row) if row.state == DraftState::ScheduleSubmitting => {
                self.poke_when_known(&account_id, &draft.id);
            }
            _ => {}
        }
        self.poke();
        result
    }
}

#[uniffi::export]
impl Core {
    /// The messages the server is holding back, soonest first. Asks the server.
    pub fn scheduled_sends(&self) -> Result<Vec<ScheduledSend>> {
        let account_id = self.account_id()?;
        let (store, account) = (&self.store, &account_id);
        self.with_connection(|conn| async move { compose::later::scheduled_list(&conn, store, account).await })
    }

    /// Takes a held message back: it is not sent and is a draft again, which is returned.
    /// Too late (it has left) is `Error::Invalid`.
    pub fn cancel_scheduled(&self, id: String) -> Result<Draft> {
        let account_id = self.account_id()?;
        let (store, account, submission) = (&self.store, &account_id, &id);
        let email_id = self.with_connection(|conn| async move {
            let _sending = store.send_lock().lock().await;
            compose::later::cancel_scheduled(&conn, store, account, submission).await
        })?;
        self.poke();
        // A signed or encrypted message that is taken back is in Drafts as that finished message. A signed one is
        // opened as a draft with Sign on (its text is plain); an encrypted one cannot be edited, so it stays in
        // Drafts to be opened there.
        let kind = self.crypto_probe(email_id.clone()).unwrap_or(crate::crypto::types::CryptoKind::None);
        use crate::crypto::types::CryptoKind;
        if matches!(kind, CryptoKind::PgpEncrypted | CryptoKind::PgpInline | CryptoKind::SmimeOpaque) {
            return Err(Error::invalid(
                "The message was taken back and will not be sent. It is encrypted, so it stays in your Drafts folder as it is: open it there, or write it again.",
            ));
        }
        let identities = self.ordered_identities(&account_id)?;
        let opened = self.open_draft(&account_id, &email_id, &identities, compose::new_id()?, now());
        let opened = match (opened, kind) {
            (Ok(mut draft), CryptoKind::PgpSigned | CryptoKind::SmimeSigned) => {
                draft.protection.sign = true;
                self.store.draft_save(&account_id, &draft, now())
            }
            (other, _) => other,
        };
        opened.map_err(|e| {
            Error::temporary(format!(
                "the send is cancelled and the message is a draft again in Drafts on the server, but opening it \
                 failed ({e}): open it from Drafts"
            ))
        })
    }

    /// The addresses the user sends as, with what can be changed. Asks the server. The one new
    /// messages start with comes first.
    pub fn identity_details(&self) -> Result<Vec<IdentityDetail>> {
        let account_id = self.account_id()?;
        let full = self.with_connection(|conn| async move { conn.identities_full().await })?;
        self.remember_identities(&account_id, full)
    }

    /// Creates (`id` `None`) or changes a sender: name, reply-to and signature; `email` only
    /// counts when creating and must be one of the account's addresses. Returns it as stored.
    /// A signature or name longer than the server takes is `Error::Invalid`.
    pub fn save_identity(
        &self,
        id: Option<String>,
        name: String,
        email: String,
        reply_to: String,
        signature: String,
    ) -> Result<IdentityDetail> {
        let account_id = self.account_id()?;
        // What the server would refuse is said here first, in plain words.
        let (name_len, signature_len) = (name.chars().count(), signature.chars().count());
        if name_len > IDENTITY_NAME_MAX {
            return Err(Error::invalid(format!(
                "the name can be at most {IDENTITY_NAME_MAX} characters; this one has {name_len}"
            )));
        }
        if signature_len > IDENTITY_SIGNATURE_MAX {
            return Err(Error::invalid(format!(
                "the signature can be at most {IDENTITY_SIGNATURE_MAX} characters; this one has {signature_len}"
            )));
        }
        let reply_to = parse_reply_to(&reply_to)?;
        let email = email.trim().to_string();
        if id.is_none() && !compose::rules::valid_address(&email) {
            return Err(Error::invalid("give one of this account's addresses for the new sender"));
        }
        let (id, name, email, reply_to, signature) = (&id, &name, &email, &reply_to, &signature);
        let saved = self.with_connection(|conn| async move {
            let Some(id) = id else { return conn.identity_create(name, email, reply_to, signature).await };
            let list = conn.identities_full().await?;
            let current =
                list.iter().find(|i| i.id == *id).ok_or_else(|| Error::invalid("this sender no longer exists"))?;
            // Only what changed, and only what the server lets be changed: not the address, not
            // the HTML signature. The Reply-To is left as it is (names and all) when its
            // addresses are the same.
            let mut patch = serde_json::Map::new();
            if *name != current.name {
                patch.insert("name".into(), serde_json::json!(name));
            }
            if *signature != current.signature {
                patch.insert("textSignature".into(), serde_json::json!(signature));
            }
            if reply_to.join(", ") != current.reply_to {
                let value =
                    if reply_to.is_empty() { serde_json::Value::Null } else { crate::jmap::reply_to_json(reply_to) };
                patch.insert("replyTo".into(), value);
            }
            if !patch.is_empty() {
                conn.identity_update(id, patch).await?;
            }
            Ok(id.clone())
        })?;
        // The cache is made current after every change; the answer is what the server holds.
        let full = self.with_connection(|conn| async move { conn.identities_full().await })?;
        let details = self.remember_identities(&account_id, full)?;
        details.into_iter().find(|d| d.id == saved).ok_or_else(|| Error::temporary("the new sender is not listed yet"))
    }

    /// Deletes a sender. The last one, or one a waiting message uses, is `Error::Invalid`.
    pub fn delete_identity(&self, id: String) -> Result<()> {
        let account_id = self.account_id()?;
        if self.store.identity_in_use(&account_id, &id)? {
            return Err(Error::invalid(
                "a message that is waiting to be sent uses this sender: wait until it has gone, or take it back",
            ));
        }
        let id = &id;
        let full = self.with_connection(|conn| async move {
            let list = conn.identities_full().await?;
            let Some(this) = list.iter().find(|i| i.id == *id) else { return Ok(list) };
            if list.len() <= 1 {
                return Err(Error::invalid("this is the only sender: a message cannot be sent without one"));
            }
            if !this.may_delete {
                return Err(Error::invalid("the server does not let this sender be deleted"));
            }
            if !conn.pending_submissions_of_identity(id).await?.is_empty() {
                return Err(Error::invalid(
                    "a message the server is holding back uses this sender: wait until it has gone, or cancel it",
                ));
            }
            conn.identity_destroy(id).await?;
            conn.identities_full().await
        })?;
        if self.store.kv_get(&account_id, DEFAULT_IDENTITY_KEY)?.as_deref() == Some(id.as_str()) {
            self.store.kv_delete(&account_id, DEFAULT_IDENTITY_KEY)?;
        }
        self.remember_identities(&account_id, full).map(drop)
    }

    /// Makes this sender the one new messages start with (kept on this device).
    pub fn set_default_identity(&self, id: String) -> Result<()> {
        let account_id = self.account_id()?;
        if !self.store.identities_list(&account_id)?.iter().any(|i| i.id == id) {
            return Err(Error::invalid("there is no such sender"));
        }
        self.store.kv_set(&account_id, DEFAULT_IDENTITY_KEY, &id)
    }
}

impl Core {
    /// Opening a draft reads the sender identities (one small call, not one per key) so a signature or
    /// name changed on the server shows at once; the hourly directory refresh alone left an old one in
    /// compose. Quiet: a server that does not answer within a few seconds, or an error, leaves the
    /// cached identities in use, so composing offline still works.
    fn refresh_identities_for_draft(&self, account_id: &str) {
        let fresh =
            self.with_connection_within(Some(Duration::from_secs(4)), |conn| async move { conn.identities().await });
        if let Ok(list) = fresh {
            if !list.is_empty() {
                let _ = self.store.identities_replace(account_id, &list);
            }
        }
    }

    /// Puts the identities the server gave in the cache and returns them with the default
    /// first: the one chosen here if there still is one, else the server's first.
    fn remember_identities(
        &self,
        account_id: &str,
        full: Vec<crate::jmap::IdentityFull>,
    ) -> Result<Vec<IdentityDetail>> {
        let plain: Vec<Identity> = full
            .iter()
            .map(|i| Identity {
                id: i.id.clone(),
                name: i.name.clone(),
                email: i.email.clone(),
                signature: i.signature.clone(),
                html_signature: i.html_signature.clone(),
            })
            .collect();
        self.store.identities_replace(account_id, &plain)?;
        let chosen = self.store.kv_get(account_id, DEFAULT_IDENTITY_KEY)?;
        let default = chosen.filter(|c| full.iter().any(|i| i.id == *c)).or_else(|| full.first().map(|i| i.id.clone()));
        let mut details: Vec<IdentityDetail> = full
            .into_iter()
            .map(|i| IdentityDetail {
                is_default: default.as_deref() == Some(i.id.as_str()),
                id: i.id,
                name: i.name,
                email: i.email,
                reply_to: i.reply_to,
                signature: i.signature,
                may_delete: i.may_delete,
            })
            .collect();
        // Stable: the others stay in the server's order.
        details.sort_by_key(|d| !d.is_default);
        Ok(details)
    }
}

/// The Reply-To addresses typed in one line, separated by commas or semicolons. Empty for none.
fn parse_reply_to(text: &str) -> Result<Vec<String>> {
    let mut out: Vec<String> = Vec::new();
    for part in text.split([',', ';']).map(str::trim).filter(|p| !p.is_empty()) {
        if !compose::rules::valid_address(part) {
            return Err(Error::invalid(format!("'{part}' is not a valid address")));
        }
        out.push(part.to_string());
    }
    Ok(out)
}

// ---- Admin design, step 1: masked addresses and the account's own security ----

#[uniffi::export]
impl Core {
    /// What the server offers this account beyond mail. Asks the server (the account's
    /// permission list and edition, and one harmless read per feature). A server that offers
    /// none of it is not an error: everything is false.
    pub fn account_features(&self) -> Result<AccountFeatures> {
        let (client, server_url) = self.sign_in_facts()?;
        // A server that has no such metadata (a definite refusal) offers nothing as far as this
        // goes; one that could not be asked just now is an error, not an answer.
        let offered = match self.rt.block_on(auth::account_scopes_offered(&server_url)) {
            Ok(offered) => offered,
            Err(Error::Invalid { .. }) => auth::AccountScopes { settings: false, security: false },
            Err(e) => return Err(e),
        };
        let short = (offered.settings && !client.was_granted(auth::SETTINGS_SCOPE))
            || (offered.security && !client.was_granted(auth::SECURITY_SCOPE));
        self.with_connection(|conn| async move { conn.features(short).await })
    }

    /// The account's masked addresses and the server's limit. Not offered is `Error::Invalid`.
    pub fn masked_addresses(&self) -> Result<MaskedAddresses> {
        self.with_connection(|conn| async move { conn.masked_addresses().await })
    }

    /// Has the server make a new masked address. `description` is the user's note (may be
    /// blank), `for_domain` the site it is for (may be blank), `prefix` what the address
    /// should begin with (may be blank; letters, digits, dot, hyphen and underscore, at most
    /// 32). The limit reached is `Error::Invalid` saying how many are allowed.
    pub fn create_masked_address(
        &self,
        description: String,
        for_domain: String,
        prefix: String,
    ) -> Result<MaskedAddress> {
        // Refused here when it is wrong, without a connection.
        jmap::check_masked_prefix(&prefix)?;
        let (description, for_domain, prefix) = (&description, &for_domain, &prefix);
        self.with_connection(|conn| async move { conn.create_masked_address(description, for_domain, prefix).await })
    }

    /// Switches a masked address on or off and, when `description` is given, changes its note.
    pub fn update_masked_address(&self, id: String, enabled: bool, description: Option<String>) -> Result<()> {
        let (id, description) = (&id, description.as_deref());
        self.with_connection(|conn| async move { conn.update_masked_address(id, enabled, description).await })
    }

    /// Deletes a masked address for good: mail to it is turned away from then on. One that is
    /// already gone is not an error.
    pub fn delete_masked_address(&self, id: String) -> Result<()> {
        let id = &id;
        self.with_connection(|conn| async move { conn.delete_masked_address(id).await })
    }

    /// The account's security settings. Not reachable with this sign-in is `Error::Invalid`.
    pub fn account_security(&self) -> Result<AccountSecurity> {
        let (client, _) = self.sign_in_facts()?;
        let client_id = &client.client_id;
        self.security_call(|conn| async move { conn.account_security(client_id).await })
    }

    /// Changes the account's password. The server checks `current`; a wrong one, or a new one
    /// the server finds too weak, is `Error::Invalid` with words for the user. Neither
    /// password is kept, logged or put into an error. With two-step codes on this fails (the
    /// server wants a current code): use [`Core::change_password_with_code`].
    pub fn change_password(&self, current: String, new: String) -> Result<()> {
        self.change_password_with_code(current, new, None)
    }

    /// As [`Core::change_password`], with the current two-step code from the authenticator
    /// app (`None` or blank when two-step codes are off). A wrong code or password is
    /// `Error::Invalid` saying that one of the two is not right.
    pub fn change_password_with_code(&self, current: String, new: String, code: Option<String>) -> Result<()> {
        let (current, new, code) = (&current, &new, code.as_deref());
        self.security_call(|conn| async move { conn.change_password(current, new, code).await })
    }

    /// A fresh secret for two-step codes, made on this device. Nothing is sent or stored: the
    /// host shows it, the user adds it to an authenticator app, and [`Core::enable_two_step`]
    /// switches it on.
    pub fn new_two_step(&self) -> Result<TwoStepSetup> {
        let (client, _) = self.sign_in_facts()?;
        let account = self.lock().session.as_ref().map(|s| s.account.clone()).ok_or_else(not_signed_in)?;
        let host = auth::server_base(&client.server_url).map_err(Error::invalid)?;
        jmap::new_two_step(host.host_str().unwrap_or_default(), &account.username)
    }

    /// Switches two-step codes on with the secret of `otpauth_url`, after checking that `code`
    /// is what that secret gives right now (so a user who has not really set up the
    /// authenticator cannot lock themself out; a wrong code is `Error::Invalid` and nothing is
    /// sent). `current_password` is what the server asks for the change.
    /// When two-step codes are already on (replacing the secret) the server wants a current
    /// code too: use [`Core::enable_two_step_with_code`].
    pub fn enable_two_step(&self, current_password: String, otpauth_url: String, code: String) -> Result<()> {
        self.enable_two_step_with_code(current_password, otpauth_url, code, None)
    }

    /// As [`Core::enable_two_step`], with `old_code`: the current code of the secret being
    /// replaced, when two-step codes are on already.
    pub fn enable_two_step_with_code(
        &self,
        current_password: String,
        otpauth_url: String,
        code: String,
        old_code: Option<String>,
    ) -> Result<()> {
        let (password, url, code, old) = (&current_password, &otpauth_url, &code, old_code.as_deref());
        let at = now().max(0) as u64;
        self.security_call(|conn| async move { conn.enable_two_step(password, url, code, at, old).await })
    }

    /// Switches two-step codes off. With them on the server wants a current code, so this
    /// fails then: use [`Core::disable_two_step_with_code`].
    pub fn disable_two_step(&self, current_password: String) -> Result<()> {
        self.disable_two_step_with_code(current_password, None)
    }

    /// As [`Core::disable_two_step`], with the current code from the authenticator app.
    pub fn disable_two_step_with_code(&self, current_password: String, code: Option<String>) -> Result<()> {
        let (password, code) = (&current_password, code.as_deref());
        self.security_call(|conn| async move { conn.disable_two_step(password, code).await })
    }

    /// Makes an app password for another mail program. `expires_at` in Unix seconds, or `None`
    /// for one that does not expire. The secret is in the answer and nowhere afterwards. The
    /// server's limit reached is `Error::Invalid`.
    pub fn create_app_password(&self, description: String, expires_at: Option<i64>) -> Result<NewSecret> {
        self.create_credential(jmap::CredentialKind::AppPassword, description, expires_at)
    }

    pub fn delete_app_password(&self, id: String) -> Result<()> {
        let id = &id;
        self.security_call(|conn| async move { conn.delete_credential(jmap::CredentialKind::AppPassword, id).await })
    }

    /// Makes an API key. It has the account's own rights when the sign-in has them all; a
    /// sign-in with fewer rights (the usual case for this app: its scopes narrow them) makes a
    /// key with a fixed list of the rights the sign-in has, which does not follow later changes
    /// to the account's role. The same holds for [`Core::create_app_password`]. Otherwise as
    /// [`Core::create_app_password`].
    pub fn create_api_key(&self, description: String, expires_at: Option<i64>) -> Result<NewSecret> {
        self.create_credential(jmap::CredentialKind::ApiKey, description, expires_at)
    }

    pub fn delete_api_key(&self, id: String) -> Result<()> {
        let id = &id;
        self.security_call(|conn| async move { conn.delete_credential(jmap::CredentialKind::ApiKey, id).await })
    }

    pub fn rename_passkey(&self, id: String, name: String) -> Result<()> {
        let (id, name) = (&id, &name);
        self.security_call(|conn| async move { conn.rename_passkey(id, name).await })
    }

    /// Deletes a passkey. The host warns first: without another way to sign in the user may
    /// be locked out.
    pub fn delete_passkey(&self, id: String) -> Result<()> {
        let id = &id;
        self.security_call(|conn| async move { conn.delete_passkey(id).await })
    }

    /// Takes an app's access to the account away. For this app's own sign-in
    /// ([`ConnectedApp::is_this_app`]) this is `Error::Invalid`: the user signs out instead.
    pub fn revoke_connected_app(&self, id: String) -> Result<()> {
        let (client, _) = self.sign_in_facts()?;
        let (id, client_id) = (&id, &client.client_id);
        self.security_call(|conn| async move { conn.revoke_connected_app(id, client_id).await })
    }
}

impl Core {
    /// The OAuth client of the sign-in (with what it was granted) and the server's address.
    fn sign_in_facts(&self) -> Result<(OAuthClient, String)> {
        let inner = self.lock();
        let session = inner.session.as_ref().ok_or_else(not_signed_in)?;
        Ok((session.tokens.client().clone(), session.account.server_url.clone()))
    }

    /// [`Core::with_connection`] for the account's security settings. The server answers a refusal the same
    /// way whether the sign-in lacks the security scope or the account's role lacks the permission; only the
    /// first can be mended by signing in again, so the words say which of the two it is.
    fn security_call<T, F, Fut>(&self, f: F) -> Result<T>
    where
        F: Fn(Arc<Connection>) -> Fut,
        Fut: Future<Output = Result<T>>,
    {
        match self.with_connection(f) {
            Err(Error::Invalid { msg }) if jmap::is_security_refusal(&msg) && self.security_scope_missing() => {
                Err(Error::invalid(jmap::SECURITY_SIGN_IN_AGAIN))
            }
            other => other,
        }
    }

    /// The server offers the security scope and this sign-in was made without it.
    fn security_scope_missing(&self) -> bool {
        let Ok((client, server_url)) = self.sign_in_facts() else { return false };
        match self.rt.block_on(auth::account_scopes_offered(&server_url)) {
            Ok(offered) => offered.security && !client.was_granted(auth::SECURITY_SCOPE),
            Err(_) => false,
        }
    }

    fn create_credential(
        &self,
        kind: jmap::CredentialKind,
        description: String,
        expires_at: Option<i64>,
    ) -> Result<NewSecret> {
        let description = &description;
        let at = now();
        self.security_call(|conn| async move { conn.create_credential(kind, description, expires_at, at).await })
    }
}

#[uniffi::export]
impl Core {
    /// The account-wide choice for remote pictures (default: ask for each message).
    pub fn remote_pictures(&self) -> Result<crate::reading::RemotePictures> {
        self.store.remote_pictures(&self.account_id()?)
    }

    pub fn set_remote_pictures(&self, mode: crate::reading::RemotePictures) -> Result<()> {
        self.store.set_remote_pictures(&self.account_id()?, mode)
    }

    /// The senders the user allowed to show remote pictures, as lower-case addresses.
    pub fn remote_allowed_senders(&self) -> Result<Vec<String>> {
        self.store.remote_allowed_senders(&self.account_id()?)
    }

    pub fn allow_remote_sender(&self, sender: String) -> Result<()> {
        self.store.remote_allow_sender(&self.account_id()?, &sender)
    }

    pub fn forget_remote_sender(&self, sender: String) -> Result<()> {
        self.store.remote_forget_sender(&self.account_id()?, &sender)
    }

    /// Whether remote pictures in a message from `sender` may load without a tap. `shared_account` is the
    /// id of another user's account when the message is from one (the answer is then always no: nothing of
    /// the user's choices reaches a shared account), `blocked` is the core's "no remote content" for the
    /// message (S/MIME content).
    pub fn remote_pictures_for(&self, sender: String, shared_account: Option<String>, blocked: bool) -> Result<bool> {
        let account_id = self.account_id()?;
        let shared = shared_account.is_some();
        let mode = self.store.remote_pictures(&account_id)?;
        let allowed = self.store.remote_sender_allowed(&account_id, &sender)?;
        Ok(crate::reading::may_load(shared, blocked, mode, allowed))
    }
}
