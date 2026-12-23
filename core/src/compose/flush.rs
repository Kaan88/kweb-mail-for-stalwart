//! The sending half of a pass: the server's copies of the drafts, the sends that are due, and
//! the identities and address book.
//!
//! The rules it keeps:
//!
//! - It never makes a pass fail. Only what the caller has to act on (a 401, a lost grant) is
//!   handed back; every other failure ends the work for this pass and the next one goes on.
//! - It never holds anything across the network but the pass lock the caller already has: a row
//!   is read, the server is asked, and the row is written back conditionally, so an edit made
//!   meanwhile is not lost.
//! - A message is sent from a server copy that is current, and the send is recorded before it is
//!   made (`submitting`). A send whose answer was lost is settled by asking the server for the
//!   copy's submissions, then whether the copy is still a draft, so it is never sent twice. A
//!   request that got no answer may still be carried out by the server after that question
//!   (a gateway timed out, the user's call gave up): until [`crate::store::SUBMIT_QUIET`] has
//!   passed such a message is not submitted again, only asked about. Once the server has
//!   accepted a message its row is gone, whatever fails after.
//! - A message the server holds back (a send with an undo window, or a scheduled one) is
//!   proved the same way: by a submission that was not cancelled. Until it is due its row
//!   stays (`held`), so the user can take it back; a message being scheduled that the server
//!   does not hold is a draft again and is never sent.
//! - It does not run while a call of the user is talking to the server about a message on its
//!   way out (`Store::send_lock`): that call finishes first, and the pass leaves the outgoing
//!   mail to the next one.

use std::time::Instant;

use crate::{
    compose::answer_threading,
    jmap::{
        is_unauthorized, Connection, CopyState, Held, Hold, Refused, SubmissionInfo, SubmitFailure, Submitted, Undo,
        MAX_HOLD_SECS,
    },
    store::{DraftRow, DraftState, Store, Threading},
    Error, Result,
};

/// What [`flush`] did.
#[derive(Debug, Default)]
pub struct Flushed {
    /// A message was sent, or came back as a draft: what the lists show is different now.
    pub changed: bool,
    /// Set only when the caller has to act: the token was refused or the grant is gone.
    pub error: Option<Error>,
}

/// Brings the server up to date with the drafts and sends what is due.
pub async fn flush(conn: &Connection, store: &Store, account_id: &str, now: i64) -> Flushed {
    // Someone is talking to the server about a message on its way out: this pass leaves the
    // outgoing mail alone, and never waits for it (it would hold up the next pass).
    let Ok(_sending) = store.send_lock().try_lock() else {
        store.submit_deferred_still_owed();
        return Flushed::default();
    };
    // What an earlier pass waited for is looked at again now (and waited for again if need be).
    store.submit_deferred_clear();
    let mut changed = false;
    let result = run(conn, store, account_id, now, &mut changed).await;
    let error = result.err().filter(|e| matches!(e, Error::SignInNeeded { .. }) || is_unauthorized(e));
    Flushed { changed, error }
}

/// After this many failures in a row the server is taken to be out of reach and the rest waits
/// for the next pass. One draft the server keeps choking on must not hold up the others.
const MISSES_IN_A_ROW: u32 = 2;

/// Counts a failure. `Err` when the work has to stop: the caller must act (a 401, a lost
/// grant), or the server seems out of reach.
pub(super) fn missed(e: Error, misses: &mut u32) -> Result<()> {
    if matches!(e, Error::SignInNeeded { .. }) || is_unauthorized(&e) {
        return Err(e);
    }
    *misses += 1;
    if *misses >= MISSES_IN_A_ROW {
        return Err(e);
    }
    Ok(())
}

