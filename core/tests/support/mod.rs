#![allow(dead_code)]
//! An in-process mock of a Stalwart JMAP server for the integration tests: OAuth (PKCE,
//! dynamic registration, rotating refresh tokens), the JMAP session, the mail methods the core
//! uses, and an EventSource push stream. It speaks plain http on 127.0.0.1.
//!
//! The control methods on `MockServer` stand in for "another device" (they change mail and
//! cause push events) or for server trouble (expired tokens, a dead stream, an outage).

mod account;
pub mod admin_mock;
mod ai;
mod calendar;
mod enterprise;
mod files;
mod manage;
mod oauth;
mod public_links;
mod pushsub;
mod shares;
mod sharing;
mod sieve;
mod state;

use std::collections::HashMap;
use std::convert::Infallible;
use std::sync::atomic::{AtomicBool, AtomicU16, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use axum::body::{Body, Bytes};
use axum::extract::{Request, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::Router;
use serde_json::{json, Value};
use tokio::sync::broadcast;
use tokio::task::JoinHandle;

use account::Account;
use calendar::Calendar;
use files::Files;
use manage::Manage;
use oauth::Oauth;
use public_links::PublicLinks;
use pushsub::PushSubs;
use shares::OwnShares;
use sharing::Sharing;
use sieve::Sieve;
use state::{resolve_refs, Attachment, Mail, StreamMsg};

// Only the assistant tests use the mock AI service.
#[allow(unused_imports)]
pub use ai::{MockAi, MockCall, Models, Script, Vendor, USAGE_IN, USAGE_OUT};
#[allow(unused_imports)]
pub use enterprise::{iso, Enterprise, LiveEnd, ADMIN_KEY};
#[allow(unused_imports)]
pub use files::{EMPTY_SHARE_ACCOUNT, MAIL_ONLY_ACCOUNT, SHARED_ACCOUNT};
#[allow(unused_imports)]
pub use manage::{Edition, OTP_CODE, PASSWORD as ACCOUNT_PASSWORD};
#[allow(unused_imports)]
pub use pushsub::{Delivery, SubView};
#[allow(unused_imports)]
pub use sharing::ALL_MAIL_RIGHTS;
/// An identity as the server holds it.
#[derive(Clone, Debug, PartialEq)]
pub struct IdentityView {
    pub id: String,
    pub name: String,
    pub email: String,
    pub signature: String,
    /// `(name, address)`.
    pub reply_to: Vec<(String, String)>,
    pub html_signature: String,
}

pub use state::{MailView, Refusal, Submission, ACCOUNT_ID, USERNAME};

/// The file storage capability.
const FILES_URN: &str = "urn:ietf:params:jmap:filenode";
const SETTINGS_SCOPE: &str = "urn:stalwart:oauth:scope:settings";
const SECURITY_SCOPE: &str = "urn:stalwart:oauth:scope:security";

/// Ids of the seeded mailboxes.
pub const INBOX_ID: &str = "mb1";
pub const ARCHIVE_ID: &str = "mb2";
pub const TRASH_ID: &str = "mb3";
pub const DRAFTS_ID: &str = "mb4";
pub const SENT_ID: &str = "mb5";
pub const JUNK_ID: &str = "mb6";

struct Shared {
    base: String,
    mail: Mutex<Mail>,
    calendar: Mutex<Calendar>,
    /// How long `CalendarEvent/get` takes to answer, in milliseconds.
    calendar_delay_ms: AtomicU64,
    bodies_delay_ms: AtomicU64,
    /// See [`MockServer::set_calendar_refused`].
    calendar_refused: AtomicBool,
    oauth: Mutex<Oauth>,
    /// File storage: the user's own and the spaces other accounts share.
    files: Mutex<Files>,
    /// The fork's public-link API (off: 404, as official Stalwart).
    public_links: Mutex<PublicLinks>,
    /// What other users share: mail folders, calendars and address books of `sh1` to `sh3`.
    sharing: Mutex<Sharing>,
    own_shares: Mutex<OwnShares>,
    /// `/api/account` and the `x:` methods of the user's own account.
    manage: Mutex<Manage>,
    /// Identities, address book and quotas.
    account: Mutex<Account>,
    /// The filter scripts. Taken before `account` when both are needed.
    sieve: Mutex<Sieve>,
    admin: Mutex<admin_mock::Admin>,
    /// `PushSubscription` and the Web Push messages the server would send.
    webpush: Mutex<PushSubs>,
    /// The `maxSizeUpload` the session states, and the upload endpoint enforces.
    upload_limit: AtomicU64,
    /// Downloads answer with this status (0: as usual).
    download_status: AtomicU16,
    /// Downloads arrive in pieces of 64 KiB, this many milliseconds apart (0: all at once).
    download_pause_ms: AtomicU64,
    /// A paced download does not say how long it is.
    download_unsized: AtomicBool,
    /// See [`MockServer::lose_next_submission_answer`].
    lose_submission_answer: AtomicBool,
    /// How many more requests that ask `EmailSubmission/query` are answered with a 500, unexecuted.
    fail_submission_queries: AtomicUsize,
    /// How many more read-backs of one submission's `deliveryStatus` are answered with a 500.
    fail_delivery_reads: AtomicUsize,
    /// See [`MockServer::slow_message_copies`].
    copy_delay_ms: AtomicU64,
    /// See [`MockServer::carry_out_next_submission_late`].
    late_submission_ms: AtomicU64,
    /// See [`MockServer::forbid_submission_queries`].
    forbid_submission_queries: AtomicBool,
    fail_copies: AtomicUsize,
    /// The well-known URL answers with a redirect to the session, as Stalwart does.
    redirect_session: AtomicBool,
    down: AtomicBool,
    /// Requests by path ("/jmap") and, for JMAP calls, by method name ("Email/get").
    counts: Mutex<HashMap<String, usize>>,
    open_streams: AtomicUsize,
    tx: broadcast::Sender<StreamMsg>,
}

impl Shared {
    fn count(&self, key: &str) {
        *self.counts.lock().unwrap().entry(key.to_string()).or_default() += 1;
    }

    fn mail(&self) -> MutexGuard<'_, Mail> {
        self.mail.lock().unwrap()
    }
}

/// The handle. Dropping it stops the server and closes its streams.
pub struct MockServer {
    shared: Arc<Shared>,
    task: JoinHandle<()>,
}

impl Drop for MockServer {
    fn drop(&mut self) {
        let _ = self.shared.tx.send(StreamMsg::Drop);
        self.task.abort();
    }
}

impl MockServer {
    pub async fn start() -> MockServer {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind the mock server");
        let base = format!("http://{}", listener.local_addr().unwrap());
        enterprise::forget(&base);
        let (tx, _) = broadcast::channel(256);
        let shared = Arc::new(Shared {
            base,
            mail: Mutex::new(Mail::new(tx.clone())),
            calendar: Mutex::new(Calendar::default()),
            calendar_delay_ms: AtomicU64::new(0),
            bodies_delay_ms: AtomicU64::new(0),
            calendar_refused: AtomicBool::new(false),
            oauth: Mutex::new(Oauth::new()),
            files: Mutex::new(Files::default()),
            public_links: Mutex::new(PublicLinks::default()),
            sharing: Mutex::new(Sharing::default()),
            own_shares: Mutex::new(OwnShares::default()),
            manage: Mutex::new(Manage::default()),
            account: Mutex::new(Account::default()),
            sieve: Mutex::new(Sieve::default()),
            admin: Mutex::new(admin_mock::Admin::default()),
            webpush: Mutex::new(PushSubs::default()),
            upload_limit: AtomicU64::new(50_000_000),
            download_status: AtomicU16::new(0),
            download_pause_ms: AtomicU64::new(0),
            download_unsized: AtomicBool::new(false),
            lose_submission_answer: AtomicBool::new(false),
            fail_submission_queries: AtomicUsize::new(0),
            fail_delivery_reads: AtomicUsize::new(0),
            copy_delay_ms: AtomicU64::new(0),
            late_submission_ms: AtomicU64::new(0),
            forbid_submission_queries: AtomicBool::new(false),
            fail_copies: AtomicUsize::new(0),
            redirect_session: AtomicBool::new(false),
            down: AtomicBool::new(false),
            counts: Mutex::new(HashMap::new()),
            open_streams: AtomicUsize::new(0),
            tx,
        });
        let app = Router::new()
            .route("/.well-known/oauth-authorization-server", get(oauth_metadata))
            .route("/register", post(register))
            .route("/authorize", get(authorize_http))
            .route("/token", post(token))
            .route("/revoke", post(revoke))
            .route("/.well-known/jmap", get(well_known))
            .route("/api/account", get(account_any))
            .route("/api/sharelink/{action}", post(public_link_call))
            .route("/jmap/session", get(session))
            .route("/jmap", post(jmap))
            .route("/jmap/upload/{account}", post(upload).layer(axum::extract::DefaultBodyLimit::disable()))
            .route("/jmap/download/{account}/{blob}/{name}", get(download))
            .route("/eventsource", get(eventsource))
            .route("/api/live/metrics", get(enterprise::live))
            .layer(middleware::from_fn_with_state(shared.clone(), gate))
            .with_state(shared.clone());
        let task = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        MockServer { shared, task }
    }

    /// `http://127.0.0.1:<port>`, no trailing slash.
    pub fn url(&self) -> String {
        self.shared.base.clone()
    }

    pub fn account_id(&self) -> &'static str {
        ACCOUNT_ID
    }

    pub fn username(&self) -> &'static str {
        USERNAME
    }

    // ---- the account's own management (masked addresses, security) ---------------------

    /// Changes what the server is like and reads or changes its state; see `support/manage.rs`.
    pub fn manage<T>(&self, f: impl FnOnce(&mut Manage) -> T) -> T {
        f(&mut self.shared.manage.lock().unwrap())
    }

    /// The server offers the settings and security scopes and grants them (or offers them and
    /// grants nothing: a sign-in made before the app asked for them).
    pub fn set_account_scopes(&self, offered: bool, granted: bool) {
        let mut manage = self.shared.manage.lock().unwrap();
        manage.offered = offered;
        manage.granted = granted;
    }

    // ---- Web Push ---------------------------------------------------------------------

    /// Runs `f` on the mock's push subscriptions.
    pub fn webpush<T>(&self, f: impl FnOnce(&mut PushSubs) -> T) -> T {
        f(&mut self.shared.webpush.lock().unwrap())
    }

    /// The subscriptions the server holds (the ones that did not expire).
    pub fn webpush_subscriptions(&self) -> Vec<SubView> {
        self.webpush(|p| p.views())
    }

    /// The messages the server sent to Google since the last call, encrypted.
    pub fn webpush_take_deliveries(&self) -> Vec<Delivery> {
        self.webpush(|p| std::mem::take(&mut p.deliveries))
    }

    /// What the server would send to every verified subscription for `plain`, and does.
    pub fn webpush_send(&self, plain: &Value) -> Vec<Delivery> {
        self.webpush(|p| p.send_to_verified(plain))
    }

    /// The `EmailPush` the server sends for a new message, to every verified subscription.
    pub fn webpush_email_push(&self, subject: &str) -> Vec<Delivery> {
        self.webpush_send(&json!({
            "@type": "EmailPush", "accountId": ACCOUNT_ID, "state": "s",
            "emails": [{ "id": "e1", "subject": subject, "preview": "secret preview" }],
        }))
    }

    /// A `StateChange` for the account.
    pub fn webpush_state_change(&self) -> Vec<Delivery> {
        self.webpush_send(
            &json!({ "@type": "StateChange", "changed": { ACCOUNT_ID: { "Email": "s", "Mailbox": "s" } } }),
        )
    }

    /// A `CalendarAlert`.
    pub fn webpush_calendar_alert(&self, event_id: &str, alert_id: &str) -> Vec<Delivery> {
        self.webpush_send(&json!({
            "@type": "CalendarAlert", "accountId": ACCOUNT_ID, "calendarEventId": event_id,
            "uid": "u", "recurrenceId": null, "alertId": alert_id,
        }))
    }

    // ---- OAuth helpers ---------------------------------------------------------------

    /// What the browser step does, without HTTP: takes the URL the app would open and returns
    /// the callback URL the browser would be sent to (code and state attached).
    pub fn authorize(&self, authorize_url: &str) -> Result<String, String> {
        let url = url::Url::parse(authorize_url).map_err(|e| e.to_string())?;
        let params: HashMap<String, String> = url.query_pairs().into_owned().collect();
        self.shared.oauth.lock().unwrap().authorize(&params)
    }

    /// An access token without an OAuth round trip, for tests about something else.
    pub fn issue_access_token(&self) -> String {
        self.shared.oauth.lock().unwrap().mint_access_token()
    }

    // ---- "another device": these change mail and push an event ----------------------

    /// New unread mail in the Inbox, received now. Returns the message id.
    pub fn deliver(&self, from_name: &str, from_email: &str, subject: &str, preview: &str) -> String {
        self.deliver_at(from_name, from_email, subject, preview, state::now_secs())
    }

    /// Like `deliver`, with `received_at` in Unix seconds.
    pub fn deliver_at(
        &self,
        from_name: &str,
        from_email: &str,
        subject: &str,
        preview: &str,
        received_at: i64,
    ) -> String {
        self.shared.mail().deliver(from_name, from_email, subject, preview, received_at)
    }

    /// Like `deliver`, into the folder `mailbox_id` (a filter, or a rule of the server, put it
    /// there): a push event as for any new mail.
    pub fn deliver_in(
        &self,
        mailbox_id: &str,
        from_name: &str,
        from_email: &str,
        subject: &str,
        preview: &str,
    ) -> String {
        self.deliver_in_at(mailbox_id, from_name, from_email, subject, preview, state::now_secs())
    }

    /// Like `deliver_in`, with `received_at` in Unix seconds.
    pub fn deliver_in_at(
        &self,
        mailbox_id: &str,
        from_name: &str,
        from_email: &str,
        subject: &str,
        preview: &str,
        received_at: i64,
    ) -> String {
        self.shared.mail().deliver_in(mailbox_id, from_name, from_email, subject, preview, received_at)
    }

    /// Another client moves the message so that it is only in this folder.
    pub fn move_to_mailbox(&self, id: &str, mailbox_id: &str) {
        let mut mail = self.shared.mail();
        let target = mailbox_id.to_string();
        assert!(
            mail.update_email(id, |e| {
                e.mailbox_ids.clear();
                e.mailbox_ids.insert(target);
            }),
            "no message '{id}'"
        );
    }

    /// Another client files the message in one more folder.
    pub fn add_to_mailbox(&self, id: &str, mailbox_id: &str) {
        let mut mail = self.shared.mail();
        let target = mailbox_id.to_string();
        assert!(
            mail.update_email(id, |e| {
                e.mailbox_ids.insert(target);
            }),
            "no message '{id}'"
        );
    }

    /// The next `n` `Email/import` calls fail with `serverFail`.
    pub fn fail_next_imports(&self, n: usize) {
        self.shared.mail().import_fail = n;
    }

    /// The whole RFC 5322 text of a message that was imported (the app's signed or encrypted messages).
    pub fn raw_of(&self, id: &str) -> Option<Vec<u8>> {
        self.shared.mail().emails.get(id).and_then(|e| e.raw.clone())
    }

    /// After this many more message changes `Email/set` answers `serverFail` for the rest.
    pub fn set_email_set_budget(&self, budget: Option<usize>) {
        self.shared.mail().email_set_budget = budget;
    }

    /// The folders as the server holds them: `(id, name, parent, role)`, in the order made.
    pub fn mailbox_list(&self) -> Vec<(String, String, Option<String>, Option<String>)> {
        let mail = self.shared.mail();
        let all = mail.mailboxes.iter();
        all.map(|m| (m.id.clone(), m.name.clone(), m.parent_id.clone(), m.role.map(str::to_string))).collect()
    }

    pub fn mark_read(&self, id: &str) {
        self.edit(id, |e| {
            e.keywords.insert("$seen".into());
        });
    }

    /// Puts a keyword on a message, as another client or a half-done request would.
    pub fn add_keyword(&self, id: &str, keyword: &str) {
        self.edit(id, |e| {
            e.keywords.insert(keyword.to_string());
        });
    }

    pub fn mark_unread(&self, id: &str) {
        self.edit(id, |e| {
            e.keywords.remove("$seen");
        });
    }

    /// Moves the message so that it is only in the mailbox with this role
    /// ("inbox", "archive", "trash", "drafts", "sent", "junk").
    pub fn move_to(&self, id: &str, role: &str) {
        let mut mail = self.shared.mail();
        let target = mail.mailbox_id_by_role(role).unwrap_or_else(|| panic!("no mailbox with role '{role}'"));
        assert!(
            mail.update_email(id, |e| {
                e.mailbox_ids.clear();
                e.mailbox_ids.insert(target);
            }),
            "no message '{id}'"
        );
    }

    /// Puts the messages in one thread. A message is its own thread until it is told otherwise.
    pub fn set_thread(&self, id: &str, thread_id: &str) {
        self.edit(id, |e| e.thread = Some(thread_id.to_string()));
    }

    /// The plain-text and HTML versions of a message; `None` leaves a version out.
    pub fn set_bodies(&self, id: &str, text: Option<&str>, html: Option<&str>) {
        self.edit(id, |e| {
            e.text = text.map(str::to_string);
            e.html = html.map(str::to_string);
        });
    }

    /// `(name, email)` pairs for the To and Cc headers.
    pub fn set_recipients(&self, id: &str, to: &[(&str, &str)], cc: &[(&str, &str)]) {
        let pairs = |l: &[(&str, &str)]| l.iter().map(|(n, e)| (n.to_string(), e.to_string())).collect();
        self.edit(id, |e| {
            e.to = pairs(to);
            e.cc = pairs(cc);
        });
    }

    /// The delivery headers the server wrote on a message, as `(header name, address)` in the
    /// order they stand (newest first), for `Delivered-To`, `X-Original-To` and `Envelope-To`.
    pub fn set_delivery_headers(&self, id: &str, headers: &[(&str, &str)]) {
        self.edit(id, |e| e.delivery = headers.iter().map(|(n, v)| (n.to_string(), v.to_string())).collect());
    }

    /// Adds a file to a message and returns its blob id. An `inline` file with a `cid` is one
    /// the HTML shows: the server lists it with the body, not with the attachments.
    pub fn add_attachment(
        &self,
        id: &str,
        name: &str,
        mime_type: &str,
        bytes: &[u8],
        cid: Option<&str>,
        inline: bool,
    ) -> String {
        let mut blob_id = String::new();
        self.edit(id, |e| {
            blob_id = format!("blob-{id}-{}", e.attachments.len());
            e.attachments.push(Attachment {
                blob_id: blob_id.clone(),
                name: name.into(),
                mime_type: mime_type.into(),
                cid: cid.map(str::to_string),
                inline,
                bytes: bytes.to_vec(),
            });
        });
        blob_id
    }

    /// Gives a message its raw RFC 5322 bytes: the blob `b<id>` serves them and `bodyStructure` shows
    /// their parts.
    pub fn set_raw(&self, id: &str, raw: &[u8]) {
        self.edit(id, |e| e.raw = Some(raw.to_vec()));
    }

    pub fn destroy(&self, id: &str) {
        assert!(self.shared.mail().destroy(id), "no message '{id}'");
    }

    fn edit(&self, id: &str, f: impl FnOnce(&mut state::Email)) {
        assert!(self.shared.mail().update_email(id, f), "no message '{id}'");
    }

    // ---- calendar ----------------------------------------------------------------------

    /// Stores a JSCalendar Event or Task (`@type` defaults to "Event") and returns its id.
    /// Nothing is pushed: the server only pushes when an alarm fires, see `fire_alert`.
    pub fn add_event(&self, event: Value) -> String {
        self.shared.calendar.lock().unwrap().add(event)
    }

    /// The event is deleted: `CalendarEvent/get` reports it in `notFound`.
    pub fn remove_event(&self, id: &str) {
        assert!(self.shared.calendar.lock().unwrap().remove(id), "no event '{id}'");
    }

    /// Another client changes an event (a JSCalendar patch); the calendar state moves.
    pub fn patch_event(&self, id: &str, patch: Value) {
        self.shared.calendar.lock().unwrap().patch(id, &patch);
    }

    /// `CalendarEvent/set` refuses for good a change of this event id, or the making of an event with this title.
    pub fn refuse_event(&self, id_or_title: &str) {
        self.shared.calendar.lock().unwrap().refuse.insert(id_or_title.to_string());
    }

    /// `CalendarEvent/set` fails as a whole, method-level `forbidden` (`false` ends it).
    pub fn fail_calendar_sets(&self, fails: bool) {
        self.shared.calendar.lock().unwrap().set_fails = fails;
    }

    /// `CalendarEvent/get` fails as a whole, method-level `forbidden` (`false` ends it).
    pub fn fail_event_gets(&self, fails: bool) {
        self.shared.calendar.lock().unwrap().get_fails = fails;
    }

    /// `Calendar/get` answers with an empty list (`false` puts the calendars back).
    pub fn hide_calendars(&self, hidden: bool) {
        self.shared.calendar.lock().unwrap().no_calendars = hidden;
    }

    /// The next `CalendarEvent/changes` answers `cannotCalculateChanges`.
    pub fn forget_calendar_history(&self) {
        self.shared.calendar.lock().unwrap().forget_history = true;
    }

    /// An event as the server has it now.
    pub fn event(&self, id: &str) -> Option<Value> {
        self.shared.calendar.lock().unwrap().event(id)
    }

    /// Every event, in the order they were made.
    pub fn events(&self) -> Vec<Value> {
        self.shared.calendar.lock().unwrap().events()
    }

    /// Another calendar (the first, `cal1` "Personal", is there from the start). One that is
    /// not `visible` has `isVisible` false; one that is not `writable` has no write rights.
    pub fn add_calendar(&self, id: &str, name: &str, visible: bool, writable: bool) {
        self.shared.calendar.lock().unwrap().add_calendar(id, name, visible, writable);
    }

    /// The addresses `ParticipantIdentity/get` gives for the user (default: the sign-in name).
    pub fn set_calendar_addresses(&self, addresses: &[&str]) {
        self.shared.calendar.lock().unwrap().set_addresses(addresses);
    }

    /// The `maxExpandedQueryDuration` the session states (default `P52W1D`, which is what
    /// Stalwart says); `None` leaves it out.
    pub fn set_calendar_max_span(&self, span: Option<&str>) {
        self.shared.calendar.lock().unwrap().max_span = span.map(str::to_string);
    }

    /// Makes `ParticipantIdentity/get` fail (or work again).
    pub fn set_calendar_identities_fail(&self, fails: bool) {
        self.shared.calendar.lock().unwrap().identities_fail = fails;
    }

    /// The ids of the events a change asked the server to send scheduling messages for.
    pub fn scheduled_events(&self) -> Vec<String> {
        self.shared.calendar.lock().unwrap().scheduled.clone()
    }

    /// The alarm fires: a `CalendarAlert` goes out on every open stream that asked for that
    /// type. The event need not exist (it may have been deleted since).
    pub fn fire_alert(&self, event_id: &str, alert_id: &str, recurrence_id: Option<&str>) {
        let uid = self.shared.calendar.lock().unwrap().uid_of(event_id).unwrap_or_else(|| format!("uid-{event_id}"));
        let data = json!({
            "accountId": ACCOUNT_ID,
            "calendarEventId": event_id,
            "uid": uid,
            "recurrenceId": recurrence_id,
            "alertId": alert_id,
        });
        let _ = self.shared.tx.send(StreamMsg::CalendarAlert { data });
    }

    /// A `StateChange` that names only the notice types, as the server sends when it records one.
    pub fn push_notice_state(&self) {
        let changed = json!({ ACCOUNT_ID: { "CalendarEventNotification": "n", "ShareNotification": "n" } });
        let _ = self.shared.tx.send(StreamMsg::State { id: 900, changed });
    }

    /// Another client changes `property` of the event right after this client's next
    /// `CalendarEvent/get` (each call queues one change): its write then finds the state moved.
    pub fn change_event_after_next_get(&self, id: &str, property: &str, value: Value) {
        self.shared.calendar.lock().unwrap().interfere.push_back((id.into(), property.into(), value));
    }

    /// Makes `CalendarEvent/get` slow, to show that nothing else waits for it.
    pub fn set_calendar_delay(&self, delay: Duration) {
        self.shared.calendar_delay_ms.store(delay.as_millis() as u64, Ordering::SeqCst);
    }

    /// Makes `CalendarEvent/get` answer 401 while everything else keeps working. Expiring
    /// the tokens would do that too, but it also ends the session of any pass that happens to
    /// be running, and an alert pushed while the stream is being replaced is never seen.
    pub fn set_calendar_refused(&self, refused: bool) {
        self.shared.calendar_refused.store(refused, Ordering::SeqCst);
    }

    // ---- trouble ---------------------------------------------------------------------

    /// Lifetime of access tokens issued from now on, in seconds (default 3600).
    pub fn set_access_token_lifetime(&self, secs: u64) {
        self.shared.oauth.lock().unwrap().lifetime_secs = secs;
    }

    /// Every access token issued so far stops working now (the JMAP endpoints answer 401).
    pub fn expire_access_tokens(&self) {
        self.shared.oauth.lock().unwrap().expire_access_tokens();
    }

    /// The user revoked the app: every refresh token fails with `invalid_grant`. A new
    /// sign-in still works.
    pub fn revoke_grant(&self) {
        self.shared.oauth.lock().unwrap().refresh.clear();
    }

    /// Closes every open EventSource connection from the server side.
    pub fn drop_event_streams(&self) {
        let _ = self.shared.tx.send(StreamMsg::Drop);
    }

    /// While down, every request gets 503 and open streams are closed.
    pub fn set_down(&self, down: bool) {
        self.shared.down.store(down, Ordering::SeqCst);
        if down {
            self.drop_event_streams();
        }
    }

    /// Stalwart's own state strings from now on (and an empty answer for a state ahead of the server).
    pub fn use_stalwart_states(&self) {
        self.shared.mail().use_stalwart_states();
    }

    /// The server goes back `by` states, as after a restore from a backup.
    pub fn rewind_states(&self, by: u64) {
        self.shared.mail().rewind_states(by);
    }

    /// States up to now become unknown to `/changes` (`cannotCalculateChanges`). The current
    /// state still works.
    pub fn forget_changes_before_now(&self) {
        self.shared.mail().forget_changes();
    }

    /// While set, `Email/get` that asks for body values fails with a server error; everything
    /// else (headers, changes, actions) keeps working.
    pub fn set_bodies_fail(&self, fail: bool) {
        self.shared.mail().bodies_fail = fail;
    }

    /// While set, `Email/get` that asks for delivery headers (`Delivered-To` etc.) fails with a
    /// server error; unsubscribe-header lookups keep working.
    pub fn set_delivery_headers_fail(&self, fail: bool) {
        self.shared.mail().delivery_headers_fail = fail;
    }

    /// Every `Email/get` that asks for body values is answered this long after it came.
    pub fn set_bodies_delay(&self, delay: Duration) {
        self.shared.bodies_delay_ms.store(delay.as_millis() as u64, Ordering::SeqCst);
    }

    /// With false, mutations stop producing push events: a stream that is open but dead.
    pub fn set_push_enabled(&self, enabled: bool) {
        self.shared.mail().push_enabled = enabled;
    }

    // ---- sending ---------------------------------------------------------------------

    /// Makes `EmailSubmission/set` refuse (`None` accepts again).
    pub fn set_submission_refusal(&self, refusal: Option<Refusal>) {
        self.shared.mail().refusal = refusal;
    }

    /// The server refuses this recipient at RCPT TO, with this SMTP reply, while it accepts the
    /// submission itself and answers it as created (`deliveryStatus.<address>.delivered` is `no`).
    pub fn refuse_recipient(&self, address: &str, reply: &str) {
        self.shared.mail().refused_recipients.insert(address.to_lowercase(), reply.to_string());
    }

    /// The most `EmailSubmission` records the account may hold; one more is `overQuota`.
    pub fn set_submission_limit(&self, limit: Option<usize>) {
        self.shared.mail().submission_limit = limit;
    }

    /// Records of messages that left, as another program or an old "send later" leaves them.
    pub fn fill_submission_records(&self, n: usize) {
        self.fill_records(n, 0);
    }

    /// Records of messages the server still holds back (they cannot be cleared).
    pub fn fill_pending_submission_records(&self, n: usize) {
        self.fill_records(n, state::now_ms() + 3_600_000);
    }

    fn fill_records(&self, n: usize, release_at_ms: u64) {
        let mut mail = self.shared.mail();
        for i in 0..n {
            let id = format!("old{}", mail.submissions.len());
            mail.submissions.push(Submission {
                id,
                identity_id: "i1".into(),
                email_id: format!("gone{i}"),
                recipients: vec!["far@example.test".into()],
                hold: None,
                release_at_ms,
                cancelled: false,
                destroyed: false,
                refused: Vec::new(),
            });
        }
    }

    /// How many submissions the server was asked to make (`create`), accepted or not.
    pub fn submission_set_calls(&self) -> usize {
        self.shared.mail().submission_create_calls
    }

    /// How many submission records the server holds (destroyed ones are gone).
    pub fn submission_records(&self) -> usize {
        self.shared.mail().submissions.iter().filter(|s| !s.destroyed).count()
    }

    /// The next request that holds an `EmailSubmission/set` is carried out, and the answer is
    /// lost: the client gets a 500. The message is sent all the same.
    pub fn lose_next_submission_answer(&self) {
        self.shared.lose_submission_answer.store(true, Ordering::SeqCst);
    }

    /// Requests that make a message (`Email/set` with a `create`, as a draft copy is made) take
    /// `delay` to answer, and the next `fail` of them are then answered with a 500, unexecuted: a
    /// slow network in front of the send.
    pub fn slow_message_copies(&self, delay: Duration, fail: usize) {
        self.shared.copy_delay_ms.store(delay.as_millis() as u64, Ordering::SeqCst);
        self.shared.fail_copies.store(fail, Ordering::SeqCst);
    }

    /// The next request that creates a submission is answered at once with a 504 (a gateway that
    /// gave up waiting) and carried out by the server `after` that, as if it had been held up on the
    /// way: a question asked meanwhile finds no submission.
    pub fn carry_out_next_submission_late(&self, after: Duration) {
        self.shared.late_submission_ms.store(after.as_millis() as u64, Ordering::SeqCst);
    }

    /// While on, every `EmailSubmission/query` is answered with a method error `forbidden` (the
    /// request itself is answered 200): the server refuses the question.
    pub fn forbid_submission_queries(&self, on: bool) {
        self.shared.forbid_submission_queries.store(on, Ordering::SeqCst);
    }

    /// The next `n` requests that ask `EmailSubmission/query` fail with a 500 before they run: the
    /// client cannot ask what became of a submission.
    pub fn fail_next_submission_queries(&self, n: usize) {
        self.shared.fail_submission_queries.store(n, Ordering::SeqCst);
    }

    /// The next `n` read-backs of what a submission did with its recipients (`deliveryStatus` of
    /// one record, asked on its own) fail with a 500: the submission itself was made.
    pub fn fail_next_delivery_reads(&self, n: usize) {
        self.shared.fail_delivery_reads.store(n, Ordering::SeqCst);
    }

    /// Records of messages that left at `release_at_ms` (milliseconds since the epoch).
    pub fn fill_submission_records_at(&self, n: usize, release_at_ms: u64) {
        self.fill_records(n, release_at_ms);
    }

    /// The server refuses every recipient of the submissions of `email_id` when it releases them
    /// (as Stalwart does for a held message): their records turn `final`, nothing leaves.
    pub fn refuse_all_of(&self, email_id: &str, reply: &str) {
        for s in self.shared.mail().submissions.iter_mut().filter(|s| s.email_id == email_id && !s.cancelled) {
            s.refused = s.recipients.iter().map(|r| (r.clone(), reply.to_string())).collect();
        }
    }

    /// Every submission record the server holds (destroyed ones are gone).
    pub fn all_submission_records(&self) -> Vec<Submission> {
        self.shared.mail().submissions.iter().filter(|s| !s.destroyed).cloned().collect()
    }

    /// A `final` record of `email_id` whose every recipient was refused, as an earlier try whose
    /// record could not be destroyed leaves it. Nothing was sent.
    pub fn add_refused_record(&self, email_id: &str, address: &str, reply: &str) {
        let mut mail = self.shared.mail();
        let id = format!("old{}", mail.submissions.len());
        mail.submissions.push(Submission {
            id,
            identity_id: "i1".into(),
            email_id: email_id.to_string(),
            recipients: vec![address.to_string()],
            hold: None,
            release_at_ms: 0,
            cancelled: false,
            destroyed: false,
            refused: vec![(address.to_string(), reply.to_string())],
        });
    }

    /// Records of messages that were cancelled (held back, then taken back).
    pub fn fill_cancelled_submission_records(&self, emails: &[&str]) {
        let mut mail = self.shared.mail();
        for email in emails {
            let id = format!("old{}", mail.submissions.len());
            mail.submissions.push(Submission {
                id,
                identity_id: "i1".into(),
                email_id: email.to_string(),
                recipients: vec!["far@example.test".into()],
                hold: None,
                release_at_ms: state::now_ms() + 3_600_000,
                cancelled: true,
                destroyed: false,
                refused: Vec::new(),
            });
        }
    }

    /// Another client cancels everything held back (it does not put the messages back).
    pub fn cancel_held(&self) {
        let now = state::now_ms();
        for s in self.shared.mail().submissions.iter_mut().filter(|s| s.undo_status(now) == "pending") {
            s.cancelled = true;
        }
    }

    /// The largest upload the server takes, in bytes (the session says so and the upload
    /// endpoint answers 413 above it). Set it before a client connects.
    /// Every download is answered with this HTTP status (0 to serve as usual).
    pub fn set_download_status(&self, status: u16) {
        self.shared.download_status.store(status, Ordering::SeqCst);
    }

    /// Downloads come in pieces of 64 KiB with `ms` between them (0 for all at once); `unsized_`
    /// leaves out the length, as a server that streams does.
    pub fn pace_downloads(&self, ms: u64, unsized_: bool) {
        self.shared.download_pause_ms.store(ms, Ordering::SeqCst);
        self.shared.download_unsized.store(unsized_, Ordering::SeqCst);
    }

    /// The server stops listening: later connections are refused.
    pub fn shut_down(&self) {
        self.task.abort();
    }

    pub fn set_upload_limit(&self, bytes: u64) {
        self.shared.upload_limit.store(bytes, Ordering::SeqCst);
    }

    // ---- file storage ----------------------------------------------------------------

    /// Turns on the file storage: the user's own space (empty) and the accounts of
    /// [`SHARED_ACCOUNT`] (shares the folder `Shared`, id 1, with `ReadOnly` 2 and `hello.txt`
    /// 3), [`EMPTY_SHARE_ACCOUNT`] and [`MAIL_ONLY_ACCOUNT`]. Do it before a client connects.
    /// Serves the fork's public-link API (`support/public_links.rs`); off, it answers 404.
    pub fn enable_public_links(&self) {
        self.shared.public_links.lock().unwrap().enabled = true;
    }

    /// The live public links of a file of the user's own space.
    pub fn public_link_count(&self, file_id: &str) -> usize {
        self.shared.public_links.lock().unwrap().count(file_id)
    }

    /// The bodies of the public-link requests received, by action.
    pub fn public_link_requests(&self) -> Vec<(String, Value)> {
        self.shared.public_links.lock().unwrap().requests.clone()
    }

    pub fn enable_files(&self) {
        self.shared.files.lock().unwrap().enable();
        self.shared.redirect_session.store(true, Ordering::SeqCst);
    }

    /// Whether the user may make things at the top level of their own space (the session says).
    pub fn set_files_top_level_allowed(&self, allowed: bool) {
        self.shared.files.lock().unwrap().set_own_may_top(allowed);
    }

    /// A folder. `rights` of `None`: all (own space) or read, add and change content (shared).
    pub fn add_folder(
        &self,
        account: &str,
        parent: Option<&str>,
        name: &str,
        rights: Option<&[&'static str]>,
    ) -> String {
        self.shared.files.lock().unwrap().add_folder(account, parent, name, rights)
    }

    /// A file with this content.
    pub fn add_file(&self, account: &str, parent: Option<&str>, name: &str, bytes: &[u8], media_type: &str) -> String {
        self.shared.files.lock().unwrap().add_file(account, parent, name, bytes, media_type)
    }

    /// The rights of a folder, by their JMAP names (`mayRead`, `mayAddChildren`, ...).
    pub fn set_folder_rights(&self, account: &str, id: &str, rights: &[&'static str]) {
        self.shared.files.lock().unwrap().set_rights(account, id, rights);
    }

    /// Sets the `modified` time of a node, as an RFC 3339 UTC string.
    pub fn set_file_modified(&self, account: &str, id: &str, at: &str) {
        self.shared.files.lock().unwrap().set_modified(account, id, at);
    }

    /// Removes a node and what is under it, as another client would.
    pub fn remove_file_node(&self, account: &str, id: &str) {
        self.shared.files.lock().unwrap().remove(account, id);
    }

    /// Every node of the account (`id`, `@type`, `parentId`, `name`, and for a file `size`,
    /// `blobId`, `mediaType`; for a folder `myRights`).
    pub fn file_nodes(&self, account: &str) -> Vec<Value> {
        self.shared.files.lock().unwrap().dump(account)
    }

    /// The content of a file as the server holds it.
    pub fn file_content(&self, account: &str, id: &str) -> Option<Vec<u8>> {
        self.shared.files.lock().unwrap().content(account, id)
    }

    /// `(account named in the URL, bytes)` of every upload the server received.
    pub fn file_uploads(&self) -> Vec<(String, usize)> {
        self.shared.files.lock().unwrap().uploads.clone()
    }

    /// The account named in the URL of every download the server received.
    pub fn file_downloads(&self) -> Vec<String> {
        self.shared.files.lock().unwrap().downloads.clone()
    }

    /// The next upload is refused with HTTP 429 and this `Retry-After` (seconds).
    pub fn refuse_next_upload_with_429(&self, retry_after_secs: u64) {
        self.shared.files.lock().unwrap().upload_429 = Some(retry_after_secs);
    }

    /// The next create, update or destroy of a node fails with this set error.
    pub fn fail_next_file_set(&self, kind: &'static str, description: &str) {
        self.shared.files.lock().unwrap().next_set_error = Some((kind, description.to_string()));
    }

    /// The most ids a `FileNode/get` takes (the session says it) and a `FileNode/query` gives.
    /// Set it before a client connects.
    pub fn set_file_limits(&self, get_max: usize, query_max: usize) {
        let mut files = self.shared.files.lock().unwrap();
        (files.get_max, files.query_max) = (get_max, query_max);
    }

    // ---- sharing: what other users share with the user ------------------------------------

    /// Runs `f` on what the mock holds of other users' shares (the accounts `sh1` to `sh3`; the
    /// ones that share something are in the session). Do it before a client connects, or
    /// between two of its calls to change the share.
    pub fn sharing<T>(&self, f: impl FnOnce(&mut Sharing) -> T) -> T {
        self.shared.redirect_session.store(true, Ordering::SeqCst);
        f(&mut self.shared.sharing.lock().unwrap())
    }

    /// Runs `f` on what the mock holds of the user's own shares: whom their folders, calendars,
    /// address books and file folders are shared with, and the directory of users.
    pub fn own_shares<T>(&self, f: impl FnOnce(&mut OwnShares) -> T) -> T {
        f(&mut self.shared.own_shares.lock().unwrap())
    }

    /// Adds a JSContact card to the address book and returns its id.
    pub fn add_contact(&self, card: Value) -> String {
        self.shared.account.lock().unwrap().add_contact(card)
    }

    /// With false the server has no contacts (the session names no capability).
    pub fn set_contacts_enabled(&self, enabled: bool) {
        self.shared.account.lock().unwrap().contacts_enabled = enabled;
    }

    /// Adds an address book (the default one is `b`, writable).
    pub fn add_address_book(&self, id: &str, name: &str, may_write: bool) {
        self.shared.account.lock().unwrap().add_address_book(id, name, may_write);
    }

    /// The cards the server holds, in the order they were made.
    pub fn contact_cards(&self) -> Vec<Value> {
        self.shared.account.lock().unwrap().cards()
    }

    pub fn contact_card(&self, id: &str) -> Option<Value> {
        self.shared.account.lock().unwrap().card(id)
    }

    /// Another client changes a property of a card right after the next `ContactCard/get`: a
    /// write that was built from that read meets a changed card.
    pub fn interfere_with_contact(&self, id: &str, property: &str, value: Value) {
        self.shared.account.lock().unwrap().interfere.push_back((id.into(), property.into(), value));
    }

    /// Sets a property of a card at once, as another client would.
    pub fn set_contact_property(&self, id: &str, property: &str, value: Value) {
        self.shared.account.lock().unwrap().set_card_property(id, property, value);
    }

    /// Deletes a card at once, as another client would.
    pub fn remove_contact(&self, id: &str) {
        self.shared.account.lock().unwrap().remove_card(id);
    }

    /// The most ids a `ContactCard/query` gives, whatever its `limit` says.
    pub fn set_contact_query_limit(&self, limit: usize) {
        self.shared.account.lock().unwrap().query_limit = limit;
    }

    /// The `properties` every `ContactCard/get` asked for so far (`null` for all of them).
    pub fn contact_get_properties(&self) -> Vec<Value> {
        self.shared.account.lock().unwrap().card_get_properties.clone()
    }

    /// The away message as the server holds it.
    pub fn vacation(&self) -> Value {
        self.shared.account.lock().unwrap().vacation()
    }

    /// Another client changes properties of the away message. Switching it on switches the
    /// active filter script off, as on the real server.
    pub fn set_vacation(&self, properties: Value) {
        let mut sieve = self.shared.sieve.lock().unwrap();
        let mut account = self.shared.account.lock().unwrap();
        account.set_vacation(properties);
        sieve.vacation_changed(&account);
    }

    // ---- filter scripts ----------------------------------------------------------------

    /// With true the server keeps the away message as Stalwart 1.2 does, in `managed`.
    pub fn set_sieve_managed(&self, on: bool) {
        self.shared.sieve.lock().unwrap().managed = on;
    }

    /// With false the server has no filter scripts (the session names no capability).
    pub fn set_sieve_enabled(&self, enabled: bool) {
        self.shared.sieve.lock().unwrap().enabled = enabled;
    }

    /// The extensions the account says a script may require.
    pub fn set_sieve_extensions(&self, extensions: &[&str]) {
        self.shared.sieve.lock().unwrap().extensions = extensions.iter().map(|e| e.to_string()).collect();
    }

    /// With true, the first successful write of a script is followed by failing reads of scripts
    /// (a network failure between the write and the read-back); false mends them.
    pub fn break_sieve_reads_after_write(&self, on: bool) {
        let mut sieve = self.shared.sieve.lock().unwrap();
        sieve.break_reads_after_write = on;
        if !on {
            sieve.reads_broken = false;
        }
    }

    /// The `maxSizeScript` the account says, and the set and validate calls enforce.
    pub fn set_sieve_max_size(&self, bytes: u64) {
        self.shared.sieve.lock().unwrap().max_size = bytes;
    }

    /// With a text, the server refuses every script it is asked to validate or write, with it.
    pub fn refuse_sieve_validation(&self, why: Option<&str>) {
        self.shared.sieve.lock().unwrap().refusal = why.map(str::to_string);
    }

    /// With true the server names its errors as the RFC does (`invalidSieve`).
    pub fn set_sieve_rfc_error_names(&self, rfc: bool) {
        self.shared.sieve.lock().unwrap().rfc_names = rfc;
    }

    /// `(name, active)` of every script, the away message's `vacation` first.
    pub fn sieve_scripts(&self) -> Vec<(String, bool)> {
        let sieve = self.shared.sieve.lock().unwrap();
        sieve.list(&self.shared.account.lock().unwrap())
    }

    /// The name of the active script, if one is.
    pub fn sieve_active(&self) -> Option<String> {
        self.sieve_scripts().into_iter().find(|(_, active)| *active).map(|(name, _)| name)
    }

    /// The text of a script by name.
    pub fn sieve_text(&self, name: &str) -> Option<String> {
        self.shared.sieve.lock().unwrap().text(name)
    }

    /// Another client writes a script (makes it, or replaces the text of the one of that name)
    /// and activates it when it says so. Nothing is validated.
    pub fn put_sieve_script(&self, name: &str, text: &str, active: bool) {
        let mut sieve = self.shared.sieve.lock().unwrap();
        let mut account = self.shared.account.lock().unwrap();
        sieve.put(&mut account, name, text, active);
    }

    /// Another client activates or deactivates a script by name.
    pub fn set_sieve_active(&self, name: &str, active: bool) {
        let mut sieve = self.shared.sieve.lock().unwrap();
        let mut account = self.shared.account.lock().unwrap();
        sieve.set_active(&mut account, name, active);
    }

    // ---- folders -----------------------------------------------------------------------

    /// Another client makes a folder (`parent` is the id of the folder it is in).
    pub fn add_mailbox(&self, id: &str, name: &str, parent: Option<&str>) {
        self.shared.mail().add_mailbox(id, name, parent);
    }

    pub fn rename_mailbox(&self, id: &str, name: &str) {
        self.shared.mail().rename_mailbox(id, name);
    }

    pub fn remove_mailbox(&self, id: &str) {
        self.shared.mail().remove_mailbox(id);
    }

    /// The message has a List-Id header.
    pub fn set_list_id(&self, id: &str, value: &str) {
        self.shared.mail().list_ids.insert(id.to_string(), value.to_string());
    }

    /// The most ids a `SearchSnippet/get` takes (the session says it, and a bigger request is
    /// refused). Set it before a client connects.
    pub fn set_mail_get_max(&self, max: usize) {
        self.shared.mail().get_max = Some(max);
    }

    /// Takes a keyword off a message, as another client would.
    pub fn remove_keyword(&self, id: &str, keyword: &str) {
        self.edit(id, |e| {
            e.keywords.remove(keyword);
        });
    }

    /// The message has List-Unsubscribe and List-Unsubscribe-Post headers, as raw text (`None`:
    /// no such header). `Email/get` gives them as the server does: the first as a list of
    /// addresses only, the second as text.
    pub fn set_unsubscribe_headers(&self, id: &str, list_unsubscribe: Option<&str>, post: Option<&str>) {
        let value = (list_unsubscribe.map(str::to_string), post.map(str::to_string));
        self.shared.mail().unsubscribe.insert(id.to_string(), value);
    }

    /// The whole header block of the message as `Email/get` gives it for `headers` (name and raw value, top first).
    pub fn set_raw_headers(&self, id: &str, headers: &[(&str, &str)]) {
        let list = headers.iter().map(|(n, v)| (n.to_string(), v.to_string())).collect();
        self.shared.mail().raw_headers.insert(id.to_string(), list);
    }

    /// The server records something another person did: `kind` is `event` (a `CalendarEventNotification`) or
    /// `share` (a `ShareNotification`); `record` is the object as the server gives it, with its `id` and `created`.
    pub fn add_notice(&self, kind: &str, record: Value) {
        let id = record["id"].as_str().expect("a notice has an id").to_string();
        let mut calendar = self.shared.calendar.lock().unwrap();
        match kind {
            "event" => calendar.event_notices.insert(id, record),
            _ => calendar.share_notices.insert(id, record),
        };
    }

    /// The ids of the notices the server still holds: `(events, shares)`.
    pub fn notice_ids(&self) -> (Vec<String>, Vec<String>) {
        let calendar = self.shared.calendar.lock().unwrap();
        (calendar.event_notices.keys().cloned().collect(), calendar.share_notices.keys().cloned().collect())
    }

    /// With false the session still names the away message but the account does not (a user without the
    /// permission to use it).
    pub fn set_vacation_for_account(&self, allowed: bool) {
        self.shared.account.lock().unwrap().vacation_denied = !allowed;
    }

    /// With false the server has no away message (the session names no capability).
    pub fn set_vacation_enabled(&self, enabled: bool) {
        self.shared.account.lock().unwrap().vacation_enabled = enabled;
    }

    /// With false the server has no quotas (the session names no capability).
    pub fn set_quota_enabled(&self, enabled: bool) {
        self.shared.account.lock().unwrap().quota_enabled = enabled;
    }

    /// The storage quota: bytes used and the limit.
    pub fn set_quota(&self, used: u64, limit: Option<u64>) {
        self.shared.account.lock().unwrap().quota = (used, limit);
    }

    /// Replaces the identities: `(id, name, email, signature)`.
    pub fn set_identities(&self, identities: &[(&str, &str, &str, &str)]) {
        self.shared.account.lock().unwrap().identities = identities
            .iter()
            .map(|(id, name, email, signature)| account::IdentityRec::simple(id, name, email, signature))
            .collect();
    }

    /// The identities as the server holds them, with everything the user never sees.
    pub fn identity_records(&self) -> Vec<IdentityView> {
        let account = self.shared.account.lock().unwrap();
        account
            .identities
            .iter()
            .map(|i| IdentityView {
                id: i.id.clone(),
                name: i.name.clone(),
                email: i.email.clone(),
                signature: i.signature.clone(),
                reply_to: i.reply_to.clone(),
                html_signature: i.html_signature.clone(),
            })
            .collect()
    }

    /// Sets what the server holds for one identity: the Reply-To (with names) and the HTML
    /// signature, which the core never sets.
    pub fn set_identity_extras(&self, id: &str, reply_to: &[(&str, &str)], html_signature: &str) {
        let mut account = self.shared.account.lock().unwrap();
        let rec = account.identities.iter_mut().find(|i| i.id == id).expect("a known identity");
        rec.reply_to = reply_to.iter().map(|(n, e)| (n.to_string(), e.to_string())).collect();
        rec.html_signature = html_signature.to_string();
    }

    /// What the server lets be deleted: `false` makes `mayDelete` false for the identity.
    pub fn set_identity_may_delete(&self, id: &str, may_delete: bool) {
        let mut account = self.shared.account.lock().unwrap();
        account.identities.iter_mut().find(|i| i.id == id).expect("a known identity").may_delete = may_delete;
    }

    /// The `Identity/set` requests the server received, as sent.
    pub fn identity_requests(&self) -> Vec<serde_json::Value> {
        self.shared.account.lock().unwrap().identity_requests.clone()
    }

    // ---- inspection ------------------------------------------------------------------

    /// Requests received (also those answered 503), by path such as "/jmap" or "/token", or
    /// by JMAP method name such as "Email/changes" (counted when the call was executed).
    pub fn request_count(&self, path_or_method: &str) -> usize {
        self.shared.counts.lock().unwrap().get(path_or_method).copied().unwrap_or(0)
    }

    pub fn reset_request_counts(&self) {
        self.shared.counts.lock().unwrap().clear();
    }

    /// Requests to /token, successful or not.
    pub fn token_requests(&self) -> usize {
        self.request_count("/token")
    }

    pub fn open_event_streams(&self) -> usize {
        self.shared.open_streams.load(Ordering::SeqCst)
    }

    /// Waits until exactly `n` streams are open (panics after 5 s).
    pub async fn wait_for_event_streams(&self, n: usize) {
        for _ in 0..500 {
            if self.open_event_streams() == n {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("expected {n} open event streams, have {}", self.open_event_streams());
    }

    pub fn exists(&self, id: &str) -> bool {
        self.shared.mail().emails.contains_key(id)
    }

    pub fn is_read(&self, id: &str) -> bool {
        self.shared.mail().emails.get(id).unwrap_or_else(|| panic!("no message '{id}'")).keywords.contains("$seen")
    }

    pub fn keywords_of(&self, id: &str) -> Vec<String> {
        self.shared
            .mail()
            .emails
            .get(id)
            .unwrap_or_else(|| panic!("no message '{id}'"))
            .keywords
            .iter()
            .cloned()
            .collect()
    }

    /// Mailbox ids the message is in, sorted.
    pub fn mailboxes_of(&self, id: &str) -> Vec<String> {
        self.shared
            .mail()
            .emails
            .get(id)
            .unwrap_or_else(|| panic!("no message '{id}'"))
            .mailbox_ids
            .iter()
            .cloned()
            .collect()
    }

    /// Roles of the mailboxes the message is in, sorted.
    pub fn roles_of(&self, id: &str) -> Vec<String> {
        let mail = self.shared.mail();
        let e = mail.emails.get(id).unwrap_or_else(|| panic!("no message '{id}'"));
        let mut roles: Vec<String> = mail
            .mailboxes
            .iter()
            .filter(|m| e.mailbox_ids.contains(&m.id))
            .filter_map(|m| m.role.map(str::to_string))
            .collect();
        roles.sort();
        roles
    }

    /// Ids of all messages, oldest arrival first.
    pub fn all_message_ids(&self) -> Vec<String> {
        let mail = self.shared.mail();
        let mut all: Vec<_> = mail.emails.values().collect();
        all.sort_by_key(|e| e.seq);
        all.into_iter().map(|e| e.id.clone()).collect()
    }

    /// What the server holds of a message.
    pub fn view(&self, id: &str) -> MailView {
        self.shared.mail().view(id).unwrap_or_else(|| panic!("no message '{id}'"))
    }

    /// Ids of the messages in the mailbox with this role, oldest arrival first.
    pub fn ids_in(&self, role: &str) -> Vec<String> {
        let mail = self.shared.mail();
        let mailbox = mail.mailbox_id_by_role(role).unwrap_or_else(|| panic!("no mailbox with role '{role}'"));
        let mut inside: Vec<_> = mail.emails.values().filter(|e| e.mailbox_ids.contains(&mailbox)).collect();
        inside.sort_by_key(|e| e.seq);
        inside.into_iter().map(|e| e.id.clone()).collect()
    }

    /// The messages the server has sent (that have left), oldest first. Held ones are in
    /// [`MockServer::held`], cancelled ones in [`MockServer::cancelled`].
    pub fn submissions(&self) -> Vec<Submission> {
        let now = state::now_ms();
        self.shared.mail().submissions.iter().filter(|s| s.has_left(now)).cloned().collect()
    }

    /// The messages the server holds back and will send at their time (also one whose
    /// submission was destroyed: that does not stop it).
    pub fn held(&self) -> Vec<Submission> {
        let now = state::now_ms();
        self.shared.mail().submissions.iter().filter(|s| s.undo_status(now) == "pending").cloned().collect()
    }

    /// The submissions that were cancelled: they never leave.
    pub fn cancelled(&self) -> Vec<Submission> {
        self.shared.mail().submissions.iter().filter(|s| s.cancelled).cloned().collect()
    }

    /// The time passes for everything held back: it is all released now.
    pub fn release_held(&self) {
        let now = state::now_ms();
        for s in self.shared.mail().submissions.iter_mut().filter(|s| s.undo_status(now) == "pending") {
            s.release_at_ms = now;
        }
    }

    pub fn email_state(&self) -> String {
        self.shared.mail().email_state()
    }

    pub fn mailbox_state(&self) -> String {
        self.shared.mail().mailbox_state()
    }
}

// ---- HTTP -----------------------------------------------------------------------------

/// Counts every request and answers 503 while the server is "down".
async fn gate(State(s): State<Arc<Shared>>, req: Request, next: Next) -> Response {
    s.count(req.uri().path());
    if s.down.load(Ordering::SeqCst) {
        return (StatusCode::SERVICE_UNAVAILABLE, "the mock server is down").into_response();
    }
    next.run(req).await
}

fn json_response(status: StatusCode, v: Value) -> Response {
    (status, [(header::CONTENT_TYPE, "application/json"), (header::CACHE_CONTROL, "no-store")], v.to_string())
        .into_response()
}

fn oauth_error(status: StatusCode, error: &str, description: &str) -> Response {
    json_response(status, json!({ "error": error, "error_description": description }))
}

/// JMAP request-level errors use problem+json with exactly this content type; jmap-client
/// compares it byte for byte.
fn problem(status: StatusCode, kind: &str, detail: &str) -> Response {
    (
        status,
        [(header::CONTENT_TYPE, "application/problem+json")],
        json!({ "type": format!("urn:ietf:params:jmap:error:{kind}"), "status": status.as_u16(), "detail": detail })
            .to_string(),
    )
        .into_response()
}

fn form(bytes: &[u8]) -> HashMap<String, String> {
    url::form_urlencoded::parse(bytes).into_owned().collect()
}

fn unauthorized() -> Response {
    (StatusCode::UNAUTHORIZED, [(header::WWW_AUTHENTICATE, "Bearer")], "invalid or expired access token")
        .into_response()
}

#[allow(clippy::result_large_err)] // a test helper: the response is returned as it is
fn check_bearer(s: &Shared, headers: &HeaderMap) -> Result<(), Response> {
    let token = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .unwrap_or("");
    if s.oauth.lock().unwrap().access_valid(token) || enterprise::key_accepted(s, token) {
        Ok(())
    } else {
        Err(unauthorized())
    }
}

async fn oauth_metadata(State(s): State<Arc<Shared>>) -> Response {
    if s.manage.lock().unwrap().metadata_down {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    let b = &s.base;
    let mut scopes =
        vec!["openid", "offline_access", "urn:ietf:params:oauth:scope:mail", "urn:ietf:params:oauth:scope:calendars"];
    if s.manage.lock().unwrap().offered {
        scopes.extend([SETTINGS_SCOPE, SECURITY_SCOPE]);
    }
    json_response(
        StatusCode::OK,
        json!({
            "issuer": b,
            "authorization_endpoint": format!("{b}/authorize"),
            "token_endpoint": format!("{b}/token"),
            "registration_endpoint": format!("{b}/register"),
            "revocation_endpoint": format!("{b}/revoke"),
            "response_types_supported": ["code"],
            "grant_types_supported": ["authorization_code", "refresh_token"],
            "code_challenge_methods_supported": ["S256"],
            "token_endpoint_auth_methods_supported": ["none"],
            "scopes_supported": scopes,
        }),
    )
}

async fn register(State(s): State<Arc<Shared>>, body: Bytes) -> Response {
    let Ok(v) = serde_json::from_slice::<Value>(&body) else {
        return oauth_error(StatusCode::BAD_REQUEST, "invalid_client_metadata", "body is not JSON");
    };
    let uris: Vec<String> = v["redirect_uris"]
        .as_array()
        .map(|a| a.iter().filter_map(|u| u.as_str().map(str::to_string)).collect())
        .unwrap_or_default();
    if uris.is_empty() {
        return oauth_error(StatusCode::BAD_REQUEST, "invalid_redirect_uri", "redirect_uris is required");
    }
    let client_id = s.oauth.lock().unwrap().register(uris.clone());
    json_response(
        StatusCode::CREATED,
        json!({
            "client_id": client_id,
            "client_id_issued_at": state::now_secs(),
            "client_name": v["client_name"],
            "redirect_uris": uris,
            "grant_types": ["authorization_code", "refresh_token"],
            "response_types": ["code"],
            "token_endpoint_auth_method": "none",
        }),
    )
}

/// Stands in for the browser step: no login page, it approves at once.
async fn authorize_http(State(s): State<Arc<Shared>>, axum::extract::RawQuery(q): axum::extract::RawQuery) -> Response {
    let params = form(q.unwrap_or_default().as_bytes());
    let result = s.oauth.lock().unwrap().authorize(&params);
    match result {
        Ok(location) => (StatusCode::FOUND, [(header::LOCATION, location)], "").into_response(),
        Err(why) => (StatusCode::BAD_REQUEST, why).into_response(),
    }
}

async fn token(State(s): State<Arc<Shared>>, body: Bytes) -> Response {
    let fields = form(&body);
    let result = s.oauth.lock().unwrap().token(&fields);
    let mut scope =
        "openid offline_access urn:ietf:params:oauth:scope:mail urn:ietf:params:oauth:scope:calendars".to_string();
    {
        let mut manage = s.manage.lock().unwrap();
        if manage.granted && manage.offered {
            scope = format!("{scope} {SETTINGS_SCOPE} {SECURITY_SCOPE}");
        }
        if result.is_ok() && fields.get("grant_type").map(String::as_str) == Some("authorization_code") {
            manage.app_signed_in(fields.get("client_id").map(String::as_str).unwrap_or_default());
        }
    }
    match result {
        Ok(t) => json_response(
            StatusCode::OK,
            json!({
                "access_token": t.access_token,
                "token_type": "Bearer",
                "expires_in": t.expires_in,
                "refresh_token": t.refresh_token,
                "scope": scope,
                "username": USERNAME,
            }),
        ),
        Err((error, description)) => oauth_error(StatusCode::BAD_REQUEST, error, &description),
    }
}

async fn revoke(State(s): State<Arc<Shared>>, body: Bytes) -> Response {
    if let Some(t) = form(&body).get("token") {
        s.oauth.lock().unwrap().revoke(t);
    }
    StatusCode::OK.into_response()
}

/// The session, or (once file storage is enabled) a redirect to its path, as Stalwart does.
async fn well_known(State(s): State<Arc<Shared>>, headers: HeaderMap) -> Response {
    if !s.redirect_session.load(Ordering::SeqCst) {
        return session(State(s), headers).await;
    }
    Response::builder()
        .status(StatusCode::TEMPORARY_REDIRECT)
        .header(axum::http::header::LOCATION, "/jmap/session")
        .body(Body::empty())
        .unwrap()
}

/// `POST /api/sharelink/{action}`: the fork's public-link API.
async fn public_link_call(
    State(s): State<Arc<Shared>>,
    axum::extract::Path(action): axum::extract::Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if let Err(r) = check_bearer(&s, &headers) {
        return r;
    }
    let body: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    let file = body["fileId"].as_str().and_then(|id| s.files.lock().unwrap().own_file(id));
    let (status, answer) = s.public_links.lock().unwrap().call(&action, &body, file, state::now_secs() as u64);
    json_response(StatusCode::from_u16(status).unwrap(), answer)
}

/// `GET /api/account` for whoever asks: the Enterprise mock's key, an admin key of the admin mock, or the
/// signed-in user's own token (the management side of the user's account).
async fn account_any(State(s): State<Arc<Shared>>, headers: HeaderMap) -> Response {
    let token = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .unwrap_or("");
    if enterprise::key_accepted(&s, token) {
        return enterprise::account(State(s), headers).await;
    }
    if token.starts_with("API_") {
        return admin_mock::account_route(State(s), headers).await;
    }
    api_account(State(s), headers).await
}

/// What the account may do and the edition; a server that does not know the address says 404.
async fn api_account(State(s): State<Arc<Shared>>, headers: HeaderMap) -> Response {
    if let Err(r) = check_bearer(&s, &headers) {
        return r;
    }
    let (answer, status) = {
        let manage = s.manage.lock().unwrap();
        (manage.account(), manage.account_status)
    };
    if let Some(code) = status.and_then(|c| StatusCode::from_u16(c).ok()) {
        return code.into_response();
    }
    match answer {
        Some(v) => json_response(StatusCode::OK, v),
        None => json_response(
            StatusCode::NOT_FOUND,
            json!({ "type": "about:blank", "status": 404, "title": "Not Found", "detail": "The requested resource does not exist on this server." }),
        ),
    }
}

async fn session(State(s): State<Arc<Shared>>, headers: HeaderMap) -> Response {
    if let Some(r) = admin_mock::session(&s, &headers) {
        return r;
    }
    if let Err(r) = check_bearer(&s, &headers) {
        return r;
    }
    let b = &s.base;
    let mail_caps = json!({
        "maxMailboxesPerEmail": null, "maxMailboxDepth": 10, "maxSizeMailboxName": 255,
        "maxSizeAttachmentsPerEmail": 50_000_000, "emailQuerySortOptions": ["receivedAt", "sentAt", "subject"],
        "mayCreateTopLevelMailbox": true
    });
    let submission_caps = json!({ "maxDelayedSend": 0, "submissionExtensions": {} });
    // jmap-client wants every core field; the numbers are Stalwart-like.
    let core_caps = json!({
        "maxSizeUpload": 50_000_000, "maxConcurrentUpload": 4, "maxSizeRequest": 10_000_000,
        "maxConcurrentRequests": 4, "maxCallsInRequest": 16, "maxObjectsInGet": 500,
        "maxObjectsInSet": 500, "collationAlgorithms": ["i;ascii-casemap"]
    });
    let core = "urn:ietf:params:jmap:core";
    let mail = "urn:ietf:params:jmap:mail";
    let submission = "urn:ietf:params:jmap:submission";
    let calendars = "urn:ietf:params:jmap:calendars";
    let (contacts, quota, vacation) = {
        let account = s.account.lock().unwrap();
        (account.contacts_enabled, account.quota_enabled, account.vacation_enabled)
    };
    let upload_limit = s.upload_limit.load(Ordering::SeqCst);
    let mut capabilities = json!({
        core: core_caps, mail: {}, submission: {}, calendars: {}, "urn:ietf:params:jmap:principals": {},
    });
    // Stalwart states the longest span it expands among the calendar account capabilities.
    let calendar_caps = match s.calendar.lock().unwrap().max_span.clone() {
        Some(span) => json!({ "maxExpandedQueryDuration": span, "maxCalendarsPerEvent": 10 }),
        None => json!({}),
    };
    let mut account_capabilities = json!({ mail: mail_caps, submission: submission_caps, calendars: calendar_caps });
    let mut primary = json!({ mail: ACCOUNT_ID, submission: ACCOUNT_ID, calendars: ACCOUNT_ID });
    for (urn, on) in [
        ("urn:ietf:params:jmap:contacts", contacts),
        ("urn:ietf:params:jmap:quota", quota),
        ("urn:ietf:params:jmap:vacationresponse", vacation),
    ] {
        if on {
            capabilities[urn] = json!({});
            if !(urn.ends_with("vacationresponse") && s.account.lock().unwrap().vacation_denied) {
                account_capabilities[urn] = json!({});
            }
            primary[urn] = json!(ACCOUNT_ID);
        }
    }
    {
        let sieve = s.sieve.lock().unwrap();
        if sieve.enabled {
            let urn = "urn:ietf:params:jmap:sieve";
            capabilities[urn] = json!({ "implementation": "Stalwart v1.0.0" });
            account_capabilities[urn] = sieve.capability();
            primary[urn] = json!(ACCOUNT_ID);
        }
    }
    if let Some(key) = s.webpush.lock().unwrap().key.clone() {
        capabilities[pushsub::CAPABILITY] = json!({ "applicationServerKey": key });
        capabilities["urn:ietf:params:jmap:emailpush"] = json!({});
    }
    capabilities[core]["maxSizeUpload"] = json!(upload_limit);
    let mut accounts = json!({
        ACCOUNT_ID: {
            "name": USERNAME,
            "isPersonal": true,
            "isReadOnly": false,
            "accountCapabilities": account_capabilities,
        }
    });
    if let Some(max) = s.mail.lock().unwrap().get_max {
        capabilities[core]["maxObjectsInGet"] = json!(max);
    }
    {
        let files = s.files.lock().unwrap();
        if files.enabled {
            capabilities[FILES_URN] = json!({});
            capabilities[core]["maxObjectsInGet"] = json!(files.get_max);
            // Like the real server: the limits are in the account's capability.
            accounts[ACCOUNT_ID]["accountCapabilities"][FILES_URN] = json!({
                "maxFileNodeDepth": 64, "maxSizeFileNodeName": 255, "forbiddenNameChars": "/<>:\"\\|?*",
                "mayCreateTopLevelFileNode": files.own_may_top(), "caseInsensitiveNames": false,
            });
            primary[FILES_URN] = json!(ACCOUNT_ID);
            for (id, account) in files.session_accounts() {
                accounts[id] = account;
            }
        }
    }
    for (id, account) in s.sharing.lock().unwrap().session_accounts() {
        // An account that also shares files is one account: its capabilities add up.
        match accounts.get_mut(&id) {
            Some(known) => {
                for (urn, caps) in account["accountCapabilities"].as_object().into_iter().flatten() {
                    known["accountCapabilities"][urn] = caps.clone();
                }
            }
            None => accounts[&id] = account,
        }
    }
    json_response(
        StatusCode::OK,
        json!({
            "capabilities": capabilities,
            "accounts": accounts,
            "primaryAccounts": primary,
            "username": USERNAME,
            "apiUrl": format!("{b}/jmap"),
            "downloadUrl": format!("{b}/jmap/download/{{accountId}}/{{blobId}}/{{name}}?accept={{type}}"),
            "uploadUrl": format!("{b}/jmap/upload/{{accountId}}"),
            "eventSourceUrl": format!("{b}/eventsource?types={{types}}&closeafter={{closeafter}}&ping={{ping}}"),
            "state": state::SESSION_STATE,
        }),
    )
}

/// A blob (an attachment) by the URL the session names.
async fn download(
    State(s): State<Arc<Shared>>,
    headers: HeaderMap,
    axum::extract::Path((account, blob, _name)): axum::extract::Path<(String, String, String)>,
) -> Response {
    if let Err(r) = check_bearer(&s, &headers) {
        return r;
    }
    // A blob id does not name its account, and the server takes any account of the session.
    let found = {
        let mut files = s.files.lock().unwrap();
        files.downloads.push(account.clone());
        let known = account == ACCOUNT_ID || files.knows(&account);
        let from_files = files.blob(&blob);
        drop(files);
        if known {
            // A message of a shared account has its files in that account only.
            let shared = s.sharing.lock().unwrap().blob(&account, &blob);
            from_files.or(shared).or_else(|| s.sieve.lock().unwrap().blob(&blob)).or_else(|| s.mail().blob(&blob))
        } else {
            None
        }
    };
    let status = s.download_status.load(Ordering::SeqCst);
    if status != 0 {
        return StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR).into_response();
    }
    match found {
        Some((mime_type, bytes)) => {
            let pause = s.download_pause_ms.load(Ordering::SeqCst);
            if pause == 0 {
                return (StatusCode::OK, [(header::CONTENT_TYPE, mime_type)], bytes).into_response();
            }
            let length = bytes.len();
            let pieces: Vec<Bytes> = bytes.chunks(65_536).map(Bytes::copy_from_slice).collect();
            let stream = futures_util::stream::unfold(pieces.into_iter(), move |mut rest| async move {
                let piece = rest.next()?;
                tokio::time::sleep(Duration::from_millis(pause)).await;
                Some((Ok::<Bytes, Infallible>(piece), rest))
            });
            let mut response = Response::new(Body::from_stream(stream));
            response.headers_mut().insert(header::CONTENT_TYPE, mime_type.parse().unwrap());
            if !s.download_unsized.load(Ordering::SeqCst) {
                response.headers_mut().insert(header::CONTENT_LENGTH, length.to_string().parse().unwrap());
            }
            response
        }
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

/// The upload endpoint the session names: keeps the body as a blob.
async fn upload(
    State(s): State<Arc<Shared>>,
    headers: HeaderMap,
    axum::extract::Path(account): axum::extract::Path<String>,
    body: Bytes,
) -> Response {
    if let Err(r) = check_bearer(&s, &headers) {
        return r;
    }
    s.files.lock().unwrap().uploads.push((account.clone(), body.len()));
    if account != ACCOUNT_ID {
        // As the real server: only the user's own account takes an upload.
        return problem(
            StatusCode::BAD_REQUEST,
            "invalidParameters",
            "One or multiple parameters could not be parsed.",
        );
    }
    if let Some(retry_after) = s.files.lock().unwrap().upload_429.take() {
        return (
            StatusCode::TOO_MANY_REQUESTS,
            [(header::RETRY_AFTER, retry_after.to_string())],
            "You have exceeded the blob upload quota.",
        )
            .into_response();
    }
    if body.len() as u64 > s.upload_limit.load(Ordering::SeqCst) {
        return problem(StatusCode::PAYLOAD_TOO_LARGE, "limit", "the upload is larger than maxSizeUpload");
    }
    let mime_type =
        headers.get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or("application/octet-stream");
    let blob_id = s.mail().upload(mime_type, body.to_vec());
    json_response(
        StatusCode::CREATED,
        json!({ "accountId": ACCOUNT_ID, "blobId": blob_id, "type": mime_type, "size": body.len() }),
    )
}

async fn jmap(State(s): State<Arc<Shared>>, headers: HeaderMap, body: Bytes) -> Response {
    if let Some(r) = admin_mock::jmap(&s, &headers, &body) {
        return r;
    }
    if let Err(r) = check_bearer(&s, &headers) {
        return r;
    }
    let Ok(req) = serde_json::from_slice::<Value>(&body) else {
        return problem(StatusCode::BAD_REQUEST, "notJSON", "the body is not JSON");
    };
    let (Some(_), Some(calls)) = (req["using"].as_array(), req["methodCalls"].as_array()) else {
        return problem(StatusCode::BAD_REQUEST, "notRequest", "using and methodCalls are required");
    };

    if calls.iter().any(|c| c[0] == "EmailSubmission/query")
        && s.fail_submission_queries.try_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1)).is_ok()
    {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }
    let makes_message = |c: &Value| c[0] == "Email/set" && c[1]["create"].as_object().is_some_and(|m| !m.is_empty());
    if calls.iter().any(makes_message) {
        let delay = s.copy_delay_ms.load(Ordering::SeqCst);
        tokio::time::sleep(Duration::from_millis(delay)).await;
        if s.fail_copies.try_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1)).is_ok() {
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        }
    }
    let reads_delivery = |c: &Value| c[0] == "EmailSubmission/get" && c[1]["properties"] == json!(["deliveryStatus"]);
    if calls.iter().any(reads_delivery)
        && s.fail_delivery_reads.try_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1)).is_ok()
    {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }
    if calls.iter().any(|c| c[0].as_str().is_some_and(|n| n.starts_with("PushSubscription/"))) {
        let mut push = s.webpush.lock().unwrap();
        if push.fail_next > 0 {
            push.fail_next -= 1;
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        }
    }
    let asks_bodies =
        |c: &Value| c[0] == "Email/get" && (c[1]["fetchTextBodyValues"] == true || c[1]["fetchHTMLBodyValues"] == true);
    if calls.iter().any(asks_bodies) {
        let delay = s.bodies_delay_ms.load(Ordering::SeqCst);
        tokio::time::sleep(Duration::from_millis(delay)).await;
    }
    if calls.iter().any(|c| c[0] == "CalendarEvent/get") {
        let delay = s.calendar_delay_ms.load(Ordering::SeqCst);
        tokio::time::sleep(Duration::from_millis(delay)).await;
        if s.calendar_refused.load(Ordering::SeqCst) {
            return StatusCode::UNAUTHORIZED.into_response();
        }
    }
    let creates_submission =
        |c: &Value| c[0] == "EmailSubmission/set" && c[1]["create"].as_object().is_some_and(|m| !m.is_empty());
    if calls.iter().any(creates_submission) {
        let late = s.late_submission_ms.swap(0, Ordering::SeqCst);
        if late > 0 {
            let (shared, calls) = (s.clone(), calls.clone());
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_millis(late)).await;
                let mut responses: Vec<(String, Value, String)> = Vec::new();
                for call in &calls {
                    let (Some(name), Some(args), Some(id)) = (call[0].as_str(), call.get(1), call[2].as_str()) else {
                        continue;
                    };
                    shared.count(name);
                    if let Ok(list) = resolve_refs(args, &responses).and_then(|args| call_method(&shared, name, &args))
                    {
                        responses.extend(list.into_iter().map(|(n, v)| (n, v, id.to_string())));
                    }
                }
            });
            return StatusCode::GATEWAY_TIMEOUT.into_response();
        }
    }
    let mut responses: Vec<(String, Value, String)> = Vec::new();
    for call in calls {
        let (Some(name), Some(args), Some(call_id)) = (call[0].as_str(), call.get(1), call[2].as_str()) else {
            return problem(StatusCode::BAD_REQUEST, "notRequest", "a method call must be [name, arguments, id]");
        };
        s.count(name);
        let forbidden = name == "EmailSubmission/query" && s.forbid_submission_queries.load(Ordering::SeqCst);
        let result = if forbidden {
            Err(state::MethodError { kind: "forbidden", description: "the mock refuses the question".into() })
        } else {
            resolve_refs(args, &responses).and_then(|args| call_method(&s, name, &args))
        };
        match result {
            Ok(list) => responses.extend(list.into_iter().map(|(n, v)| (n, v, call_id.to_string()))),
            Err(e) => responses.push((
                "error".to_string(),
                json!({ "type": e.kind, "description": e.description }),
                call_id.to_string(),
            )),
        }
    }
    if calls.iter().any(|c| c[0] == "EmailSubmission/set") && s.lose_submission_answer.swap(false, Ordering::SeqCst) {
        // Carried out, but the client never hears of it.
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }
    json_response(
        StatusCode::OK,
        json!({
            "methodResponses": responses.into_iter().map(|(n, v, id)| json!([n, v, id])).collect::<Vec<_>>(),
            "sessionState": state::SESSION_STATE,
        }),
    )
}

