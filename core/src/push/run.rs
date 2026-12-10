//! The loop itself: connect, hold the stream, run passes, back off, renew tokens.

use std::{
    convert::Infallible,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};

use futures_util::StreamExt;
use tokio::{
    sync::Notify,
    time::{sleep, sleep_until, Instant},
};

use super::{now_secs, pass, Deps, Listener, Timing};
use crate::{
    compose,
    jmap::{is_unauthorized, Connection, Event, EventStream},
    model::{ConnectionStatus, Reminder},
    notify::OnScreen,
    sync, Error, Result,
};

/// Remembers the last status and only passes on changes. The listener is called with no lock
/// held, so it may call `Handle::status` from inside the callback.
pub(super) struct Reporter {
    listener: Arc<dyn Listener>,
    last: Mutex<Option<ConnectionStatus>>,
}

impl Reporter {
    pub(super) fn new(listener: Arc<dyn Listener>) -> Self {
        Reporter { listener, last: Mutex::new(None) }
    }

    pub(super) fn current(&self) -> ConnectionStatus {
        self.last.lock().unwrap().clone().unwrap_or(ConnectionStatus::Connecting)
    }

    fn set(&self, status: ConnectionStatus) {
        let changed = {
            let mut last = self.last.lock().unwrap();
            let changed = last.as_ref() != Some(&status);
            *last = Some(status.clone());
            changed
        };
        if changed {
            self.listener.status(status);
        }
    }
}

/// Retry pacing, reset once a session is up.
struct Health {
    timing: Timing,
    backoff: Duration,
    /// 401s in a row: a token the server keeps refusing must not be renewed in a tight loop.
    auth_failures: u32,
}

impl Health {
    fn new(timing: Timing) -> Self {
        Health { backoff: timing.first_backoff, auth_failures: 0, timing }
    }

    fn ok(&mut self) {
        self.backoff = self.timing.first_backoff;
        self.auth_failures = 0;
    }

    fn next_backoff(&mut self) -> Duration {
        let wait = self.backoff;
        self.backoff = (self.backoff * 2).min(self.timing.max_backoff);
        wait
    }
}

struct Runner {
    deps: Deps,
    wake: Arc<Notify>,
    reporter: Arc<Reporter>,
    /// A prefetch of bodies is running beside the loop: do not start a second one.
    prefetching: Arc<AtomicBool>,
    /// The server's notices (invitations, shares) are to be looked at after the next pass: set by the push type, at
    /// the start of a session and when a stream is replaced (a push may have been missed), cleared by the look.
    notices_due: AtomicBool,
}

pub(super) async fn run(deps: Deps, wake: Arc<Notify>, reporter: Arc<Reporter>) {
    let mut health = Health::new(deps.timing.clone());
    let runner = Runner {
        deps,
        wake,
        reporter,
        prefetching: Arc::new(AtomicBool::new(false)),
        notices_due: AtomicBool::new(true),
    };
    loop {
        runner.reporter.set(ConnectionStatus::Connecting);
        let err = runner.session(&mut health).await;
        runner.after_failure(err, &mut health).await;
    }
}

enum Next {
    Item(Option<Result<Event>>),
    Rearm,
    Renew,
    Poke,
}

impl Runner {
    /// Runs until something fails; it never ends on its own.
    async fn session(&self, health: &mut Health) -> Error {
        match self.session_inner(health).await {
            Err(e) => e,
            Ok(never) => match never {},
        }
    }

