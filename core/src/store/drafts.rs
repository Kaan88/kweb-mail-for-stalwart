//! Drafts, sender identities and the address book.
//!
//! A draft row is the user's text (`Draft` as JSON) plus what the sending machinery needs:
//! where it is in its life, whether the server copy is current, and the ids a reply must
//! carry. The user's calls change a row in one statement or one transaction; the pass reads a
//! row, works on the network without any lock, and writes back conditionally (see
//! [`Store::draft_saved`]), so an edit made meanwhile is never lost.

use std::{
    collections::{HashMap, HashSet},
    time::{Duration, Instant},
};

use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};

use super::Store;
use crate::{
    model::{Address, Attachment, Draft, DraftQuote, Identity, PendingSend, UndoReport},
    Error, Result,
};

/// Where a draft is in its life.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DraftState {
    Draft,
    /// Held back until `send_at`; the user may still take it back.
    Sending,
    /// The request that sends it was started. If its answer was lost, the pass finds out from
    /// the server copy whether it went.
    Submitting,
    /// The server holds the message back until `send_at` (its submission is pending): the user
    /// may still take it back there. Once it has left, the pass removes the row.
    Held,
    /// Being scheduled for a time of the user's choosing: the copy is being made.
    Scheduling,
    /// Being scheduled: the request that makes the server hold it was started. Settled like
    /// `Submitting`, except that a message the server does not hold is a draft again, never sent.
    ScheduleSubmitting,
}

impl DraftState {
    fn column(self) -> &'static str {
        match self {
            DraftState::Draft => "draft",
            DraftState::Sending => "sending",
            DraftState::Submitting => "submitting",
            DraftState::Held => "held",
            DraftState::Scheduling => "scheduling",
            DraftState::ScheduleSubmitting => "schedule_submitting",
        }
    }

    fn from_column(text: &str) -> DraftState {
        match text {
            "sending" => DraftState::Sending,
            "submitting" => DraftState::Submitting,
            "held" => DraftState::Held,
            "scheduling" => DraftState::Scheduling,
            "schedule_submitting" => DraftState::ScheduleSubmitting,
            _ => DraftState::Draft,
        }
    }
}

/// The Message-IDs (without angle brackets) a message that answers another carries.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Threading {
    pub in_reply_to: Vec<String>,
    pub references: Vec<String>,
}

/// A stored draft with what the `Draft` does not carry.
#[derive(Debug, Clone, PartialEq)]
pub struct DraftRow {
    /// `server_id` and `send_error` are the columns' values.
    pub draft: Draft,
    /// What the HTML version quotes of the original, when it is a reply or a forward of a message
    /// that had HTML (see [`crate::model::DraftQuote`]).
    pub quote: Option<DraftQuote>,
    pub state: DraftState,
    pub send_at: Option<i64>,
    /// The server copy is not current.
    pub dirty: bool,
    pub discarded: bool,
    /// Counts the user's edits.
    pub rev: i64,
    /// `None` until looked up.
    pub threading: Option<Threading>,
    /// The finished, signed or encrypted message was made when the user sent it and is stored with the row
    /// (`Store::draft_raw` reads it). Such a row is only ever sent from those bytes: see `compose::flush`.
    pub protected: bool,
    /// The user asked to take it back while it was not known whether the server had it: see
    /// [`Store::draft_want_back`].
    pub take_back: bool,
}

const COLUMNS: &str =
    "draft, server_id, send_error, state, send_at, dirty, discarded, rev, threading, raw IS NOT NULL, quote, formats, take_back";

fn json_error(e: serde_json::Error) -> Error {
    Error::store(e.to_string())
}

/// The draft's formatting as the column keeps it: `None` when there is none, so a draft without
/// formatting is stored as it always was.
fn formats_json(draft: &Draft) -> Result<Option<String>> {
    if draft.formats.is_empty() {
        return Ok(None);
    }
    serde_json::to_string(&draft.formats).map(Some).map_err(json_error)
}

/// An unreadable row (written by another version of the app) is skipped: `None`.
fn from_row(r: &Row) -> rusqlite::Result<Option<DraftRow>> {
    let json: String = r.get(0)?;
    let Ok(mut draft) = serde_json::from_str::<Draft>(&json) else { return Ok(None) };
    draft.server_id = r.get(1)?;
    draft.send_error = r.get(2)?;
    let rev: i64 = r.get(7)?;
    let threading: Option<String> = r.get(8)?;
    let quote: Option<String> = r.get(10)?;
    let formats: Option<String> = r.get(11)?;
    // The text's formatting lives beside the draft (the record itself does not carry it); a row
    // written before formatting, or with an unreadable value, is the plain draft it was.
    draft.formats = formats.and_then(|f| serde_json::from_str(&f).ok()).unwrap_or_default();
    draft.edited = rev > 0;
    Ok(Some(DraftRow {
        draft,
        quote: quote.and_then(|q| serde_json::from_str(&q).ok()),
        state: DraftState::from_column(&r.get::<_, String>(3)?),
        send_at: r.get(4)?,
        dirty: r.get(5)?,
        discarded: r.get(6)?,
        rev,
        threading: threading.and_then(|t| serde_json::from_str(&t).ok()),
        protected: r.get(9)?,
        take_back: r.get(12)?,
    }))
}

fn load(c: &Connection, account_id: &str, id: &str) -> Result<Option<DraftRow>> {
    let sql = format!("SELECT {COLUMNS} FROM drafts WHERE account_id = ?1 AND id = ?2");
    Ok(c.query_row(&sql, [account_id, id], from_row).optional()?.flatten())
}

/// The rows of the account that meet `condition` (SQL of ours, never user input).
fn load_all(c: &Connection, account_id: &str, condition: &str, order: &str) -> Result<Vec<DraftRow>> {
    let sql = format!("SELECT {COLUMNS} FROM drafts WHERE account_id = ?1 AND {condition} ORDER BY {order}");
    let rows = c.prepare(&sql)?.query_map([account_id], from_row)?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows.into_iter().flatten().collect())
}