/// Calendar methods are answered from the calendar, the account's own from the account,
/// everything else from the mail. A method may answer with more than one response.
fn call_method(s: &Shared, name: &str, args: &Value) -> Result<Vec<(String, Value)>, state::MethodError> {
    if args["accountId"].as_str().is_none_or(|a| a == ACCOUNT_ID) {
        if let Some(answer) = own_shares_method(s, name, args) {
            return answer;
        }
    }
    call_plain(s, name, args)
}

/// The share side of the user's own `Mailbox`, `Calendar`, `AddressBook` and `FileNode`
/// methods, and `Principal`: a get that asks for `shareWith` has it put in, a set that patches
/// it has that done. `None` for any other call.
fn own_shares_method(s: &Shared, name: &str, args: &Value) -> Option<Result<Vec<(String, Value)>, state::MethodError>> {
    let one = |value: Value| vec![(name.to_string(), value)];
    let (object, method) = name.split_once('/')?;
    if object == "Principal" {
        return Some(s.own_shares.lock().unwrap().principal(name, args).map(one));
    }
    if !matches!(object, "Mailbox" | "Calendar" | "AddressBook" | "FileNode") {
        return None;
    }
    if method == "get" {
        let mut wanted = args.clone();
        let asks = wanted["properties"].as_array().is_some_and(|p| p.iter().any(|p| p == "shareWith"));
        if !asks {
            return None;
        }
        if let Some(list) = wanted["properties"].as_array_mut() {
            list.retain(|p| p != "shareWith");
        }
        return Some(call_plain(s, name, &wanted).map(|mut answers| {
            let shares = s.own_shares.lock().unwrap();
            for (_, answer) in answers.iter_mut() {
                for item in answer["list"].as_array_mut().into_iter().flatten() {
                    if let Some(id) = item["id"].as_str().map(str::to_string) {
                        item["shareWith"] = shares.share_with(object, &id);
                    }
                }
            }
            answers
        }));
    }
    if method != "set" {
        return None;
    }
    let updates = args["update"].as_object()?;
    if !updates.values().any(|p| p.as_object().is_some_and(|p| p.keys().any(|k| k.starts_with("shareWith")))) {
        return None;
    }
    // Each patch is split: the keys about sharing here, the rest to the ordinary method.
    let (mut updated, mut not_updated) = (serde_json::Map::new(), serde_json::Map::new());
    let mut rest = serde_json::Map::new();
    for (id, patch) in updates {
        let Some(patch) = patch.as_object() else { continue };
        let (mine, other): (serde_json::Map<String, Value>, serde_json::Map<String, Value>) =
            patch.clone().into_iter().partition(|(k, _)| k.starts_with("shareWith"));
        let exists = call_plain(
            s,
            &format!("{object}/get"),
            &json!({ "accountId": ACCOUNT_ID, "ids": [id], "properties": ["id"] }),
        );
        let found =
            exists.ok().is_some_and(|a| a.iter().any(|(_, v)| v["list"].as_array().is_some_and(|l| !l.is_empty())));
        if !found {
            not_updated.insert(id.clone(), json!({ "type": "notFound" }));
            continue;
        }
        match s.own_shares.lock().unwrap().patch(object, id, &mine) {
            Ok(()) => {
                updated.insert(id.clone(), Value::Null);
            }
            Err(e) => {
                not_updated.insert(id.clone(), e);
            }
        }
        if !other.is_empty() {
            rest.insert(id.clone(), Value::Object(other));
        }
    }
    if !rest.is_empty() {
        let mut other = args.clone();
        other["update"] = Value::Object(rest);
        return Some(call_plain(s, name, &other));
    }
    Some(Ok(one(json!({
        "accountId": ACCOUNT_ID, "oldState": "s0", "newState": "s1", "updated": updated, "notUpdated": not_updated,
    }))))
}

