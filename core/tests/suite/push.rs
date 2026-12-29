//! The push loop against the mock JMAP server: what the phone would be told, and when.
//! The scenarios mirror the M2 table in docs/history/m0-m8.md. Timings are shortened so each runs
//! in a second or two; waiting is always polling with a deadline, never a blind sleep.

use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use crate::support::MockServer;
use kweb_core::{
    actions, auth,
    model::{Account, Action, ConnectionStatus, Reminder},
    notify::{self, OnScreen, Plan},
    push::{self, Deps, Handle, Listener, Timing},
    secrets::MemorySecrets,
    store::Store,
};
use serde_json::json;

const DEADLINE: Duration = Duration::from_secs(5);

// ---- a listener that remembers everything ---------------------------------------------

#[derive(Debug, Clone)]
enum Ev {
    Status(ConnectionStatus),
    Plan(Plan),
    CacheChanged,
    Alert(Reminder),
}

#[derive(Default)]
struct Recorder {
    events: Mutex<Vec<Ev>>,
    /// Every notice the core handed over, in order.
    notices: Mutex<Vec<kweb_core::model::Notice>>,
    /// The host fails to handle the notices (the core offers them again).
    refuse_notices: std::sync::atomic::AtomicBool,
}

impl Listener for Recorder {
    fn calendar_changed(&self) {}
    fn notices(&self, notices: Vec<kweb_core::model::Notice>) -> bool {
        if self.refuse_notices.load(std::sync::atomic::Ordering::SeqCst) {
            return false;
        }
        self.notices.lock().unwrap().extend(notices);
        true
    }
    fn status(&self, status: ConnectionStatus) {
        self.events.lock().unwrap().push(Ev::Status(status));
    }
    fn notifications(&self, plan: Plan) {
        self.events.lock().unwrap().push(Ev::Plan(plan));
    }
    fn cache_changed(&self) {
        self.events.lock().unwrap().push(Ev::CacheChanged);
    }
    fn reminder(&self, reminder: Reminder) {
        self.events.lock().unwrap().push(Ev::Alert(reminder));
    }
}

impl Recorder {
    fn all(&self) -> Vec<Ev> {
        self.events.lock().unwrap().clone()
    }

    fn statuses(&self) -> Vec<ConnectionStatus> {
        self.all()
            .into_iter()
            .filter_map(|e| match e {
                Ev::Status(s) => Some(s),
                _ => None,
            })
            .collect()
    }

    fn plans(&self) -> Vec<Plan> {
        self.all()
            .into_iter()
            .filter_map(|e| match e {
                Ev::Plan(p) => Some(p),
                _ => None,
            })
            .collect()
    }

    /// Message ids posted so far, in order, with whether the post was silent.
    fn posted(&self) -> Vec<(String, bool)> {
        self.plans().into_iter().flat_map(|p| p.post).map(|n| (n.message_id, n.silent)).collect()
    }

    fn posted_ids(&self) -> Vec<String> {
        self.posted().into_iter().map(|(id, _)| id).collect()
    }

    fn cancelled_ids(&self) -> Vec<String> {
        self.plans().into_iter().flat_map(|p| p.cancel).map(|c| c.message_id).collect()
    }

    fn reminders(&self) -> Vec<Reminder> {
        self.all()
            .into_iter()
            .filter_map(|e| match e {
                Ev::Alert(r) => Some(r),
                _ => None,
            })
            .collect()
    }

    fn is_live(&self) -> bool {
        self.statuses().iter().any(|s| matches!(s, ConnectionStatus::Live { .. }))
    }
}

/// Polls until `cond` holds; fails with `what` after the deadline.
async fn eventually(what: &str, mut cond: impl FnMut() -> bool) {
    eventually_within(DEADLINE, what, &mut cond).await
}