async fn run(conn: &Connection, store: &Store, account_id: &str, now: i64, changed: &mut bool) -> Result<()> {
    let mut misses = 0;
    for row in store.drafts_discarded_rows(account_id)? {
        let id = row.draft.id.clone();
        if let Some(server_id) = &row.draft.server_id {
            // A message the server holds back is taken back before its copy is removed. One that
            // has left is not: it stays in Sent, and only the row goes.
            if row.state == DraftState::Held {
                match cancel_held(conn, server_id).await {
                    Ok(true) => {}
                    Ok(false) | Err(Error::Invalid { .. }) => {
                        store.draft_delete(account_id, &id)?;
                        continue;
                    }
                    Err(e) => {
                        missed(e, &mut misses)?;
                        continue;
                    }
                }
            }
            match conn.destroy_email(server_id).await {
                // Removed: the copy leaves the cache at once, so a conversation does not show a
                // thrown-away draft until the next sync.
                Ok(()) => {
                    misses = 0;
                    store.delete_messages(account_id, std::slice::from_ref(server_id))?;
                }
                // Gone, or not ours to remove: the row goes either way.
                Err(Error::Invalid { .. }) => misses = 0,
                Err(e) => {
                    missed(e, &mut misses)?;
                    continue;
                }
            }
        }
        store.draft_delete(account_id, &id)?;
    }
    // Without a Drafts mailbox in the cache there is nothing to save into yet; the sync of
    // this pass brings it and the next pass goes on.
    let Some(drafts) = store.mailbox_by_role(account_id, "drafts")? else { return Ok(()) };
    // Messages whose cancel was accepted but whose putting back did not finish.
    match super::later::finish_restores(conn, store, account_id, &drafts.id).await {
        Ok(true) => *changed = true,
        Ok(false) => {}
        Err(e) => missed(e, &mut misses)?,
    }
    for row in store.drafts_to_save(account_id)? {
        // A message that is to be encrypted, or that quotes decrypted text, is never saved to the server as the plain text it still is: its
        // draft stays on this phone, and a copy made before Encrypt was switched on is removed.
        if row.draft.protection.encrypt || row.draft.protection.quotes_decrypted {
            if let Some(copy) = &row.draft.server_id {
                match conn.destroy_email(copy).await {
                    Ok(()) | Err(Error::Invalid { .. }) => store.draft_copy_lost(account_id, &row.draft.id)?,
                    Err(e) => missed(e, &mut misses)?,
                }
            }
            continue;
        }
        match make_copy(conn, store, account_id, &row, &drafts.id).await {
            Ok(_) => misses = 0,
            // A copy the server will never take (a file that is gone from it): the text is
            // safe here, and the next edit tries again.
            Err(Error::Invalid { .. }) => store.draft_give_up(account_id, &row.draft.id, row.rev)?,
            Err(e) => missed(e, &mut misses)?,
        }
    }
    for row in store.drafts_to_send(account_id, now)? {
        match send_one(conn, store, account_id, row, &drafts.id, now, None, changed).await {
            Ok(()) => misses = 0,
            Err(e) => missed(e, &mut misses)?,
        }
    }
    Ok(())
}

/// Makes the server's copy of the draft current and remembers it. Returns the copy's id.
pub(super) async fn make_copy(
    conn: &Connection,
    store: &Store,
    account_id: &str,
    row: &DraftRow,
    drafts_id: &str,
) -> Result<String> {
    // A signed or encrypted message goes up as the very bytes that were made when the user sent it, whatever
    // number of tries it takes. One that asked for protection and has no such bytes is never sent as plain text:
    // it stays a draft with the reason (the caller turns this refusal into that).
    if row.protected {
        let Some(raw) = store.draft_raw(account_id, &row.draft.id)? else {
            return Err(Error::invalid("the protected message is missing: it was not sent"));
        };
        let copy = conn.import_draft_copy(&raw, drafts_id, row.draft.server_id.as_deref()).await?;
        store.draft_saved(account_id, &row.draft.id, &copy, row.rev)?;
        return Ok(copy);
    }
    if row.draft.protection.encrypt || (row.draft.protection.sign && row.state != DraftState::Draft) {
        return Err(Error::invalid(
            "this message was to be signed or encrypted and was not: it was not sent. Send it again",
        ));
    }
    let identities = store.identities_list(account_id)?;
    let from = identities.iter().find(|i| i.id == row.draft.identity_id);
    let threading = threading_of(conn, store, account_id, row).await?;
    let replaces = row.draft.server_id.as_deref();
    let headers = (threading.in_reply_to.as_slice(), threading.references.as_slice());
    let copy = conn.save_draft_copy(&row.draft, row.quote.as_ref(), from, headers, drafts_id, replaces).await?;
    // A picture of the original that the server no longer had was left out of the copy: the
    // draft remembers that, so the next send and the next look at it do not name it again.
    if copy.quote != row.quote {
        store.draft_set_quote(account_id, &row.draft.id, copy.quote.as_ref())?;
    }
    store.draft_saved(account_id, &row.draft.id, &copy.id, row.rev)?;
    // The old copy is gone from the server: gone from the cache too, at once, so that a conversation does not go on
    // showing a draft whose copy no longer exists (a tap on it would find nothing to open) until the next sync.
    if let (true, Some(old)) = (copy.replaced, replaces) {
        store.delete_messages(account_id, &[old.to_string()])?;
    }
    Ok(copy.id)
}