fn call_plain(s: &Shared, name: &str, args: &Value) -> Result<Vec<(String, Value)>, state::MethodError> {
    let one = |value: Value| vec![(name.to_string(), value)];
    // A method that names another account is about what that account shares with the user.
    if !name.starts_with("FileNode/") {
        if let Some(account) = args["accountId"].as_str().filter(|a| *a != ACCOUNT_ID) {
            return s.sharing.lock().unwrap().call(account, name, args).map(one);
        }
    }
    match name {
        x if x.starts_with("x:") && enterprise::owns(x) => enterprise::call(s, x, args).map(one),
        x if x.starts_with("x:") => s.manage.lock().unwrap().call(x, args).map(one),
        "Calendar/get"
        | "ParticipantIdentity/get"
        | "CalendarEvent/get"
        | "CalendarEvent/query"
        | "CalendarEvent/changes"
        | "CalendarEvent/set"
        | "CalendarEventNotification/query"
        | "CalendarEventNotification/get"
        | "CalendarEventNotification/set"
        | "ShareNotification/query"
        | "ShareNotification/get"
        | "ShareNotification/set" => s.calendar.lock().unwrap().call(name, args).map(one),
        "SieveScript/get" | "SieveScript/set" | "SieveScript/validate" => {
            let mut sieve = s.sieve.lock().unwrap();
            let mut account = s.account.lock().unwrap();
            let uploaded = |id: &str| s.mail().blob(id).map(|(_, bytes)| bytes);
            sieve.call(name, args, &mut account, &uploaded).map(one)
        }
        "VacationResponse/set" => {
            // The away message is a script too: switching it on switches the active script off.
            let mut sieve = s.sieve.lock().unwrap();
            let mut account = s.account.lock().unwrap();
            let answer = account.call(name, args)?;
            sieve.vacation_changed(&account);
            Ok(one(answer))
        }
        "Identity/get"
        | "Identity/set"
        | "AddressBook/get"
        | "ContactCard/query"
        | "ContactCard/get"
        | "ContactCard/set"
        | "VacationResponse/get"
        | "Quota/get" => s.account.lock().unwrap().call(name, args).map(one),
        "FileNode/get" | "FileNode/query" | "FileNode/set" => {
            let mail_blob = |id: &str| s.mail().blob(id);
            s.files.lock().unwrap().call(name, args, &mail_blob).map(one)
        }
        "PushSubscription/get" | "PushSubscription/set" => s.webpush.lock().unwrap().call(name, args).map(one),
        "EmailSubmission/query" => s.mail().submission_query(args).map(one),
        "EmailSubmission/get" => s.mail().submission_get(args).map(one),
        "EmailSubmission/set" => {
            let identities: Vec<String> = s.account.lock().unwrap().identities.iter().map(|i| i.id.clone()).collect();
            let mut mail = s.mail();
            let (answer, follow) = mail.submission_set(args, &identities)?;
            mail.flush();
            Ok(std::iter::once((name.to_string(), answer))
                .chain(follow.map(|f| ("Email/set".to_string(), f)))
                .collect())
        }
        _ => s.mail().call(name, args).map(one),
    }
}