    async fn session_inner(&self, health: &mut Health) -> Result<Infallible> {
        let mut token = self.deps.tokens.access_token().await?;
        let mut conn = Arc::new(Connection::connect(&self.deps.account.server_url, &token.token).await?);
        // A pass before the stream (it finds the Inbox and the mail already there) and one
        // after (whatever changed between the first pass and the stream being armed).
        self.pass(&conn).await?;
        let mut stream = conn.events().await?;
        self.reporter.set(ConnectionStatus::Live { last_event_at: now_secs() });
        health.ok();
        self.pass(&conn).await?;

        let mut rearm_at = Instant::now() + self.deps.timing.rearm_after;
        loop {
            // A pass that waited for an unanswered submission request (see `store::SUBMIT_QUIET`) goes on
            // when that wait is over, also when nothing else happens meanwhile.
            let deferred = self.deps.store.submit_deferred_until();
            let go_on = async move {
                match deferred {
                    Some(at) => sleep_until(at.into()).await,
                    None => std::future::pending().await,
                }
            };
            let next = tokio::select! {
                item = stream.next() => Next::Item(item),
                _ = sleep_until(rearm_at) => Next::Rearm,
                _ = sleep_until(token.renew_at.into()) => Next::Renew,
                _ = self.wake.notified() => Next::Poke,
                _ = go_on => {
                    self.deps.store.submit_deferred_take();
                    Next::Poke
                }
            };
            match next {
                Next::Item(None) => return Err(Error::temporary("push stream closed")),
                Next::Item(Some(Err(e))) => return Err(e),
                Next::Item(Some(Ok(event))) => {
                    rearm_at = Instant::now() + self.deps.timing.rearm_after;
                    if self.on_event(event, &conn) {
                        self.settle(&mut stream, &conn).await?;
                        self.pass(&conn).await?;
                    } else {
                        // Only a notice, or a type with nothing for the cache: no pass, a look at the notices.
                        self.look_at_notices(&conn).await;
                    }
                }
                Next::Rearm => {
                    // The new stream is open before the old one is dropped, so nothing falls
                    // in between; the pass covers the moment of the swap.
                    stream = conn.events().await?;
                    rearm_at = Instant::now() + self.deps.timing.rearm_after;
                    self.notices_due.store(true, Ordering::Release);
                    self.pass(&conn).await?;
                }
                Next::Renew => {
                    token = self.deps.tokens.access_token().await?;
                    conn = Arc::new(Connection::connect(&self.deps.account.server_url, &token.token).await?);
                    stream = conn.events().await?;
                    rearm_at = Instant::now() + self.deps.timing.rearm_after;
                    self.notices_due.store(true, Ordering::Release);
                    self.pass(&conn).await?;
                }
                Next::Poke => self.pass(&conn).await?,
            }
        }
    }

    async fn pass(&self, conn: &Arc<Connection>) -> Result<()> {
        pass(&self.deps, conn, OnScreen::Unknown).await?;
        self.look_at_notices(conn).await;
        self.prefetch(conn);
        Ok(())
    }

    /// Looks at the server's notices when something said they may have changed. Best effort.
    async fn look_at_notices(&self, conn: &Arc<Connection>) {
        if self.notices_due.swap(false, Ordering::AcqRel) {
            crate::notices::deliver(
                conn,
                &self.deps.store,
                &self.deps.account.id,
                &*self.deps.listener,
                super::now_secs(),
            )
            .await;
        }
    }

    /// Fetches the bodies of the newest Inbox mail for reading offline, in a task of its own:
    /// the loop goes straight back to the stream, so the next mail is announced on time
    /// however long the bodies take. One at a time; a failure is dropped (the next pass tries
    /// again).
    fn prefetch(&self, conn: &Arc<Connection>) {
        if self.prefetching.swap(true, Ordering::AcqRel) {
            return;
        }
        let (conn, store, running) = (conn.clone(), self.deps.store.clone(), self.prefetching.clone());
        let account_id = self.deps.account.id.clone();
        tokio::spawn(async move {
            // The identities and the address book ride along: optional like the bodies.
            compose::refresh_directory(&conn, &store, &account_id).await;
            let _ = sync::prefetch_bodies(&conn, &store, &account_id).await;
            running.store(false, Ordering::Release);
        });
    }

    /// Handles one event. True when a pass is due.
    fn on_event(&self, event: Event, conn: &Arc<Connection>) -> bool {
        self.reporter.set(ConnectionStatus::Live { last_event_at: now_secs() });
        match event {
            Event::StateChange { email, mailbox, calendar, notices } => {
                if calendar {
                    self.deps.listener.calendar_changed();
                }
                if notices {
                    self.notices_due.store(true, Ordering::Release);
                }
                email || mailbox
            }
            // An alert needs no pass: the server fired it, the cache has nothing to do with it.
            Event::CalendarAlert { event_id, alert_id, recurrence_id } => {
                self.announce_reminder(conn, event_id, alert_id, recurrence_id);
                false
            }
        }
    }