/// What a write of the user's text does to the rest of the row.
struct Write<'a> {
    state: DraftState,
    send_at: Option<i64>,
    /// `Some` replaces the stored error (a send clears it); `None` keeps it.
    send_error: Option<Option<&'a str>>,
}

/// Stores the user's version of a draft, marks it for the server and counts the edit. The
/// stored `server_id` stays: the pass owns it, and the caller's copy may be older. A draft that
/// was thrown away or is already on its way out cannot be edited.
///
/// It never makes a row: every draft is born in `draft_insert` (a new message, a reply, an
/// opened server draft). A draft the cache does not have was sent or thrown away, and a late
/// save or a second tap on Send with the screen's old copy must not bring it back, or the
/// message would go out twice.
fn write_user_draft(c: &Connection, account_id: &str, draft: &Draft, now: i64, w: Write) -> Result<()> {
    let Some(row) = load(c, account_id, &draft.id)? else {
        return Err(Error::invalid("this draft is gone: it was sent or thrown away"));
    };
    if row.discarded {
        return Err(Error::invalid("this draft was thrown away"));
    }
    if row.state != DraftState::Draft {
        return Err(Error::invalid("this message is being sent: undo the send to change it"));
    }
    let existing = Some(row);
    let mut stored = draft.clone();
    stored.updated_at = now;
    let json = serde_json::to_string(&stored).map_err(json_error)?;
    let error = match w.send_error {
        Some(new) => new.map(str::to_string),
        None => existing.as_ref().and_then(|row| row.draft.send_error.clone()),
    };
    let formats = formats_json(&stored)?;
    c.execute(
        "INSERT INTO drafts (account_id, id, draft, send_error, updated_at, state, send_at, dirty, rev, formats)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 1, 1, ?8)
         ON CONFLICT(account_id, id) DO UPDATE SET draft = ?3, send_error = ?4, updated_at = ?5, state = ?6,
             send_at = ?7, dirty = 1, rev = rev + 1, raw = NULL, formats = ?8, take_back = 0",
        params![account_id, draft.id, json, error, now, w.state.column(), w.send_at, formats],
    )?;
    Ok(())
}

impl Store {
    /// Stores a draft that was just made (a reply, a forward, an opened server draft). The server
    /// copy is current when `dirty` is false (an opened one) and due when it is true.
    pub fn draft_insert(
        &self,
        account_id: &str,
        draft: &Draft,
        threading: Option<&Threading>,
        dirty: bool,
    ) -> Result<()> {
        self.draft_insert_quoted(account_id, draft, None, threading, dirty)
    }