// ---- EventSource ------------------------------------------------------------------------

/// Counts an open stream for as long as it lives, wherever it ends.
struct StreamGuard(Arc<Shared>);

impl Drop for StreamGuard {
    fn drop(&mut self) {
        self.0.open_streams.fetch_sub(1, Ordering::SeqCst);
    }
}

struct StreamState {
    rx: broadcast::Receiver<StreamMsg>,
    _guard: StreamGuard,
    ping: Option<tokio::time::Interval>,
    types: Option<Vec<String>>,
    close_after_state: bool,
    first: bool,
    done: bool,
}

async fn eventsource(
    State(s): State<Arc<Shared>>,
    headers: HeaderMap,
    axum::extract::RawQuery(q): axum::extract::RawQuery,
) -> Response {
    if let Err(r) = check_bearer(&s, &headers) {
        return r;
    }
    let params = form(q.unwrap_or_default().as_bytes());
    let types = match params.get("types").map(String::as_str) {
        None | Some("") | Some("*") => None,
        Some(list) => Some(list.split(',').map(str::to_string).collect()),
    };
    let ping_secs: u64 = params.get("ping").and_then(|p| p.parse().ok()).unwrap_or(0);
    let ping = (ping_secs > 0).then(|| {
        let period = Duration::from_secs(ping_secs);
        tokio::time::interval_at(tokio::time::Instant::now() + period, period)
    });
    // Subscribe before answering, so nothing that happens after the response is missed.
    let rx = s.tx.subscribe();
    s.open_streams.fetch_add(1, Ordering::SeqCst);
    let st = StreamState {
        rx,
        _guard: StreamGuard(s.clone()),
        ping,
        types,
        close_after_state: params.get("closeafter").map(String::as_str) == Some("state"),
        first: true,
        done: false,
    };
    let stream = futures_util::stream::unfold(st, stream_step);
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "text/event-stream"), (header::CACHE_CONTROL, "no-cache")],
        Body::from_stream(stream),
    )
        .into_response()
}