    /// Fetches the details in a task of its own, so a slow server cannot hold up mail. If the
    /// fetch fails (offline, a 401, the event deleted meanwhile) the reminder goes out with the
    /// ids alone: the host shows a generic text, which beats no reminder at all.
    fn announce_reminder(
        &self,
        conn: &Arc<Connection>,
        event_id: String,
        alert_id: String,
        recurrence_id: Option<String>,
    ) {
        let conn = conn.clone();
        let listener = self.deps.listener.clone();
        tokio::spawn(async move {
            let details = conn.reminder(&event_id, &alert_id, recurrence_id.as_deref()).await;
            listener.reminder(details.unwrap_or_else(|_| bare_reminder(event_id, alert_id)));
        });
    }

    /// Lets a burst of state changes settle, so it costs one pass. The window is fixed from
    /// the first event: a steady trickle must not keep the pass from ever running.
    async fn settle(&self, stream: &mut EventStream, conn: &Arc<Connection>) -> Result<()> {
        let until = Instant::now() + self.deps.timing.settle;
        loop {
            tokio::select! {
                item = stream.next() => match item {
                    None => return Err(Error::temporary("push stream closed")),
                    Some(Err(e)) => return Err(e),
                    Some(Ok(event)) => {
                        self.on_event(event, conn);
                    }
                },
                _ = sleep_until(until) => return Ok(()),
            }
        }
    }

    async fn after_failure(&self, err: Error, health: &mut Health) {
        if matches!(err, Error::SignInNeeded { .. }) {
            return self.wait_for_sign_in(health).await;
        }
        if is_unauthorized(&err) {
            return self.after_refused_token(health).await;
        }
        self.reporter.set(ConnectionStatus::Offline { reason: err.to_string() });
        let wait = health.next_backoff();
        self.wait(wait, health).await;
    }

    /// The server refused the access token: drop it so the next turn renews it. The first
    /// refusal renews quickly; repeats wait like any failure; too many mean the grant is bad.
    async fn after_refused_token(&self, health: &mut Health) {
        health.auth_failures += 1;
        self.deps.tokens.invalidate().await;
        if health.auth_failures >= health.timing.max_auth_failures {
            return self.wait_for_sign_in(health).await;
        }
        let wait = if health.auth_failures == 1 { health.timing.first_auth_retry } else { health.next_backoff() };
        self.wait(wait, health).await;
    }

    /// Waits until the host pokes (the user signed in again, or the app came to the foreground).
    async fn wait_for_sign_in(&self, health: &mut Health) {
        self.reporter.set(ConnectionStatus::SignInNeeded);
        self.wake.notified().await;
        health.ok();
    }

    /// A poke ends the wait and starts over with the short backoff.
    async fn wait(&self, wait: Duration, health: &mut Health) {
        tokio::select! {
            _ = sleep(wait) => {}
            _ = self.wake.notified() => health.ok(),
        }
    }
}

/// A reminder that only knows which alert fired.
fn bare_reminder(event_id: String, alert_id: String) -> Reminder {
    Reminder {
        event_id,
        alert_id,
        recurrence_id: None,
        is_task: false,
        title: String::new(),
        location: String::new(),
        local_start: None,
        time_zone: None,
        all_day: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_doubles_up_to_the_cap_and_resets() {
        let timing = Timing {
            first_backoff: Duration::from_secs(5),
            max_backoff: Duration::from_secs(300),
            ..Timing::default()
        };
        let mut h = Health::new(timing);
        let waits: Vec<u64> = (0..8).map(|_| h.next_backoff().as_secs()).collect();
        assert_eq!(waits, [5, 10, 20, 40, 80, 160, 300, 300]);
        h.auth_failures = 3;
        h.ok();
        assert_eq!(h.next_backoff().as_secs(), 5);
        assert_eq!(h.auth_failures, 0);
    }

    #[test]
    fn production_timings() {
        let t = Timing::default();
        assert_eq!(t.first_backoff, Duration::from_secs(5));
        assert_eq!(t.max_backoff, Duration::from_secs(300));
        assert_eq!(t.rearm_after, Duration::from_secs(300));
        assert_eq!(t.settle, Duration::from_millis(300));
        assert_eq!(t.max_auth_failures, 4);
    }
}