/// The Message-IDs an answer carries, looked up once (when the server can be asked) and kept.
/// A forward, a new message and an opened server draft have what they have.
pub(crate) async fn threading_of(
    conn: &Connection,
    store: &Store,
    account_id: &str,
    row: &DraftRow,
) -> Result<Threading> {
    if let Some(known) = &row.threading {
        return Ok(known.clone());
    }
    let found = match (&row.draft.source_message_id, row.draft.is_forward) {
        (Some(source), false) => conn.header_ids(source).await?.map(|ids| answer_threading(&ids)),
        _ => None,
    };
    let threading = found.unwrap_or_default();
    store.draft_set_threading(account_id, &row.draft.id, &threading)?;
    Ok(threading)
}

/// How a send that was started but not seen through ended.
pub(super) enum Settled {
    /// The server has sent it, to all but these recipients.
    Sent(Vec<Refused>),
    /// The server took the submission and refused every recipient (these records): nothing
    /// was sent.
    Refused(Vec<SubmissionInfo>),
    /// The server holds it back and will send it.
    Held,
    /// The submission was cancelled (here earlier, or on another device): the message is not
    /// sent and sits in Sent.
    Cancelled,
    /// The server has no copy any more.
    Lost,
    /// The copy is a draft still: the send did not happen.
    NotSent,
}

/// What a message's submissions add up to.
pub(super) enum Standing {
    /// One is pending (the first of them).
    Held(SubmissionInfo),
    /// One has left, to all but these recipients.
    Left(Vec<Refused>),
    /// None is pending or has left, and these `final` ones had every recipient refused: the
    /// message was not sent (a record left from an earlier try counts the same: it never sent
    /// anything either).
    Refused(Vec<SubmissionInfo>),
    /// There are some, all cancelled.
    Cancelled,
    /// There are none.
    None,
}

pub(super) fn standing(submissions: &[SubmissionInfo]) -> Standing {
    let (refused, left): (Vec<&SubmissionInfo>, Vec<&SubmissionInfo>) =
        submissions.iter().filter(|s| s.undo == Undo::Final).partition(|s| s.delivery.none_accepted());
    if let Some(left) = left.first() {
        return Standing::Left(left.delivery.refused.clone());
    }
    match submissions.iter().find(|s| s.undo == Undo::Pending) {
        Some(held) => Standing::Held(held.clone()),
        None if !refused.is_empty() => Standing::Refused(refused.into_iter().cloned().collect()),
        None if submissions.is_empty() => Standing::None,
        None => Standing::Cancelled,
    }
}