async fn stream_step(mut st: StreamState) -> Option<(Result<Bytes, Infallible>, StreamState)> {
    if st.done {
        return None;
    }
    if st.first {
        st.first = false;
        // A comment line (no blank line after it, which jmap-client would read as an empty
        // event). It makes the response headers reach the client at once.
        return Some((Ok(Bytes::from_static(b": connected\n")), st));
    }
    loop {
        let tick = async {
            match st.ping.as_mut() {
                Some(i) => {
                    i.tick().await;
                }
                None => std::future::pending::<()>().await,
            }
        };
        tokio::select! {
            msg = st.rx.recv() => match msg {
                Ok(StreamMsg::State { id, changed }) => {
                    let changed = filter_types(changed, st.types.as_deref());
                    if changed.as_object().is_none_or(|accounts| accounts.is_empty()) {
                        continue;
                    }
                    let data = json!({ "@type": "StateChange", "changed": changed });
                    let frame = format!("event: state\nid: {id}\ndata: {data}\n\n");
                    st.done = st.close_after_state;
                    return Some((Ok(Bytes::from(frame)), st));
                }
                Ok(StreamMsg::CalendarAlert { data }) => {
                    if st.types.as_ref().is_some_and(|t| !t.iter().any(|t| t == "CalendarAlert")) {
                        continue;
                    }
                    // jmap-client tells this event from a state change by its name.
                    return Some((Ok(Bytes::from(format!("event: calendarAlert
data: {data}

"))), st));
                }
                Ok(StreamMsg::Drop) | Err(broadcast::error::RecvError::Closed) => return None,
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
            },
            _ = tick => {
                // A real ping event: a bare comment plus blank line would parse as an empty
                // state event in jmap-client.
                return Some((Ok(Bytes::from_static(b"event: ping\ndata: {\"interval\":0}\n\n")), st));
            }
        }
    }
}

/// Keeps only the requested data types; accounts left with none are dropped.
fn filter_types(changed: Value, types: Option<&[String]>) -> Value {
    let Some(types) = types else { return changed };
    let mut out = serde_json::Map::new();
    if let Value::Object(accounts) = changed {
        for (account, per_type) in accounts {
            let kept: serde_json::Map<String, Value> = per_type
                .as_object()
                .into_iter()
                .flatten()
                .filter(|(t, _)| types.contains(t))
                .map(|(t, v)| (t.clone(), v.clone()))
                .collect();
            if !kept.is_empty() {
                out.insert(account, Value::Object(kept));
            }
        }
    }
    Value::Object(out)
}