async fn eventually_within(limit: Duration, what: &str, cond: &mut impl FnMut() -> bool) {
    let start = Instant::now();
    while !cond() {
        assert!(start.elapsed() < limit, "gave up waiting for: {what}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

// ---- the rig --------------------------------------------------------------------------

fn fast() -> Timing {
    Timing {
        first_backoff: Duration::from_millis(50),
        max_backoff: Duration::from_millis(400),
        // Long: only the silent-stream test wants a re-arm.
        rearm_after: Duration::from_secs(60),
        settle: Duration::from_millis(30),
        first_auth_retry: Duration::from_millis(50),
        max_auth_failures: 4,
    }
}

struct Rig {
    server: MockServer,
    rec: Arc<Recorder>,
    deps: Deps,
}

/// Signs in to a fresh mock server through the real OAuth flow. Mail delivered from now on is
/// "after sign-in"; the rule counts a mail as new when it arrived after `signed_in_at`.
async fn rig(timing: Timing) -> Rig {
    rig_with(timing, 3600).await
}

/// Like `rig`, with access tokens that live `lifetime_secs` seconds from the very first one.
async fn rig_with(timing: Timing, lifetime_secs: u64) -> Rig {
    let server = MockServer::start().await;
    server.set_access_token_lifetime(lifetime_secs);
    let redirect = "http://127.0.0.1:5555/callback";
    let pending = auth::begin_sign_in(&server.url(), redirect, None).await.expect("begin sign-in");
    let callback = server.authorize(&pending.authorize_url).expect("authorize");
    let signed_in =
        auth::complete_sign_in(pending, &callback, Arc::new(MemorySecrets::default())).await.expect("complete sign-in");
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
    let account = Account {
        id: server.account_id().to_string(),
        server_url: server.url(),
        username: server.username().to_string(),
        signed_in_at: now - 5,
    };
    let store = Arc::new(Store::open_in_memory().unwrap());
    store.save_account(&account).unwrap();
    let rec = Arc::new(Recorder::default());
    let deps = Deps { store, tokens: signed_in.tokens, account, listener: rec.clone(), timing };
    server.reset_request_counts();
    Rig { server, rec, deps }
}

impl Rig {
    /// Starts the loop and waits until the stream is armed.
    async fn start(&self) -> Handle {
        let handle = push::spawn(self.deps.clone());
        let rec = self.rec.clone();
        eventually("the loop to go live", move || rec.is_live()).await;
        self.server.wait_for_event_streams(1).await;
        handle
    }

    fn deliver(&self, subject: &str) -> String {
        self.server.deliver("Ada", "ada@example.org", subject, "preview text")
    }

    async fn wait_posted(&self, id: &str) {
        let rec = self.rec.clone();
        let id = id.to_string();
        eventually(&format!("a post for {id}"), move || rec.posted_ids().contains(&id)).await;
    }

    async fn wait_cancelled(&self, id: &str) {
        let rec = self.rec.clone();
        let id = id.to_string();
        eventually(&format!("a cancel for {id}"), move || rec.cancelled_ids().contains(&id)).await;
    }

    fn never_needed_sign_in(&self) {
        assert!(!self.rec.statuses().contains(&ConnectionStatus::SignInNeeded), "{:?}", self.rec.statuses());
    }
}

// ---- 1. mail arrives ------------------------------------------------------------------

#[tokio::test]
async fn new_mail_is_posted_and_the_status_goes_connecting_then_live() {
    let r = rig(fast()).await;
    let handle = r.start().await;
    let id = r.deliver("Lunch?");
    r.wait_posted(&id).await;

    let post = r.rec.plans().into_iter().flat_map(|p| p.post).find(|n| n.message_id == id).unwrap();
    assert_eq!(post.from, "Ada");
    assert_eq!(post.subject, "Lunch?");
    assert!(!post.silent, "genuinely new mail makes a sound");

    let statuses = r.rec.statuses();
    assert_eq!(statuses[0], ConnectionStatus::Connecting);
    assert!(matches!(statuses[1], ConnectionStatus::Live { .. }), "{statuses:?}");
    assert!(matches!(handle.status(), ConnectionStatus::Live { .. }));
    assert!(r.rec.all().iter().any(|e| matches!(e, Ev::CacheChanged)));
    handle.stop().await;
}

// ---- 2. read, archived or deleted elsewhere -------------------------------------------

#[tokio::test]
async fn mail_read_archived_or_deleted_elsewhere_is_cancelled() {
    let r = rig(fast()).await;
    let handle = r.start().await;
    let read = r.deliver("read elsewhere");
    let archived = r.deliver("archived elsewhere");
    let deleted = r.deliver("deleted elsewhere");
    let kept = r.deliver("stays unread");
    for id in [&read, &archived, &deleted, &kept] {
        r.wait_posted(id).await;
    }

    r.server.mark_read(&read);
    r.wait_cancelled(&read).await;
    r.server.move_to(&archived, "archive");
    r.wait_cancelled(&archived).await;
    r.server.destroy(&deleted);
    r.wait_cancelled(&deleted).await;

    assert!(!r.rec.cancelled_ids().contains(&kept));
    // A cancel is silent by nature; and nothing is posted twice.
    let mut posted = r.rec.posted_ids();
    posted.sort();
    posted.dedup();
    assert_eq!(posted.len(), 4);
    handle.stop().await;
}

// ---- 3. outage: three mails, one read elsewhere ---------------------------------------

#[tokio::test]
async fn after_an_outage_exactly_the_unread_mail_is_posted() {
    let r = rig(fast()).await;
    let handle = r.start().await;

    r.server.set_down(true);
    let first = r.deliver("first");
    let second = r.deliver("second, read on the desktop");
    let third = r.deliver("third");
    r.server.mark_read(&second);
    let rec = r.rec.clone();
    eventually("the loop to notice the outage", move || {
        rec.statuses().iter().any(|s| matches!(s, ConnectionStatus::Offline { .. }))
    })
    .await;
    assert!(r.rec.posted_ids().is_empty(), "nothing can have been posted while the server was down");

    r.server.set_down(false);
    r.wait_posted(&first).await;
    r.wait_posted(&third).await;
    // Let the catch-up settle, then check nothing else came: no post for the read mail and no
    // cancel for it (it was never shown).
    tokio::time::sleep(Duration::from_millis(300)).await;
    let mut posted = r.rec.posted_ids();
    posted.sort();
    let mut expected = vec![first, third];
    expected.sort();
    assert_eq!(posted, expected);
    assert!(r.rec.cancelled_ids().is_empty(), "{:?}", r.rec.cancelled_ids());
    assert!(matches!(handle.status(), ConnectionStatus::Live { .. }));
    handle.stop().await;
}

// ---- 4. the server drops the stream ---------------------------------------------------

#[tokio::test]
async fn a_dropped_stream_is_reopened_and_mail_from_the_gap_is_posted() {
    let r = rig(fast()).await;
    let handle = r.start().await;

    r.server.drop_event_streams();
    let id = r.deliver("sent while the stream was closed");
    r.wait_posted(&id).await;
    r.server.wait_for_event_streams(1).await;
    assert!(r.rec.statuses().iter().any(|s| matches!(s, ConnectionStatus::Offline { .. })));

    // And the new stream really works.
    let later = r.deliver("after the reconnect");
    r.wait_posted(&later).await;
    handle.stop().await;
}

// ---- 5. the stream dies silently ------------------------------------------------------

#[tokio::test]
async fn a_silent_stream_is_replaced_after_the_rearm_interval() {
    let r = rig(Timing { rearm_after: Duration::from_millis(700), ..fast() }).await;
    let handle = r.start().await;

    r.server.set_push_enabled(false);
    let id = r.deliver("no event for this one");
    r.wait_posted(&id).await;
    // The old stream was dropped when the new one took over.
    r.server.wait_for_event_streams(1).await;
    handle.stop().await;
}

// ---- 6. access tokens expire ----------------------------------------------------------

#[tokio::test]
async fn expired_access_tokens_are_renewed_without_missing_mail() {
    let r = rig(fast()).await;
    let handle = r.start().await;

    r.server.expire_access_tokens();
    let first = r.deliver("arrives with a dead token");
    r.wait_posted(&first).await;
    assert!(r.server.token_requests() >= 1, "the token must have been renewed");

    let rec = r.rec.clone();
    eventually("the loop to be live again", move || {
        matches!(rec.statuses().last(), Some(ConnectionStatus::Live { .. }))
    })
    .await;
    let second = r.deliver("arrives after the renewal");
    r.wait_posted(&second).await;
    r.never_needed_sign_in();
    handle.stop().await;
}

#[tokio::test]
async fn a_token_past_its_renew_time_is_renewed_and_the_stream_swapped() {
    // The shortest lifetime the core accepts is 30 s, renewed after 15 s: the one slow test.
    let r = rig_with(fast(), 30).await;
    let handle = r.start().await;

    let server = &r.server;
    eventually_within(Duration::from_secs(25), "the token to be renewed", &mut || server.token_requests() >= 1).await;
    server.wait_for_event_streams(1).await;
    let id = r.deliver("after the proactive renewal");
    r.wait_posted(&id).await;
    r.never_needed_sign_in();
    assert!(
        !r.rec.statuses().iter().any(|s| matches!(s, ConnectionStatus::Offline { .. })),
        "a planned renewal is not an outage: {:?}",
        r.rec.statuses()
    );
    handle.stop().await;
}

// ---- 7. the grant is revoked ----------------------------------------------------------

#[tokio::test]
async fn a_revoked_grant_ends_in_sign_in_needed_without_spinning() {
    let r = rig(fast()).await;
    let handle = r.start().await;

    r.server.revoke_grant();
    r.server.expire_access_tokens();
    r.deliver("never seen");
    let rec = r.rec.clone();
    eventually("SignInNeeded", move || rec.statuses().last() == Some(&ConnectionStatus::SignInNeeded)).await;
    assert_eq!(handle.status(), ConnectionStatus::SignInNeeded);

    // Several back-off periods later it is still waiting, not asking again and again.
    let before = r.server.token_requests();
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert_eq!(r.server.token_requests(), before);
    assert!(before <= 3, "{before} token requests");
    assert!(r.rec.posted_ids().is_empty());

    // A poke asks once more (the user may have signed in again) and gives up again.
    handle.poke();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(handle.status(), ConnectionStatus::SignInNeeded);
    assert!(r.server.token_requests() <= before + 1);
    handle.stop().await;
}

// ---- notices of the server -------------------------------------------------------------

fn event_notice(id: &str, kind: &str, title: &str, at: i64) -> serde_json::Value {
    json!({
        "id": id, "created": kweb_core::jmap::format_utc(at), "type": kind, "calendarEventId": "e",
        "changedBy": { "name": "Ann Lee", "email": "ann@x.org", "principalId": "other" },
        "event": { "start": "2026-11-26T10:00:00", "title": title, "timeZone": "Europe/Istanbul" },
    })
}

fn share_notice(id: &str, old: bool, new: bool, at: i64) -> serde_json::Value {
    json!({
        "id": id, "created": kweb_core::jmap::format_utc(at), "objectType": "Calendar", "objectAccountId": "someone",
        "oldRights": { "mayReadItems": old }, "newRights": { "mayReadItems": new },
        "changedBy": { "principalId": "other", "name": "Ann Lee", "email": "ann@x.org" },
    })
}

fn now_secs() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64
}

#[tokio::test]
async fn a_notice_is_shown_once_and_stays_on_the_server_and_an_old_one_is_left_alone() {
    let r = rig(fast()).await;
    let now = now_secs();
    // The first look sets the baseline (a few minutes back): this one is older and stays on the server, unshown.
    r.server.add_notice("event", event_notice("old", "created", "Last month", now - 40 * 86_400));
    push::check_once(&r.deps, OnScreen::Unknown).await.unwrap();
    assert!(r.rec.notices.lock().unwrap().is_empty());

    r.server.add_notice("event", event_notice("n1", "created", "Lunch", now));
    r.server.add_notice("share", share_notice("s1", false, true, now));
    push::check_once(&r.deps, OnScreen::Unknown).await.unwrap();
    let shown = r.rec.notices.lock().unwrap().clone();
    assert_eq!(shown.iter().map(|n| n.id.as_str()).collect::<Vec<_>>(), ["ce:n1", "sh:s1"]);
    assert_eq!(shown[0].title, "Lunch");
    assert_eq!(
        (shown[0].local_start.as_deref(), shown[0].time_zone.as_deref()),
        (Some("2026-11-26T10:00:00"), Some("Europe/Istanbul"))
    );
    // Shown, but left on the server for the account's other clients (a tablet, the cli).
    assert_eq!(r.server.notice_ids(), (vec!["n1".to_string(), "old".to_string()], vec!["s1".to_string()]));

    // Nothing new, nothing again.
    push::check_once(&r.deps, OnScreen::Unknown).await.unwrap();
    assert_eq!(r.rec.notices.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn a_notice_this_device_showed_is_destroyed_only_once_it_is_a_week_old() {
    let r = rig(fast()).await;
    let now = now_secs();
    push::check_once(&r.deps, OnScreen::Unknown).await.unwrap();
    let week = kweb_core::notices::CLEANUP_AFTER_SECS;
    // Shown by this device a week ago (its id is in the device's list), one it never showed, and a new one.
    r.server.add_notice("event", event_notice("shown", "created", "Lunch", now - week - 60));
    r.server.add_notice("event", event_notice("unseen", "created", "Dinner", now - week - 60));
    r.server.add_notice("event", event_notice("n1", "created", "Tea", now));
    r.deps.store.kv_set(&r.deps.account.id, "notices_seen", r#"["ce:shown"]"#).unwrap();
    push::check_once(&r.deps, OnScreen::Unknown).await.unwrap();
    assert_eq!(r.rec.notices.lock().unwrap().iter().map(|n| n.id.as_str()).collect::<Vec<_>>(), ["ce:n1"]);
    assert_eq!(r.server.notice_ids().0, ["n1", "unseen"]);
}

#[tokio::test]
async fn notices_the_host_could_not_handle_are_offered_again_and_a_switched_off_account_reads_none() {
    let r = rig(fast()).await;
    let now = now_secs();
    push::check_once(&r.deps, OnScreen::Unknown).await.unwrap();
    r.server.add_notice("event", event_notice("n1", "updated", "Moved", now));
    r.rec.refuse_notices.store(true, std::sync::atomic::Ordering::SeqCst);
    push::check_once(&r.deps, OnScreen::Unknown).await.unwrap();
    assert!(r.rec.notices.lock().unwrap().is_empty());
    assert_eq!(r.server.notice_ids().0, ["n1"]);
    r.rec.refuse_notices.store(false, std::sync::atomic::Ordering::SeqCst);
    push::check_once(&r.deps, OnScreen::Unknown).await.unwrap();
    assert_eq!(r.rec.notices.lock().unwrap().len(), 1);
    assert_eq!(r.server.notice_ids().0, ["n1"]);

    // Switched off for the account: nothing is read, shown or destroyed.
    kweb_core::notices::set_enabled(&r.deps.store, &r.deps.account.id, false, now).unwrap();
    r.server.add_notice("event", event_notice("n2", "destroyed", "Cancelled", now));
    r.server.reset_request_counts();
    push::check_once(&r.deps, OnScreen::Unknown).await.unwrap();
    assert_eq!(r.rec.notices.lock().unwrap().len(), 1);
    assert_eq!(r.server.request_count("CalendarEventNotification/query"), 0);
    assert_eq!(r.server.notice_ids().0, ["n1", "n2"]);

    // Switched on again an hour later: what the server made while they were off is not shown.
    kweb_core::notices::set_enabled(&r.deps.store, &r.deps.account.id, true, now + 3_600).unwrap();
    push::check_once(&r.deps, OnScreen::Unknown).await.unwrap();
    assert_eq!(r.rec.notices.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn the_live_connection_shows_a_notice_when_the_server_pushes_its_type_and_without_a_mail_pass() {
    let r = rig(fast()).await;
    let handle = r.start().await;
    let rec = r.rec.clone();
    // The loop's first look found nothing; a notice made now comes with a push of its own type.
    r.server.add_notice("event", event_notice("n1", "created", "Lunch", now_secs()));
    r.server.push_notice_state();
    eventually("the notice", move || !rec.notices.lock().unwrap().is_empty()).await;
    assert_eq!(r.rec.notices.lock().unwrap()[0].id, "ce:n1");
    assert_eq!(r.server.notice_ids().0, ["n1"]);
    // No mail changed: no notification plan.
    assert!(r.rec.plans().is_empty());
    handle.stop().await;
}

// ---- 8. check_once --------------------------------------------------------------------

#[tokio::test]
async fn check_once_after_a_cleared_shade_posts_silently() {
    let r = rig(fast()).await;
    // A first pass with nothing new brings the account's addresses into the cache, so the mail below is
    // routed to its address's channel at once and not moved there by a later pass.
    push::check_once(&r.deps, OnScreen::Unknown).await.unwrap();
    let a = r.deliver("one");
    let b = r.deliver("two");

    let first = push::check_once(&r.deps, OnScreen::Unknown).await.unwrap();
    let mut ids: Vec<_> = first.post.iter().map(|n| n.message_id.clone()).collect();
    ids.sort();
    let mut expected = vec![a.clone(), b.clone()];
    expected.sort();
    assert_eq!(ids, expected);
    assert!(first.post.iter().all(|n| !n.silent));

    // Nothing changed: an empty plan, and the listener is not bothered with it.
    let again = push::check_once(&r.deps, OnScreen::Unknown).await.unwrap();
    assert!(again.is_empty());
    assert_eq!(r.rec.plans().len(), 1);

    // The phone restarted and lost its notifications: they come back, quietly.
    let cleared = push::check_once(&r.deps, OnScreen::Cleared).await.unwrap();
    assert_eq!(cleared.post.len(), 2);
    assert!(cleared.post.iter().all(|n| n.silent));
    assert!(cleared.cancel.is_empty());
    assert_eq!(r.rec.plans().len(), 2);

    // Only one of them is really there: only the other is put back.
    let one_there = [notify::android_id(&a)];
    let partial = push::check_once(&r.deps, OnScreen::Ids(&one_there)).await.unwrap();
    assert_eq!(partial.post.len(), 1);
    assert_eq!(partial.post[0].message_id, b);
}

#[tokio::test]
async fn check_once_renews_an_expired_token_once() {
    let r = rig(fast()).await;
    let id = r.deliver("hello");
    r.server.expire_access_tokens();
    let plan = push::check_once(&r.deps, OnScreen::Unknown).await.unwrap();
    assert_eq!(plan.post.len(), 1);
    assert_eq!(plan.post[0].message_id, id);
}

// ---- 9. poke after an action ----------------------------------------------------------

#[tokio::test]
async fn poke_sends_a_queued_mark_read_and_cancels_the_notification() {
    let r = rig(fast()).await;
    let handle = r.start().await;
    let id = r.deliver("read me on the phone");
    r.wait_posted(&id).await;

    actions::submit(&r.deps.store, &r.deps.account.id, &Action::MarkRead { message_id: id.clone() }).unwrap();
    assert!(!r.server.is_read(&id), "queued only: no pass has run yet");

    handle.poke();
    r.wait_cancelled(&id).await;
    assert!(r.server.is_read(&id));
    handle.stop().await;
}

// ---- 10. stop, and a server that forgets its changes ----------------------------------

#[tokio::test]
async fn stop_ends_the_loop_and_dropping_the_handle_does_too() {
    let r = rig(fast()).await;
    let handle = r.start().await;
    handle.stop().await;
    r.server.wait_for_event_streams(0).await;
    let id = r.deliver("nobody is listening");
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!r.rec.posted_ids().contains(&id));

    let r = rig(fast()).await;
    let handle = r.start().await;
    drop(handle);
    r.server.wait_for_event_streams(0).await;
}

#[tokio::test]
async fn cannot_calculate_changes_mid_session_still_ends_in_the_right_notifications() {
    let r = rig(fast()).await;
    let handle = r.start().await;
    let old = r.deliver("shown before");
    r.wait_posted(&old).await;

    r.server.forget_changes_before_now();
    r.server.mark_read(&old);
    let new = r.deliver("arrives after the server forgot");
    r.wait_posted(&new).await;
    r.wait_cancelled(&old).await;
    assert!(matches!(handle.status(), ConnectionStatus::Live { .. }));
    handle.stop().await;
}

/// The 15-minute check can fire while the live connection is in the middle of a pass. Both
/// work on one cache, so they must take turns: one of them announces the mail, not both.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn passes_that_overlap_announce_a_mail_once() {
    let r = rig(fast()).await;
    push::check_once(&r.deps, OnScreen::Unknown).await.unwrap();
    let id = r.deliver("only once");

    let checks = (0..8).map(|_| {
        let deps = r.deps.clone();
        tokio::spawn(async move { push::check_once(&deps, OnScreen::Unknown).await.unwrap() })
    });
    let mut posted = Vec::new();
    for check in checks.collect::<Vec<_>>() {
        posted.extend(check.await.unwrap().post.into_iter().map(|n| n.message_id));
    }
    assert_eq!(posted, [id]);
    assert_eq!(r.rec.plans().len(), 1);
}

// ---- calendar and task reminders --------------------------------------------------------

impl Rig {
    async fn wait_reminders(&self, n: usize) -> Vec<Reminder> {
        let rec = self.rec.clone();
        eventually(&format!("{n} reminders"), move || rec.reminders().len() >= n).await;
        self.rec.reminders()
    }
}

#[tokio::test]
async fn an_alert_arrives_with_title_start_zone_and_location() {
    let r = rig(fast()).await;
    let handle = r.start().await;
    let id = r.server.add_event(json!({
        "title": "Dentist", "start": "2026-11-12T10:00:00", "timeZone": "Europe/Istanbul",
        "locations": {"l1": {"name": "Clinic on Main St"}}
    }));
    r.server.fire_alert(&id, "al1", None);

    let got = r.wait_reminders(1).await;
    assert_eq!(
        got,
        [Reminder {
            event_id: id,
            alert_id: "al1".into(),
            recurrence_id: None,
            is_task: false,
            title: "Dentist".into(),
            location: "Clinic on Main St".into(),
            local_start: Some("2026-11-12T10:00:00".into()),
            time_zone: Some("Europe/Istanbul".into()),
            all_day: false,
        }]
    );
    // An alert is not a mail change: no pass ran, so nothing was announced.
    assert!(r.rec.plans().is_empty());
    handle.stop().await;
}

#[tokio::test]
async fn an_alert_picks_the_occurrence_and_a_task_its_due_time() {
    let r = rig(fast()).await;
    let handle = r.start().await;
    let weekly = r.server.add_event(json!({
        "title": "Weekly", "start": "2026-11-04T10:00:00", "timeZone": "Europe/Istanbul",
        "recurrenceOverrides": {"2026-11-11T10:00:00": {"start": "2026-11-11T11:15:00"}}
    }));
    let task = r.server.add_event(json!({"@type": "Task", "title": "Tax", "due": "2026-11-20T17:00:00"}));
    r.server.fire_alert(&weekly, "a", Some("2026-11-11T10:00:00"));
    r.server.fire_alert(&task, "b", None);

    let mut got = r.wait_reminders(2).await;
    got.sort_by(|a, b| a.alert_id.cmp(&b.alert_id));
    assert_eq!(got[0].recurrence_id.as_deref(), Some("2026-11-11T10:00:00"));
    assert_eq!(got[1].recurrence_id, None);
    assert_eq!(got[0].local_start.as_deref(), Some("2026-11-11T11:15:00"));
    assert_eq!(got[0].time_zone.as_deref(), Some("Europe/Istanbul"));
    assert!(got[1].is_task);
    assert_eq!((got[1].local_start.as_deref(), got[1].time_zone.as_deref()), (Some("2026-11-20T17:00:00"), None));
    handle.stop().await;
}

#[tokio::test]
async fn an_alert_for_a_missing_event_still_arrives_without_details() {
    let r = rig(fast()).await;
    let handle = r.start().await;
    r.server.fire_alert("deleted-meanwhile", "al9", None);

    let got = r.wait_reminders(1).await;
    assert_eq!(got.len(), 1);
    let bare = &got[0];
    assert_eq!((bare.event_id.as_str(), bare.alert_id.as_str()), ("deleted-meanwhile", "al9"));
    assert_eq!((bare.title.as_str(), bare.location.as_str(), bare.local_start.clone()), ("", "", None));
    assert!(bare.time_zone.is_none() && !bare.all_day && !bare.is_task);
    handle.stop().await;
}

#[tokio::test]
async fn an_alert_still_arrives_when_the_fetch_fails() {
    let r = rig(fast()).await;
    let handle = r.start().await;
    let id = r.server.add_event(json!({"title": "Never read", "start": "2026-11-12T10:00:00"}));
    // The stream stays open, but the lookup of the details is refused (401).
    r.server.set_calendar_refused(true);
    r.server.fire_alert(&id, "al1", None);

    let got = r.wait_reminders(1).await;
    assert_eq!((got[0].event_id.as_str(), got[0].title.as_str(), got[0].local_start.clone()), (id.as_str(), "", None));
    handle.stop().await;
}

#[tokio::test]
async fn a_slow_calendar_fetch_does_not_hold_up_mail() {
    let r = rig(fast()).await;
    let handle = r.start().await;
    r.server.set_calendar_delay(Duration::from_millis(1500));
    let event = r.server.add_event(json!({"title": "Slow", "start": "2026-11-12T10:00:00"}));
    r.server.fire_alert(&event, "al1", None);
    let mail = r.deliver("while the alert loads");

    r.wait_posted(&mail).await;
    assert!(r.rec.reminders().is_empty(), "the reminder should still be loading");
    let got = r.wait_reminders(1).await;
    assert_eq!(got[0].title, "Slow");
    handle.stop().await;
}

#[tokio::test]
async fn mail_keeps_working_around_reminders() {
    let r = rig(fast()).await;
    let handle = r.start().await;
    let before = r.deliver("before");
    r.wait_posted(&before).await;

    let event = r.server.add_event(json!({"title": "Lunch", "start": "2026-11-12T12:00:00"}));
    r.server.fire_alert(&event, "al1", None);
    r.wait_reminders(1).await;

    let after = r.deliver("after");
    r.wait_posted(&after).await;
    assert_eq!(r.rec.posted_ids(), [before, after]);
    assert_eq!(r.rec.reminders().len(), 1);
    r.never_needed_sign_in();
    handle.stop().await;
}

// ---- marked unread again --------------------------------------------------------------

fn posted_in(plan: &Plan) -> Vec<String> {
    plan.post.iter().map(|n| n.message_id.clone()).collect()
}

/// A mail that was read and is marked unread again (here or elsewhere) is not announced again:
/// it is not new, and its notification would carry its old time. New mail still is, also after a
/// full fetch, and nothing old comes back.
#[tokio::test]
async fn a_mail_marked_unread_after_it_was_read_or_swiped_is_not_announced_again() {
    let r = rig(fast()).await;
    push::check_once(&r.deps, OnScreen::Unknown).await.unwrap();
    let read = r.deliver("read, then unread");
    let swiped = r.deliver("swiped, then read and unread");
    let first = push::check_once(&r.deps, OnScreen::Unknown).await.unwrap();
    let mut ids = posted_in(&first);
    ids.sort();
    let mut expected = vec![read.clone(), swiped.clone()];
    expected.sort();
    assert_eq!(ids, expected);

    notify::swiped(&r.deps.store, &r.deps.account.id, &swiped).unwrap();
    r.server.mark_read(&read);
    r.server.mark_read(&swiped);
    let cancel = push::check_once(&r.deps, OnScreen::Unknown).await.unwrap();
    assert_eq!(cancel.cancel.iter().map(|c| c.message_id.clone()).collect::<Vec<_>>(), std::slice::from_ref(&read));

    r.server.mark_unread(&read);
    r.server.mark_unread(&swiped);
    let after = push::check_once(&r.deps, OnScreen::Unknown).await.unwrap();
    assert!(after.post.is_empty(), "{:?}", posted_in(&after));

    // A new mail still notifies, with sound.
    let new = r.deliver("genuinely new");
    let plan = push::check_once(&r.deps, OnScreen::Unknown).await.unwrap();
    assert_eq!(posted_in(&plan), std::slice::from_ref(&new));
    assert!(!plan.post[0].silent);

    // A full fetch (the server forgot its changes) and a restart bring nothing old back.
    r.server.forget_changes_before_now();
    let resync = push::check_once(&r.deps, OnScreen::Cleared).await.unwrap();
    assert_eq!(posted_in(&resync), std::slice::from_ref(&new));
    assert!(resync.post[0].silent);
}

/// A mail read before it was ever announced (on another device, while this one was offline) is
/// not announced when it is marked unread.
#[tokio::test]
async fn a_mail_read_before_it_was_announced_and_marked_unread_is_not_announced() {
    let r = rig(fast()).await;
    push::check_once(&r.deps, OnScreen::Unknown).await.unwrap();
    let id = r.deliver("read on the desktop");
    r.server.mark_read(&id);
    assert!(push::check_once(&r.deps, OnScreen::Unknown).await.unwrap().is_empty());
    r.server.mark_unread(&id);
    assert!(push::check_once(&r.deps, OnScreen::Unknown).await.unwrap().is_empty());
}