/// The server is asked two things. Whether it holds a submission of the copy that was not
/// cancelled: that is the proof of a send, whatever became of the copy afterwards (the step
/// that moves it to Sent can fail on its own, and another program can delete it). Only without
/// one does the copy's own state decide.
pub(super) async fn settle(conn: &Connection, row: &DraftRow) -> Result<Settled> {
    let Some(copy) = &row.draft.server_id else { return Ok(Settled::Lost) };
    let standing = standing(&conn.submissions_of(copy).await?);
    match standing {
        Standing::Left(refused) => {
            // Sent. A copy left marked as a draft (the move to Sent failed on its own) is put
            // right, as far as that goes.
            if let Ok(CopyState::Draft) = conn.copy_state(copy).await {
                let _ = conn.unmark_draft(copy).await;
            }
            return Ok(Settled::Sent(refused));
        }
        Standing::Held(_) => return Ok(Settled::Held),
        _ => {}
    }
    let state = conn.copy_state(copy).await?;
    if let Standing::Refused(records) = standing {
        // A refusal moves the copy to Sent. Records of a copy that is a draft again are left from
        // an earlier try that was already given back: they say nothing about this one, and go.
        if state == CopyState::Draft {
            let ids: Vec<String> = records.iter().map(|r| r.id.clone()).collect();
            let _ = conn.destroy_submissions(&ids).await;
            return Ok(Settled::NotSent);
        }
        return Ok(Settled::Refused(records));
    }
    Ok(match (state, standing) {
        (CopyState::Gone, _) => Settled::Lost,
        // Cancelled and put back (a take-back that was cut short before the row was updated):
        // the user took it back, so it is not submitted again. The safe direction when a send
        // of the same copy follows an undo and its answer is lost: it is a draft, not sent.
        (CopyState::Draft, Standing::Cancelled) => Settled::Cancelled,
        (CopyState::Draft, _) => Settled::NotSent,
        (CopyState::Sent, Standing::Cancelled) => Settled::Cancelled,
        (CopyState::Sent, _) => Settled::Sent(Vec::new()),
    })
}

/// Takes a held message back for a row that was thrown away. `true`: it is cancelled (or was)
/// and its copy can go; `false`: it has left.
async fn cancel_held(conn: &Connection, copy: &str) -> Result<bool> {
    match standing(&conn.submissions_of(copy).await?) {
        Standing::Held(held) => match conn.cancel_submission(&held.id).await {
            Ok(()) => Ok(true),
            Err(Error::Invalid { .. }) => Ok(false),
            Err(e) => Err(e),
        },
        Standing::Left(_) => Ok(false),
        // Never sent: the copy can go.
        Standing::Refused(_) | Standing::Cancelled | Standing::None => Ok(true),
    }
}

/// How long the server is asked to hold a message that goes out now: what is left of the
/// time the user was given (a send whose first try failed is not held longer than that).
fn hold_of(row: &DraftRow, now: i64) -> Option<Hold> {
    let left = row.send_at.filter(|at| *at > now)? - now;
    Some(Hold::For(u32::try_from(left).unwrap_or(MAX_HOLD_SECS).min(MAX_HOLD_SECS)))
}

/// The envelope a held message needs: the address of its sender and every recipient, once.
pub(super) fn held_for(store: &Store, account_id: &str, row: &DraftRow, hold: Hold) -> Result<Held> {
    let identities = store.identities_list(account_id)?;
    let Some(from) = identities.iter().find(|i| i.id == row.draft.identity_id) else {
        return Err(Error::invalid("choose an address to send from"));
    };
    let mut to: Vec<String> = Vec::new();
    for a in row.draft.to.iter().chain(&row.draft.cc).chain(&row.draft.bcc) {
        let email = a.email.trim();
        if !to.iter().any(|t| t.eq_ignore_ascii_case(email)) {
            to.push(email.to_string());
        }
    }
    Ok(Held { from: from.email.clone(), to, hold })
}

/// The cancelled message is a draft again on the server and here.
pub(super) async fn put_back(
    conn: &Connection,
    store: &Store,
    account_id: &str,
    row: &DraftRow,
    drafts_id: &str,
    changed: &mut bool,
) -> Result<()> {
    let Some(copy) = &row.draft.server_id else { return Ok(()) };
    match conn.restore_draft(copy, drafts_id).await {
        Ok(()) => {
            drop(store.draft_back(account_id, &row.draft.id, false)?);
        }
        // The copy is gone: the text is here, and the next save makes a new one.
        Err(Error::Invalid { .. }) => {
            store.draft_back(account_id, &row.draft.id, true)?;
            store.draft_copy_lost(account_id, &row.draft.id)?;
        }
        Err(e) => return Err(e),
    };
    *changed = true;
    Ok(())
}