    /// Like [`Store::draft_insert`], for a reply or a forward whose HTML version quotes the
    /// original: `quote` is what it keeps of it. An edit never changes it.
    pub fn draft_insert_quoted(
        &self,
        account_id: &str,
        draft: &Draft,
        quote: Option<&DraftQuote>,
        threading: Option<&Threading>,
        dirty: bool,
    ) -> Result<()> {
        let json = serde_json::to_string(draft).map_err(json_error)?;
        let quote = quote.map(serde_json::to_string).transpose().map_err(json_error)?;
        let threading = threading.map(serde_json::to_string).transpose().map_err(json_error)?;
        let formats = formats_json(draft)?;
        self.write(|c| {
            c.execute(
                "INSERT INTO drafts (account_id, id, draft, quote, server_id, updated_at, dirty, threading, formats)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![
                    account_id,
                    draft.id,
                    json,
                    quote,
                    draft.server_id,
                    draft.updated_at,
                    dirty,
                    threading,
                    formats
                ],
            )?;
            Ok(())
        })
    }

    /// The user's edit. Returns the draft as stored.
    pub fn draft_save(&self, account_id: &str, draft: &Draft, now: i64) -> Result<Draft> {
        self.write(|c| {
            let w = Write { state: DraftState::Draft, send_at: None, send_error: None };
            write_user_draft(c, account_id, draft, now, w)?;
            Ok(load(c, account_id, &draft.id)?.expect("just written").draft)
        })
    }

    /// Stores the draft as handed over for sending at `send_at`. One that is already on its way
    /// stays as it is and its send is returned: a second tap must not move the time.
    pub fn draft_send(&self, account_id: &str, draft: &Draft, send_at: i64, now: i64) -> Result<PendingSend> {
        self.write(|c| {
            if let Some(row) = load(c, account_id, &draft.id)? {
                if !row.discarded && row.state != DraftState::Draft {
                    return Ok(pending(&row));
                }
            }
            let w = Write { state: DraftState::Sending, send_at: Some(send_at), send_error: Some(None) };
            write_user_draft(c, account_id, draft, now, w)?;
            Ok(pending(&load(c, account_id, &draft.id)?.expect("just written")))
        })
    }

    /// Like [`Store::draft_send`] for a message that is signed or encrypted: `raw` is the finished
    /// message, stored in the same statement that makes the row `sending`, so no row is ever on its
    /// way without them. A message that is on its way already stays as it is (a second tap).
    pub fn draft_send_protected(
        &self,
        account_id: &str,
        draft: &Draft,
        raw: &[u8],
        send_at: i64,
        now: i64,
    ) -> Result<PendingSend> {
        self.write(|c| {
            if let Some(row) = load(c, account_id, &draft.id)? {
                if !row.discarded && row.state != DraftState::Draft {
                    return Ok(pending(&row));
                }
            }
            let w = Write { state: DraftState::Sending, send_at: Some(send_at), send_error: Some(None) };
            write_user_draft(c, account_id, draft, now, w)?;
            c.execute(
                "UPDATE drafts SET raw = ?3 WHERE account_id = ?1 AND id = ?2",
                params![account_id, draft.id, raw],
            )?;
            Ok(pending(&load(c, account_id, &draft.id)?.expect("just written")))
        })
    }

    /// The finished message of a protected row.
    pub fn draft_raw(&self, account_id: &str, id: &str) -> Result<Option<Vec<u8>>> {
        self.read(|c| {
            Ok(c.query_row("SELECT raw FROM drafts WHERE account_id = ?1 AND id = ?2", [account_id, id], |r| {
                r.get::<_, Option<Vec<u8>>>(0)
            })
            .optional()?
            .flatten())
        })
    }

    /// A draft that is not thrown away, in any state.
    pub fn draft_get(&self, account_id: &str, id: &str) -> Result<Option<DraftRow>> {
        self.read(|c| Ok(load(c, account_id, id)?.filter(|row| !row.discarded)))
    }

    /// The server copy of a draft that is not thrown away: the draft that was opened from it.
    pub fn draft_by_server_id(&self, account_id: &str, server_id: &str) -> Result<Option<Draft>> {
        self.read(|c| {
            let sql =
                format!("SELECT {COLUMNS} FROM drafts WHERE account_id = ?1 AND server_id = ?2 AND discarded = 0");
            Ok(c.query_row(&sql, [account_id, server_id], from_row).optional()?.flatten().map(|row| row.draft))
        })
    }

    /// The row whose server copy is `server_id`, in any state, thrown away or not: one that is not
    /// thrown away first, as it is the user's current draft.
    pub fn draft_row_by_copy(&self, account_id: &str, server_id: &str) -> Result<Option<DraftRow>> {
        self.read(|c| {
            let sql = format!(
                "SELECT {COLUMNS} FROM drafts WHERE account_id = ?1 AND server_id = ?2 ORDER BY discarded, updated_at DESC, id LIMIT 1"
            );
            Ok(c.query_row(&sql, [account_id, server_id], from_row).optional()?.flatten())
        })
    }

    /// The drafts that are not waiting to be sent, newest first.
    pub fn drafts_list(&self, account_id: &str) -> Result<Vec<Draft>> {
        self.read(|c| {
            let rows = load_all(c, account_id, "state = 'draft' AND discarded = 0", "updated_at DESC, id")?;
            Ok(rows.into_iter().map(|row| row.draft).collect())
        })
    }

    /// The server copies of the messages the server holds back for the undo window, or whose
    /// hand-over is not settled: what a list of scheduled messages leaves out.
    pub fn held_copy_ids(&self, account_id: &str) -> Result<Vec<String>> {
        self.read(|c| {
            let rows = load_all(c, account_id, "state IN ('held', 'submitting') AND discarded = 0", "id")?;
            Ok(rows.into_iter().filter_map(|row| row.draft.server_id).collect())
        })
    }

    /// The server copies of messages whose send is not settled (held, submitted or being
    /// scheduled): their submission records are the proof that they were sent, so they are not
    /// removed to make room.
    pub fn unsettled_copy_ids(&self, account_id: &str) -> Result<Vec<String>> {
        self.read(|c| {
            let rows = load_all(
                c,
                account_id,
                "state IN ('held', 'submitting', 'schedule_submitting') AND discarded = 0",
                "id",
            )?;
            Ok(rows.into_iter().filter_map(|row| row.draft.server_id).collect())
        })
    }

    /// Whether a message that is waiting to go (held back here or by the server, or being
    /// scheduled) is sent as this identity.
    pub fn identity_in_use(&self, account_id: &str, identity_id: &str) -> Result<bool> {
        let now = unix_now();
        self.read(|c| {
            let rows = load_all(c, account_id, "state != 'draft' AND discarded = 0", "id")?;
            Ok(rows.iter().any(|row| {
                let waiting = row.state != DraftState::Held || row.send_at.is_some_and(|at| at > now);
                waiting && row.draft.identity_id == identity_id
            }))
        })
    }

    /// The messages that are held back or on their way, in the order they leave.
    pub fn pending_sends(&self, account_id: &str) -> Result<Vec<PendingSend>> {
        let now = unix_now();
        self.read(|c| {
            let rows = load_all(c, account_id, "state != 'draft' AND discarded = 0", "send_at, id")?;
            // A message being scheduled is not waiting yet, and one the server held back whose
            // time has come is on its way, not waiting.
            // One the user asked to take back waits until it is.
            let waiting = |row: &&DraftRow| match row.state {
                DraftState::Scheduling | DraftState::ScheduleSubmitting => false,
                DraftState::Held => row.take_back || row.send_at.is_some_and(|at| at > now),
                _ => true,
            };
            Ok(rows.iter().filter(waiting).map(|row| self.pending_now(account_id, row, now)).collect())
        })
    }

    /// [`pending`], with the time until which it is not known whether the server has it.
    fn pending_now(&self, account_id: &str, row: &DraftRow, now: i64) -> PendingSend {
        let mut out = pending(row);
        if row.state == DraftState::Submitting {
            if let Some(left) = self.submit_quiet_left(account_id, &row.draft.id) {
                out.unsure_until = now + left.as_secs() as i64 + 1;
            }
        }
        out
    }

    /// Throws a draft away: it is gone from every list at once and the pass removes its server
    /// copy and then the row. A draft that does not exist is already gone. One whose send
    /// request is under way cannot be stopped.
    pub fn draft_discard(&self, account_id: &str, id: &str) -> Result<()> {
        self.write(|c| {
            match load(c, account_id, id)? {
                Some(row)
                    if matches!(
                        row.state,
                        DraftState::Submitting | DraftState::Scheduling | DraftState::ScheduleSubmitting
                    ) =>
                {
                    return Err(Error::invalid("this message is already being sent"));
                }
                Some(_) => {
                    c.execute("UPDATE drafts SET discarded = 1 WHERE account_id = ?1 AND id = ?2", [account_id, id])?;
                }
                None => {}
            }
            Ok(())
        })
    }

    /// Throws away a draft the assistant saved, only while it is a plain draft (never a message
    /// being sent or held back) and `same` says it is still as saved. The check and the update
    /// are one write: the update names the state and the edit count that were checked.
    pub fn draft_discard_if(&self, account_id: &str, id: &str, same: &dyn Fn(&Draft) -> bool) -> Result<()> {
        self.write(|c| {
            let Some(row) = load(c, account_id, id)? else {
                return Err(Error::invalid("the draft is gone: sent or thrown away"));
            };
            if row.discarded {
                return Err(Error::invalid("the draft is gone: sent or thrown away"));
            }
            if row.state != DraftState::Draft {
                return Err(Error::invalid("the draft is being sent; it is kept"));
            }
            if !same(&row.draft) {
                return Err(Error::invalid("the draft was changed since it was saved; it is kept"));
            }
            let done = c.execute(
                "UPDATE drafts SET discarded = 1 WHERE account_id = ?1 AND id = ?2 AND state = 'draft' AND rev = ?3                  AND discarded = 0",
                rusqlite::params![account_id, id, row.rev],
            )?;
            match done {
                1 => Ok(()),
                _ => Err(Error::invalid("the draft was changed since it was saved; it is kept")),
            }
        })
    }

    /// Takes a held-back message back as a draft. Only while it is still held back; the update
    /// is one statement, so it and the pass starting the send cannot both win.
    pub fn draft_undo_send(&self, account_id: &str, id: &str) -> Result<Draft> {
        self.write(|c| {
            let changed = c.execute(
                "UPDATE drafts SET state = 'draft', send_at = NULL, raw = NULL
                 WHERE account_id = ?1 AND id = ?2 AND state = 'sending' AND discarded = 0",
                [account_id, id],
            )?;
            if changed == 0 {
                return Err(Error::invalid("this message cannot be taken back: it was sent, or is not being sent"));
            }
            Ok(load(c, account_id, id)?.expect("just updated").draft)
        })
    }

    /// Adds an uploaded file to a draft that is still being written.
    pub fn draft_add_attachment(&self, account_id: &str, id: &str, file: Attachment, now: i64) -> Result<Draft> {
        self.draft_add_attachments(account_id, id, &[file], now, false)
    }

    /// Adds `files` to a draft that is still being written. With `dedup_blob`, skips any file whose
    /// `blob_id` is already on the draft so repeated taps never duplicate an original attachment.
    pub fn draft_add_attachments(
        &self,
        account_id: &str,
        id: &str,
        files: &[Attachment],
        now: i64,
        dedup_blob: bool,
    ) -> Result<Draft> {
        self.write(|c| {
            let row =
                load(c, account_id, id)?.filter(|row| !row.discarded).ok_or_else(|| Error::invalid("no such draft"))?;
            let mut draft = row.draft;
            let mut added = false;
            for file in files {
                if dedup_blob && draft.attachments.iter().any(|existing| existing.blob_id == file.blob_id) {
                    continue;
                }
                draft.attachments.push(file.clone());
                added = true;
            }
            if !added {
                return Ok(draft);
            }
            let w = Write { state: DraftState::Draft, send_at: None, send_error: None };
            write_user_draft(c, account_id, &draft, now, w)?;
            Ok(load(c, account_id, id)?.expect("just written").draft)
        })
    }

    // ---- what the pass uses ----

    /// Thrown-away drafts with everything a pass needs to know about them.
    pub fn drafts_discarded_rows(&self, account_id: &str) -> Result<Vec<DraftRow>> {
        self.read(|c| load_all(c, account_id, "discarded = 1", "updated_at, id"))
    }

    /// Thrown-away drafts: `(id, server id)`.
    pub fn drafts_discarded(&self, account_id: &str) -> Result<Vec<(String, Option<String>)>> {
        self.read(|c| {
            let rows = load_all(c, account_id, "discarded = 1", "updated_at, id")?;
            Ok(rows.into_iter().map(|row| (row.draft.id, row.draft.server_id)).collect())
        })
    }

    /// Drafts being written whose server copy is not current, oldest edit first.
    pub fn drafts_to_save(&self, account_id: &str) -> Result<Vec<DraftRow>> {
        self.read(|c| load_all(c, account_id, "state = 'draft' AND dirty = 1 AND discarded = 0", "updated_at, id"))
    }

    /// Messages to send now: held back and due, or with a send under way that has to be settled.
    pub fn drafts_to_send(&self, account_id: &str, now: i64) -> Result<Vec<DraftRow>> {
        self.read(|c| {
            let due = format!(
                "discarded = 0 AND (state IN ('submitting', 'scheduling', 'schedule_submitting')
                 OR (state IN ('sending', 'held') AND send_at <= {now}) OR (state = 'held' AND take_back = 1))"
            );
            load_all(c, account_id, &due, "send_at, id")
        })
    }

    pub fn draft_delete(&self, account_id: &str, id: &str) -> Result<()> {
        self.write(|c| {
            c.execute("DELETE FROM drafts WHERE account_id = ?1 AND id = ?2", [account_id, id])?;
            Ok(())
        })
    }

    /// A server copy was made. It is remembered whatever happened to the row meanwhile; the row
    /// counts as saved only when it was not edited since `rev` was read.
    pub fn draft_saved(&self, account_id: &str, id: &str, server_id: &str, rev: i64) -> Result<()> {
        self.write(|c| {
            c.execute(
                "UPDATE drafts SET server_id = ?3, dirty = CASE WHEN rev = ?4 THEN 0 ELSE dirty END
                 WHERE account_id = ?1 AND id = ?2",
                params![account_id, id, server_id, rev],
            )?;
            Ok(())
        })
    }

    /// The server will not take a copy of this version of the draft. The text is safe here, so
    /// the row counts as saved until the user changes it, and the pass does not try again.
    pub fn draft_give_up(&self, account_id: &str, id: &str, rev: i64) -> Result<()> {
        self.write(|c| {
            c.execute(
                "UPDATE drafts SET dirty = 0 WHERE account_id = ?1 AND id = ?2 AND rev = ?3",
                params![account_id, id, rev],
            )?;
            Ok(())
        })
    }

    /// The server's copy is gone: the next save makes a new one, and a send under way starts
    /// again from the beginning.
    pub fn draft_copy_lost(&self, account_id: &str, id: &str) -> Result<()> {
        self.write(|c| {
            c.execute(
                "UPDATE drafts SET server_id = NULL, dirty = 1,
                     state = CASE state WHEN 'submitting' THEN 'sending' WHEN 'schedule_submitting' THEN 'draft'
                                        ELSE state END
                 WHERE account_id = ?1 AND id = ?2",
                [account_id, id],
            )?;
            Ok(())
        })
    }

    /// Replaces what the draft quotes of the original (see [`DraftQuote`]), after a copy was made
    /// without pictures the server no longer had.
    pub fn draft_set_quote(&self, account_id: &str, id: &str, quote: Option<&DraftQuote>) -> Result<()> {
        let json = quote.map(serde_json::to_string).transpose().map_err(json_error)?;
        self.write(|c| {
            c.execute("UPDATE drafts SET quote = ?3 WHERE account_id = ?1 AND id = ?2", params![account_id, id, json])?;
            Ok(())
        })
    }

    pub fn draft_set_threading(&self, account_id: &str, id: &str, threading: &Threading) -> Result<()> {
        let json = serde_json::to_string(threading).map_err(json_error)?;
        self.write(|c| {
            c.execute(
                "UPDATE drafts SET threading = ?3 WHERE account_id = ?1 AND id = ?2",
                params![account_id, id, json],
            )?;
            Ok(())
        })
    }

    /// Marks the send as started. False when it was taken back, or is already under way.
    pub fn draft_begin_submit(&self, account_id: &str, id: &str, rev: i64, copy: &str) -> Result<bool> {
        self.draft_begin_submit_at(account_id, id, rev, copy, None)
    }

    /// [`Store::draft_begin_submit`], and when `send_at` is given the row's time becomes it in the
    /// same statement: the time the server is about to be asked to hold the message until, so
    /// that a row whose answer is lost already says when the message leaves.
    pub fn draft_begin_submit_at(
        &self,
        account_id: &str,
        id: &str,
        rev: i64,
        copy: &str,
        send_at: Option<i64>,
    ) -> Result<bool> {
        self.write(|c| {
            // Only the very version the pass read and copied: an undo, an edit and a new send
            // made while the copy was on its way must not get the old text sent.
            let changed = c.execute(
                "UPDATE drafts SET state = 'submitting', send_at = COALESCE(?5, send_at)
                 WHERE account_id = ?1 AND id = ?2 AND state = 'sending' AND discarded = 0
                   AND rev = ?3 AND dirty = 0 AND server_id = ?4",
                params![account_id, id, rev, copy, send_at],
            )?;
            Ok(changed > 0)
        })
    }

    /// A message the user's send could not hand to the server waits here until `send_at`. Only a
    /// row that is still just sent: one whose send is under way or held keeps its time.
    pub fn draft_wait_here(&self, account_id: &str, id: &str, send_at: i64) -> Result<()> {
        self.write(|c| {
            c.execute(
                "UPDATE drafts SET send_at = ?3
                 WHERE account_id = ?1 AND id = ?2 AND state = 'sending' AND discarded = 0",
                params![account_id, id, send_at],
            )?;
            Ok(())
        })
    }

    /// Stores the draft as handed over to be scheduled for `send_at`. Only a draft that is being
    /// written can be: anything else is on its way already.
    pub fn draft_schedule(&self, account_id: &str, draft: &Draft, send_at: i64, now: i64) -> Result<()> {
        self.write(|c| {
            let w = Write { state: DraftState::Scheduling, send_at: Some(send_at), send_error: Some(None) };
            write_user_draft(c, account_id, draft, now, w)
        })
    }

    /// [`Store::draft_schedule`] for a signed or encrypted message, with its finished bytes.
    pub fn draft_schedule_protected(
        &self,
        account_id: &str,
        draft: &Draft,
        raw: &[u8],
        send_at: i64,
        now: i64,
    ) -> Result<()> {
        self.write(|c| {
            let w = Write { state: DraftState::Scheduling, send_at: Some(send_at), send_error: Some(None) };
            write_user_draft(c, account_id, draft, now, w)?;
            c.execute(
                "UPDATE drafts SET raw = ?3 WHERE account_id = ?1 AND id = ?2",
                params![account_id, draft.id, raw],
            )?;
            Ok(())
        })
    }

    /// Marks the scheduling request as started. False when the row is not the version that was
    /// copied (or was thrown away meanwhile).
    pub fn draft_begin_schedule(&self, account_id: &str, id: &str, rev: i64, copy: &str) -> Result<bool> {
        self.write(|c| {
            let changed = c.execute(
                "UPDATE drafts SET state = 'schedule_submitting'
                 WHERE account_id = ?1 AND id = ?2 AND state = 'scheduling' AND discarded = 0
                   AND rev = ?3 AND dirty = 0 AND server_id = ?4",
                params![account_id, id, rev, copy],
            )?;
            Ok(changed > 0)
        })
    }

    /// The server holds the message back now: the row waits for its time (it can still be
    /// taken back until then).
    pub fn draft_held(&self, account_id: &str, id: &str) -> Result<()> {
        self.write(|c| {
            c.execute(
                "UPDATE drafts SET state = 'held' WHERE account_id = ?1 AND id = ?2 AND state = 'submitting'",
                [account_id, id],
            )?;
            Ok(())
        })
    }

    /// A message that was being scheduled is a draft again (nothing was sent).
    pub fn draft_revert(&self, account_id: &str, id: &str) -> Result<()> {
        self.write(|c| {
            c.execute(
                "UPDATE drafts SET state = 'draft', send_at = NULL, raw = NULL, take_back = 0
                 WHERE account_id = ?1 AND id = ?2 AND state IN ('scheduling', 'schedule_submitting')",
                [account_id, id],
            )?;
            Ok(())
        })
    }

    /// A message the server held back (or whose send was under way) is a draft again after the
    /// server let go of it. `dirty` says whether the server's copy has to be made again.
    /// Returns the draft; `None` when the row is not in such a state.
    pub fn draft_back(&self, account_id: &str, id: &str, dirty: bool) -> Result<Option<Draft>> {
        self.write(|c| {
            let changed = c.execute(
                // A protected message's copy on the server is the finished one, not a draft the user can
                // edit: it is always made again from the text (and removed, if it must not be kept).
                "UPDATE drafts SET state = 'draft', send_at = NULL, dirty = CASE WHEN raw IS NOT NULL THEN 1 ELSE ?3 END,
                     raw = NULL, take_back = 0
                 WHERE account_id = ?1 AND id = ?2 AND state IN ('held', 'submitting') AND discarded = 0",
                params![account_id, id, dirty],
            )?;
            if changed == 0 {
                return Ok(None);
            }
            Ok(load(c, account_id, id)?.map(|row| row.draft))
        })
    }

    /// The user asked to take back a message whose fate is not known yet (its hand-over got no
    /// answer, or the server could not be asked): the passes take it back once it is, and say how
    /// it went ([`Store::undo_report`]). False when the row is not such a message.
    pub fn draft_want_back(&self, account_id: &str, id: &str) -> Result<bool> {
        self.write(|c| {
            let changed = c.execute(
                "UPDATE drafts SET take_back = 1
                 WHERE account_id = ?1 AND id = ?2 AND state IN ('submitting', 'held') AND discarded = 0",
                [account_id, id],
            )?;
            Ok(changed > 0)
        })
    }

    /// Keeps how a take-back the user asked for ended (see [`Store::draft_want_back`]), for the app
    /// to say: `taken_back` when the message is a draft again, else it had gone out.
    pub fn undo_report(&self, account_id: &str, draft_id: &str, subject: &str, taken_back: bool) -> Result<()> {
        let value = serde_json::json!({ "subject": subject, "taken_back": taken_back }).to_string();
        self.kv_set(account_id, &format!("{UNDO_REPORT}{draft_id}"), &value)
    }

    /// The reports of [`Store::undo_report`] not yet taken, which are forgotten now.
    pub fn undo_reports_take(&self, account_id: &str) -> Result<Vec<UndoReport>> {
        let mut out = Vec::new();
        for key in self.kv_keys_with_prefix(account_id, UNDO_REPORT)? {
            let value = self.kv_get(account_id, &key)?.unwrap_or_default();
            self.kv_delete(account_id, &key)?;
            let v: serde_json::Value = serde_json::from_str(&value).unwrap_or_default();
            out.push(UndoReport {
                draft_id: key[UNDO_REPORT.len()..].to_string(),
                subject: v["subject"].as_str().unwrap_or_default().to_string(),
                taken_back: v["taken_back"].as_bool().unwrap_or(false),
            });
        }
        Ok(out)
    }

    /// The server refused the message for good: it is a draft again, with the reason.
    pub fn draft_refused(&self, account_id: &str, id: &str, error: &str) -> Result<()> {
        self.write(|c| {
            c.execute(
                "UPDATE drafts SET state = 'draft', send_at = NULL, send_error = ?3, dirty = 1, raw = NULL, take_back = 0
                 WHERE account_id = ?1 AND id = ?2",
                [account_id, id, error],
            )?;
            Ok(())
        })
    }

    // ---- identities ----

    /// The identities as the server last gave them.
    pub fn identities_list(&self, account_id: &str) -> Result<Vec<Identity>> {
        self.read(|c| {
            let mut stmt = c.prepare("SELECT identity FROM identities WHERE account_id = ?1 ORDER BY position")?;
            let rows = stmt.query_map([account_id], |r| r.get::<_, String>(0))?;
            let mut out = Vec::new();
            for json in rows {
                out.extend(serde_json::from_str(&json?).ok());
            }
            Ok(out)
        })
    }

    pub fn identities_replace(&self, account_id: &str, identities: &[Identity]) -> Result<()> {
        self.write(|c| {
            c.execute("DELETE FROM identities WHERE account_id = ?1", [account_id])?;
            let mut insert =
                c.prepare("INSERT INTO identities (account_id, position, identity) VALUES (?1, ?2, ?3)")?;
            for (position, identity) in identities.iter().enumerate() {
                let json = serde_json::to_string(identity).map_err(json_error)?;
                insert.execute(params![account_id, position as i64, json])?;
            }
            Ok(())
        })
    }

    // ---- address book ----

    /// `(name, address)` in the server's order: the mail addresses of the contact cards (see
    /// `contact_cards_replace`), each address once whatever its case, with the name of its first card.
    pub fn contacts_list(&self, account_id: &str) -> Result<Vec<Address>> {
        self.read(|c| {
            let mut stmt = c.prepare("SELECT name, email FROM contacts WHERE account_id = ?1 ORDER BY position")?;
            let rows = stmt.query_map([account_id], |r| Ok(Address { name: r.get(0)?, email: r.get(1)? }))?;
            Ok(rows.collect::<rusqlite::Result<_>>()?)
        })
    }

    /// The people in the newest `scan` cached messages, as the senders and then the recipients
    /// of each message, newest message first. An address may come more than once.
    pub fn people_in_mail(&self, account_id: &str, scan: u32) -> Result<Vec<Address>> {
        self.read(|c| {
            let mut stmt = c.prepare(
                "SELECT from_name, from_email, to_json FROM messages WHERE account_id = ?1
                 ORDER BY received_at DESC, id DESC LIMIT ?2",
            )?;
            let rows = stmt.query_map(params![account_id, scan], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?))
            })?;
            let mut out = Vec::new();
            for row in rows {
                let (name, email, to_json) = row?;
                if !email.is_empty() {
                    out.push(Address { name, email });
                }
                out.extend(serde_json::from_str::<Vec<Address>>(&to_json).unwrap_or_default());
            }
            Ok(out)
        })
    }

    // ---- the hourly refresh of identities and address book ----

    /// Whether the identities and the address book are due: never fetched in this process, or
    /// not for [`DIRECTORY_EVERY`].
    pub fn directory_due(&self, now: Instant) -> bool {
        directory_due(*self.directory.lock().unwrap_or_else(|e| e.into_inner()), now)
    }

    /// A refresh worked. A failed one is not recorded, so the next pass tries again.
    pub fn directory_done(&self, now: Instant) {
        *self.directory.lock().unwrap_or_else(|e| e.into_inner()) = Some(now);
    }
}