/// How long the server is asked to hold a message the user's call hands over with an undo window of
/// `window` seconds: one second more, so that the time kept in the row (whole seconds, see
/// [`send_one`]) is never later than the server's release.
fn hand_over_hold(window: u32) -> u32 {
    window.saturating_add(1).min(MAX_HOLD_SECS)
}

fn unix_now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// Sends one message that is due, or that the user's call hands over now to be held back for
/// `window` seconds (see `compose::later`; `None` for a pass). A refusal the server will repeat
/// turns it back into a draft with the reason; a failure that may pass leaves it for the next pass.
#[allow(clippy::too_many_arguments)]
pub(super) async fn send_one(
    conn: &Connection,
    store: &Store,
    account_id: &str,
    mut row: DraftRow,
    drafts_id: &str,
    now: i64,
    window: Option<u32>,
    changed: &mut bool,
) -> Result<()> {
    // The hold of a hand-over, fixed when its submission is begun.
    let mut handed_hold = None;
    // The user asked to take it back while that could not be done: it is done as soon as it can be.
    if row.take_back && matches!(row.state, DraftState::Submitting | DraftState::Held) {
        return wished_back(conn, store, account_id, &row, changed).await;
    }
    match row.state {
        // The server holds it; once its time has come, the submission says how it went.
        DraftState::Held => {
            return match settle(conn, &row).await? {
                Settled::Held => Ok(()),
                Settled::Cancelled => put_back(conn, store, account_id, &row, drafts_id, changed).await,
                Settled::Refused(records) => {
                    refused_back(conn, store, account_id, &row, drafts_id, &records, changed).await.map(drop)
                }
                Settled::Sent(refused) => {
                    note_copy_refused(store, account_id, &row, &refused);
                    accepted(conn, store, account_id, &row, changed).await
                }
                // Gone or sent or not a draft any more: it was handed over, and a message the
                // server may still be sending is not sent again.
                _ => accepted(conn, store, account_id, &row, changed).await,
            };
        }
        // Nobody is working on it (a pass runs only while no call of the user does): the call
        // was cut short before it asked the server for anything.
        DraftState::Scheduling => {
            store.draft_revert(account_id, &row.draft.id)?;
            *changed = true;
            return Ok(());
        }
        DraftState::ScheduleSubmitting => {
            return settle_scheduled(conn, store, account_id, &row, drafts_id, changed).await
        }
        _ => {}
    }
    if row.state == DraftState::Submitting {
        match settle(conn, &row).await? {
            Settled::Sent(refused) => {
                note_copy_refused(store, account_id, &row, &refused);
                return accepted(conn, store, account_id, &row, changed).await;
            }
            Settled::Refused(records) => {
                return refused_back(conn, store, account_id, &row, drafts_id, &records, changed).await.map(drop)
            }
            Settled::Held => {
                // Known now: the app shows the Undo time again.
                *changed = true;
                return store.draft_held(account_id, &row.draft.id);
            }
            Settled::Cancelled => return put_back(conn, store, account_id, &row, drafts_id, changed).await,
            // The server shows no submission, but a request that got no answer may still make one:
            // nothing is submitted again until that is ruled out, the next pass asks again.
            Settled::NotSent if store.submit_may_be_on_its_way(account_id, &row.draft.id) => {
                store.submit_deferring(account_id, &row.draft.id);
                return Ok(());
            }
            Settled::NotSent => {}
            Settled::Lost => {
                store.draft_copy_lost(account_id, &row.draft.id)?;
                match store.draft_get(account_id, &row.draft.id)? {
                    Some(again) => row = again,
                    None => return Ok(()),
                }
            }
        }
    }
    if row.state == DraftState::Sending {
        if row.dirty || row.draft.server_id.is_none() {
            match make_copy(conn, store, account_id, &row, drafts_id).await {
                Ok(copy) => row.draft.server_id = Some(copy),
                Err(Error::Invalid { msg }) => return refused(store, account_id, &row, &msg, changed),
                Err(e) => return Err(e),
            }
        }
        // Taken back, changed or thrown away while the copy was made: nothing is sent now.
        let Some(copy) = row.draft.server_id.as_deref() else { return Ok(()) };
        // A hand-over: the window starts now, when the server is asked, whatever the copy and the
        // sign-in before took. The row's time is the server's release at the earliest (whole
        // seconds, rounded down, for a hold one second longer than the window).
        let handed = window.map(|w| {
            let hold = hand_over_hold(w);
            (hold, unix_now() + i64::from(hold))
        });
        if !store.draft_begin_submit_at(account_id, &row.draft.id, row.rev, copy, handed.map(|(_, at)| at))? {
            return Ok(());
        }
        if let Some((hold, at)) = handed {
            row.send_at = Some(at);
            handed_hold = Some(Hold::For(hold));
        }
    }
    let Some(copy) = row.draft.server_id.as_deref() else { return Ok(()) };
    let sent = store.mailbox_by_role(account_id, "sent")?;
    let sent = sent.as_ref().map(|m| m.id.as_str());
    let hold = handed_hold.or_else(|| hold_of(&row, now));
    // A protected message has no Bcc header (a Bcc would be shown to everyone), so its envelope is always
    // spelled out; a plain one has it only when the server is asked to hold it back.
    let envelope = match (hold, row.protected) {
        (Some(hold), _) => Some(hold),
        (None, true) => Some(Hold::Immediate),
        (None, false) => None,
    };
    let held = match envelope {
        Some(hold) => match held_for(store, account_id, &row, hold) {
            Ok(held) => Some(held),
            Err(Error::Invalid { msg }) => return refused(store, account_id, &row, &msg, changed),
            Err(e) => return Err(e),
        },
        None => None,
    };
    let protect = super::later::protected_copies(store, account_id)?;
    let asking = || store.submit_asked(account_id, &row.draft.id);
    let submit = conn.submit_told(&row.draft.identity_id, copy, drafts_id, sent, held.as_ref(), &protect, &asking);
    match submit_watched(store, account_id, &row.draft.id, submit).await {
        // Held by the server: the row stays until its time, for the undo.
        Ok(submitted) if hold.is_some() => {
            note_refused(store, account_id, copy, &submitted.refused);
            *changed = true;
            store.draft_held(account_id, &row.draft.id)
        }
        Ok(submitted) => {
            note_refused(store, account_id, copy, &submitted.refused);
            let result = accepted(conn, store, account_id, &row, changed).await;
            // Nothing can take it back any more: the server keeps no record of it. Unless the
            // row could not be let go: then the record is how the next pass knows it was sent.
            if result.is_ok() {
                let _ = conn.destroy_submissions(&[submitted.id]).await;
            }
            result
        }
        Err(Error::Invalid { msg }) => refused(store, account_id, &row, &msg, changed),
        // The row stays `submitting`: the next pass asks the server how it went.
        Err(e) => Err(e),
    }
}

/// Runs a submission request (`Connection::submit_told`, whose `asking` stamps the store) and
/// keeps the store's record of it: answered (or never sent), it is over; without an answer, also
/// when the caller gives up and drops this, the quiet time starts again from that moment, since
/// the server may carry the request out any time after it was sent.
pub(super) async fn submit_watched(
    store: &Store,
    account_id: &str,
    draft_id: &str,
    submit: impl std::future::Future<Output = std::result::Result<Submitted, SubmitFailure>>,
) -> Result<Submitted> {
    struct Open<'a> {
        store: &'a Store,
        account_id: &'a str,
        draft_id: &'a str,
        over: bool,
    }
    impl Drop for Open<'_> {
        fn drop(&mut self) {
            if !self.over {
                self.store.submit_asked(self.account_id, self.draft_id);
            }
        }
    }
    let mut open = Open { store, account_id, draft_id, over: false };
    let result = submit.await;
    if result.as_ref().err().is_none_or(|f| f.done) {
        store.submit_answered(account_id, draft_id);
        open.over = true;
    }
    drop(open);
    result.map_err(|f| f.error)
}

/// The user asked to take back a message while it could not be done (its hand-over was not settled):
/// done now as by an undo, as soon as the server can say. A message that had gone out is let go of.
/// Either way the user is told ([`Store::undo_report`]). While the server may still take a request
/// without an answer, or cannot be asked, the row waits for the next pass.
async fn wished_back(
    conn: &Connection,
    store: &Store,
    account_id: &str,
    row: &DraftRow,
    changed: &mut bool,
) -> Result<()> {
    let id = &row.draft.id;
    let taken_back = match super::later::take_back(conn, store, account_id, id).await {
        Ok(_) => true,
        // It had left: `take_back` let go of the row. A refusal of a question (a method's `forbidden`)
        // is `Invalid` too, and then the row is still there: nothing is said, the next pass asks again.
        Err(Error::Invalid { .. }) if store.draft_get(account_id, id)?.is_none() => false,
        Err(Error::Temporary { .. }) if store.submit_may_be_on_its_way(account_id, id) => {
            store.submit_deferring(account_id, id);
            return Ok(());
        }
        Err(e) => return Err(e),
    };
    store.undo_report(account_id, id, &row.draft.subject, taken_back)?;
    *changed = true;
    Ok(())
}