/// How often a running process fetches the identities and the address book again.
pub const DIRECTORY_EVERY: std::time::Duration = std::time::Duration::from_secs(3600);

fn directory_due(last: Option<Instant>, now: Instant) -> bool {
    last.is_none_or(|at| now.saturating_duration_since(at) >= DIRECTORY_EVERY)
}

/// How long a request that creates a submission and got no answer may still be carried out by the
/// server: until then a message whose submission the server does not show is not submitted again
/// (nor given back by an undo). The client gives up on a request after 30 s; this is twice that.
pub const SUBMIT_QUIET: Duration = Duration::from_secs(60);

/// The key prefix (in the account's key/value table) of the reports of [`Store::undo_report`].
const UNDO_REPORT: &str = "undo_report:";

/// The submissions this process asked for whose answer did not come, by `<account>/<draft id>`.
/// Kept in memory: after a restart every row still `submitting` counts as asked for when the store
/// was opened, since a request of the process before may still be on its way.
pub(super) struct OpenSubmits {
    opened: Instant,
    asked: HashMap<String, Instant>,
    answered: HashSet<String>,
    /// The soonest a pass that waited for one of them can go on (see [`Store::submit_deferring`]).
    deferred: Option<Instant>,
    /// The live loop took `deferred` for a pass that has not looked yet (see [`Store::submit_deferred_take`]).
    owed: bool,
}