/// A scheduling that was not seen through: the server holds the message (the row is done), or
/// it does not (a draft again, never sent).
async fn settle_scheduled(
    conn: &Connection,
    store: &Store,
    account_id: &str,
    row: &DraftRow,
    drafts_id: &str,
    changed: &mut bool,
) -> Result<()> {
    match settle(conn, row).await? {
        Settled::Sent(refused) => {
            note_copy_refused(store, account_id, row, &refused);
            accepted(conn, store, account_id, row, changed).await
        }
        Settled::Held => accepted(conn, store, account_id, row, changed).await,
        Settled::Refused(records) => {
            refused_back(conn, store, account_id, row, drafts_id, &records, changed).await.map(drop)
        }
        Settled::Cancelled => put_back(conn, store, account_id, row, drafts_id, changed).await,
        // As for a send: not given back while a request without an answer may still make it.
        Settled::NotSent if store.submit_may_be_on_its_way(account_id, &row.draft.id) => {
            store.submit_deferring(account_id, &row.draft.id);
            Ok(())
        }
        Settled::NotSent => {
            store.draft_revert(account_id, &row.draft.id)?;
            *changed = true;
            Ok(())
        }
        Settled::Lost => {
            store.draft_copy_lost(account_id, &row.draft.id)?;
            store.draft_revert(account_id, &row.draft.id)?;
            *changed = true;
            Ok(())
        }
    }
}

/// The server has the message and has sent it. The row goes first, so nothing that fails after
/// can make it go out again.
pub(super) async fn accepted(
    conn: &Connection,
    store: &Store,
    account_id: &str,
    row: &DraftRow,
    changed: &mut bool,
) -> Result<()> {
    store.draft_delete(account_id, &row.draft.id)?;
    *changed = true;
    if let Some(source) = &row.draft.source_message_id {
        // Best effort: the message is sent whether or not the source can be marked.
        if conn.mark_source(source, row.draft.is_forward).await.is_ok() {
            let keyword = if row.draft.is_forward { "$forwarded" } else { "$answered" };
            let _ = store.set_keyword(account_id, source, keyword, true);
        }
    }
    // The server counts every record against a limit, and the row that needed them is gone: the
    // records that are finished (a pending one is left, it is still to be released) go too.
    if let Some(copy) = &row.draft.server_id {
        let _ = conn.destroy_finished_submissions_of(copy).await;
    }
    Ok(())
}

/// The prefix of the notes about the recipients the server refused for a message that was
/// sent to the others: the key goes on with the message's id.
const REFUSED_NOTE: &str = "refused:";