impl OpenSubmits {
    pub(super) fn new() -> Self {
        OpenSubmits {
            opened: Instant::now(),
            asked: HashMap::new(),
            answered: HashSet::new(),
            deferred: None,
            owed: false,
        }
    }

    /// How much is left of the quiet time of `key`; `None` when none is.
    fn quiet_left(&self, key: &str) -> Option<Duration> {
        if self.answered.contains(key) {
            return None;
        }
        let since = self.asked.get(key).copied().unwrap_or(self.opened);
        SUBMIT_QUIET.checked_sub(since.elapsed()).filter(|left| !left.is_zero())
    }
}

fn submit_key(account_id: &str, id: &str) -> String {
    format!("{account_id}/{id}")
}

impl Store {
    /// A request that creates the submission of this draft is about to go out.
    pub fn submit_asked(&self, account_id: &str, id: &str) {
        let key = submit_key(account_id, id);
        let mut open = self.submits.lock().unwrap_or_else(|e| e.into_inner());
        open.answered.remove(&key);
        open.asked.insert(key, Instant::now());
    }

    /// The server answered the request of [`Store::submit_asked`]: what it did is what it says.
    pub fn submit_answered(&self, account_id: &str, id: &str) {
        let key = submit_key(account_id, id);
        let mut open = self.submits.lock().unwrap_or_else(|e| e.into_inner());
        open.asked.remove(&key);
        open.answered.insert(key);
    }

    /// Whether a request that creates this draft's submission may still be carried out by the
    /// server: asked without an answer less than [`SUBMIT_QUIET`] ago (or before this process).
    pub fn submit_may_be_on_its_way(&self, account_id: &str, id: &str) -> bool {
        self.submit_quiet_left(account_id, id).is_some()
    }

    /// How long a request that creates this draft's submission may still be carried out by the
    /// server (see [`Store::submit_may_be_on_its_way`]); `None` when it cannot be any more.
    pub fn submit_quiet_left(&self, account_id: &str, id: &str) -> Option<Duration> {
        self.submits.lock().unwrap_or_else(|e| e.into_inner()).quiet_left(&submit_key(account_id, id))
    }

    /// A pass waits for this draft's quiet time: the soonest it can go on is remembered, so that the
    /// live connection runs a pass then ([`Store::submit_deferred_until`]).
    pub fn submit_deferring(&self, account_id: &str, id: &str) {
        let mut open = self.submits.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(left) = open.quiet_left(&submit_key(account_id, id)) {
            let at = Instant::now() + left + Duration::from_secs(1);
            open.deferred = Some(open.deferred.map_or(at, |d| d.min(at)));
        }
    }

    /// The pass that is starting looks again at whatever it waited for (and waits again if need be).
    pub fn submit_deferred_clear(&self) {
        let mut open = self.submits.lock().unwrap_or_else(|e| e.into_inner());
        open.deferred = None;
        open.owed = false;
    }