/// The recipients (address, the server's reply) it refused for a message that was sent to the
/// others; empty when there were none or the message is not one of ours.
pub fn refused_recipients(store: &Store, account_id: &str, email_id: &str) -> Vec<(String, String)> {
    let Ok(Some(text)) = store.kv_get(account_id, &format!("{REFUSED_NOTE}{email_id}")) else { return Vec::new() };
    let list: Vec<serde_json::Value> = serde_json::from_str(&text).unwrap_or_default();
    let text = |v: &serde_json::Value| v.as_str().unwrap_or_default().to_string();
    list.iter().map(|r| (text(&r["address"]), text(&r["reply"]))).filter(|(a, _)| !a.is_empty()).collect()
}

/// Remembers which recipients of a sent message the server refused, for the thread to say so.
/// Best effort: the message is sent whether or not the note is kept.
pub(super) fn note_refused(store: &Store, account_id: &str, email_id: &str, refused: &[Refused]) {
    if refused.is_empty() {
        return;
    }
    let list: Vec<serde_json::Value> =
        refused.iter().map(|r| serde_json::json!({ "address": r.address, "reply": r.reply })).collect();
    let _ = store.kv_set(account_id, &format!("{REFUSED_NOTE}{email_id}"), &serde_json::Value::Array(list).to_string());
}

/// [`note_refused`] for the copy of a row, when it has one.
fn note_copy_refused(store: &Store, account_id: &str, row: &DraftRow, refused: &[Refused]) {
    if let Some(copy) = &row.draft.server_id {
        note_refused(store, account_id, copy, refused);
    }
}

/// A submission the server took and whose every recipient it refused, found by a pass (the answer
/// to the send was lost, or it was held): nothing was sent. The message is put back in Drafts,
/// the draft gets the server's reason, and the useless records go (after the row is a draft, so
/// one left behind only ever says "not sent"). Returns the reason.
pub(super) async fn refused_back(
    conn: &Connection,
    store: &Store,
    account_id: &str,
    row: &DraftRow,
    drafts_id: &str,
    records: &[SubmissionInfo],
    changed: &mut bool,
) -> Result<String> {
    let mut gone = false;
    if let Some(copy) = &row.draft.server_id {
        match conn.restore_draft(copy, drafts_id).await {
            Ok(()) => {}
            // The copy is gone: the text is here, and the next save makes a new one.
            Err(Error::Invalid { .. }) => gone = true,
            // The row stays as it is and the next pass tries again.
            Err(e) => return Err(e),
        }
    }
    let why = records.first().map(|r| r.delivery.reason()).unwrap_or_default();
    refused(store, account_id, row, &why, changed)?;
    if gone {
        store.draft_copy_lost(account_id, &row.draft.id)?;
    }
    let ids: Vec<String> = records.iter().map(|r| r.id.clone()).collect();
    let _ = conn.destroy_submissions(&ids).await;
    Ok(why)
}

pub(super) fn refused(store: &Store, account_id: &str, row: &DraftRow, why: &str, changed: &mut bool) -> Result<()> {
    store.draft_refused(account_id, &row.draft.id, why)?;
    *changed = true;
    Ok(())
}

/// Fetches the identities and the address book when they are due (the first pass of the
/// process, then once an hour) and keeps them in the cache. Silent about failures. It is not
/// part of a pass: the live loop runs it beside itself and the one-off check within its
/// budget, so it can neither hold up nor fail a notification.
pub async fn refresh_directory(conn: &Connection, store: &Store, account_id: &str) {
    let now = Instant::now();
    if !store.directory_due(now) {
        return;
    }
    // The identities first and on their own: without them nothing can be sent, so a slow or
    // broken address book must not keep them out of the cache.
    let Ok(identities) = conn.identities().await else { return };
    if store.identities_replace(account_id, &identities).is_err() {
        return;
    }
    // A card the user saved while the listing was on its way is newer than it: not replaced then.
    let generation = store.contact_generation();
    if let Ok(cards) = conn.contact_cards().await {
        let _ = store.contact_cards_replace(account_id, &cards, generation);
    }
    store.directory_done(now);
}