    /// The live loop wakes for [`Store::submit_deferred_until`] and runs a pass: the time is taken, so
    /// that one wake gives one pass.
    pub fn submit_deferred_take(&self) {
        let mut open = self.submits.lock().unwrap_or_else(|e| e.into_inner());
        if open.deferred.take().is_some() {
            open.owed = true;
        }
    }

    /// The pass a wake was for could not look (a call of the user holds the send lock): one more wake
    /// a second later, so the wait is not lost and passes do not run back to back.
    pub fn submit_deferred_still_owed(&self) {
        let mut open = self.submits.lock().unwrap_or_else(|e| e.into_inner());
        if std::mem::take(&mut open.owed) {
            let at = Instant::now() + Duration::from_secs(1);
            open.deferred = Some(open.deferred.map_or(at, |d| d.min(at)));
        }
    }

    /// When a pass that waited for a quiet time can go on; `None` when none waits.
    pub fn submit_deferred_until(&self) -> Option<Instant> {
        self.submits.lock().unwrap_or_else(|e| e.into_inner()).deferred
    }

    /// For tests: as if [`SUBMIT_QUIET`] had passed since every request asked so far.
    #[cfg(any(test, feature = "test-hooks"))]
    pub fn submit_quiet_passed(&self) {
        let Some(long_ago) = Instant::now().checked_sub(SUBMIT_QUIET) else { return };
        let mut open = self.submits.lock().unwrap_or_else(|e| e.into_inner());
        open.opened = open.opened.min(long_ago);
        open.asked.values_mut().for_each(|at| *at = (*at).min(long_ago));
    }
}

fn unix_now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

fn pending(row: &DraftRow) -> PendingSend {
    PendingSend {
        draft_id: row.draft.id.clone(),
        subject: row.draft.subject.clone(),
        send_at: row.send_at.unwrap_or(0),
        unsure_until: 0,
        taking_back: row.take_back,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn one_wake_for_a_waiting_pass_gives_one_pass_and_a_busy_send_lock_does_not_lose_it() {
        let st = Store::open_in_memory().unwrap();
        assert_eq!(st.submit_deferred_until(), None);
        st.submit_asked("a", "d1");
        st.submit_deferring("a", "d1");
        let at = st.submit_deferred_until().expect("a pass waits for the quiet time");
        assert!(at > Instant::now() + SUBMIT_QUIET - Duration::from_secs(5));
        // The live loop wakes: the time is taken, so it does not fire again at once.
        st.submit_deferred_take();
        assert_eq!(st.submit_deferred_until(), None);
        // That pass found the send lock taken: one more wake, a second later, and only one.
        st.submit_deferred_still_owed();
        let again = st.submit_deferred_until().expect("not lost");
        assert!(again > Instant::now() && again <= Instant::now() + Duration::from_secs(1));
        st.submit_deferred_take();
        st.submit_deferred_still_owed();
        st.submit_deferred_still_owed();
        assert!(st.submit_deferred_until().is_some());
        // A pass that looks clears it (and waits again itself if need be); a busy lock with nothing owed adds nothing.
        st.submit_deferred_clear();
        st.submit_deferred_still_owed();
        assert_eq!(st.submit_deferred_until(), None);
    }

    fn draft(id: &str, identity: &str) -> Draft {
        Draft {
            id: id.into(),
            identity_id: identity.into(),
            to: Vec::new(),
            cc: Vec::new(),
            bcc: Vec::new(),
            subject: "S".into(),
            body: String::new(),
            attachments: Vec::new(),
            source_message_id: None,
            is_forward: false,
            server_id: None,
            send_error: None,
            updated_at: 1,
            protection: Default::default(),
            formats: Vec::new(),
            edited: false,
        }
    }

    fn stored(store: &Store, d: &Draft) {
        store
            .save_account(&crate::model::Account {
                id: "a".into(),
                server_url: "u".into(),
                username: "n".into(),
                signed_in_at: 0,
            })
            .unwrap();
        store.draft_insert("a", d, None, false).unwrap();
    }

    #[test]
    fn a_held_message_waits_until_its_time_and_a_scheduling_never_does() {
        let store = Store::open_in_memory().unwrap();
        let (held, sched) = (draft("held", "i1"), draft("sched", "i2"));
        stored(&store, &held);
        store.draft_insert("a", &sched, None, false).unwrap();
        let soon = unix_now() + 100;
        store.draft_send("a", &held, soon, 1).unwrap();
        // The pass starts the send, the server holds it.
        store.draft_saved("a", "held", "copy", 1).unwrap();
        let row = store.draft_get("a", "held").unwrap().unwrap();
        assert!(store.draft_begin_submit("a", "held", row.rev, "copy").unwrap());
        store.draft_held("a", "held").unwrap();
        assert_eq!(store.draft_get("a", "held").unwrap().unwrap().state, DraftState::Held);
        assert_eq!(store.pending_sends("a").unwrap().len(), 1);
        assert_eq!(store.held_copy_ids("a").unwrap(), ["copy"]);
        assert!(store.identity_in_use("a", "i1").unwrap());
        // Not due: the pass leaves it. Due: it is looked at, and no longer waiting.
        assert!(store.drafts_to_send("a", soon - 1).unwrap().is_empty());
        assert_eq!(store.drafts_to_send("a", soon).unwrap().len(), 1);

        // Being scheduled is not waiting, is always looked at, and is a draft again when reverted.
        store.draft_schedule("a", &sched, soon, 1).unwrap();
        assert_eq!(store.pending_sends("a").unwrap().len(), 1, "only the held one");
        assert!(store.identity_in_use("a", "i2").unwrap());
        assert_eq!(store.drafts_to_send("a", 0).unwrap().len(), 1);
        store.draft_revert("a", "sched").unwrap();
        let back = store.draft_get("a", "sched").unwrap().unwrap();
        assert_eq!((back.state, back.send_at), (DraftState::Draft, None));
        assert!(!store.identity_in_use("a", "i2").unwrap());

        // A held message the user takes back is a draft that may need a new copy.
        let again = store.draft_back("a", "held", true).unwrap().unwrap();
        assert_eq!(again.id, "held");
        assert!(store.draft_get("a", "held").unwrap().unwrap().dirty);
        assert!(store.draft_back("a", "held", false).unwrap().is_none(), "not held any more");
    }

    #[test]
    fn the_directory_is_due_first_and_then_hourly() {
        let start = Instant::now();
        assert!(directory_due(None, start));
        assert!(!directory_due(Some(start), start + Duration::from_secs(3599)));
        assert!(directory_due(Some(start), start + DIRECTORY_EVERY));
    }

    #[test]
    fn draft_edited_tracks_whether_any_edit_was_saved() {
        let store = Store::open_in_memory().unwrap();
        let d = draft("d1", "i1");
        stored(&store, &d);
        assert!(!store.draft_get("a", "d1").unwrap().unwrap().draft.edited);
        let saved = store.draft_save("a", &d, 2).unwrap();
        assert!(saved.edited);
        assert!(store.draft_get("a", "d1").unwrap().unwrap().draft.edited);
        // Sending and taking back keeps `edited` true.
        store.draft_send("a", &saved, 100, 3).unwrap();
        let undone = store.draft_undo_send("a", "d1").unwrap();
        assert!(undone.edited);
    }
}
