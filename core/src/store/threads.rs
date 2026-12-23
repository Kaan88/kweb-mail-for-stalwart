//! Conversation lists, a thread's messages and search over the cached headers.

use super::messages::{query_headers, COLUMNS};
use super::Store;
use crate::model::{ListFilter, MessageHeader, ThreadRow};
use crate::Result;
use rusqlite::params;
use std::collections::HashMap;

/// The cached messages of a set of mailboxes (a message in several of them counts once) with the
/// key of their thread (a message without a thread id is its own thread). Takes `?1` = account id
/// and `?2` = the mailbox ids as a JSON array.
const CANDIDATES: &str = "
    candidates AS (
        SELECT m.id, m.from_name, m.from_email, m.received_at, m.is_unread, m.is_flagged, m.has_attachment,
               EXISTS (SELECT 1 FROM message_keywords k WHERE k.account_id = m.account_id AND k.message_id = m.id AND k.keyword = '$answered') AS is_answered,
               EXISTS (SELECT 1 FROM message_keywords k WHERE k.account_id = m.account_id AND k.message_id = m.id AND k.keyword = '$forwarded') AS is_forwarded,
               CASE WHEN m.thread_id = '' THEN 'm:' || m.id ELSE 't:' || m.thread_id END AS k
        FROM messages m
        WHERE m.account_id = ?1 AND EXISTS (
            SELECT 1 FROM message_mailboxes mm
            WHERE mm.account_id = m.account_id AND mm.message_id = m.id
              AND mm.mailbox_id IN (SELECT value FROM json_each(?2)))
    )";

/// Where the set's window ends: the latest end among its mailboxes (the list is gap-free only
/// from there on); the smallest number when every mailbox of the set is cached whole.
const WINDOW: &str = "COALESCE(
    (SELECT MAX(w.oldest) FROM mailbox_windows w
     WHERE w.account_id = ?1 AND w.mailbox_id IN (SELECT value FROM json_each(?2))), -9223372036854775808)";

fn filter_code(filter: ListFilter) -> u32 {
    match filter {
        ListFilter::All => 0,
        ListFilter::Unread => 1,
        ListFilter::Flagged => 2,
        ListFilter::Attachments => 3,
    }
}

/// What one thread of the page is made of, from the members query.
#[derive(Default)]
struct Members {
    message_ids: Vec<String>,
    senders: Vec<String>,
}

/// How many cached rows an offline search with a sender is read through before the sender is matched.
const SENDER_PREREAD: u32 = 5000;

/// Escapes `%`, `_` and `\` so the text is matched literally by `LIKE ... ESCAPE '\'`.
fn like_pattern(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('%');
    for c in text.chars() {
        if matches!(c, '%' | '_' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('%');
    out
}

impl Store {
    /// The conversations of a mailbox, newest first by their newest message (ties by id, so
    /// paging is stable). A conversation is listed when its newest message is inside the
    /// mailbox's window: older ones would leave gaps in the list. A listed row is made of every
    /// cached message of the thread in this mailbox, also those older than the window, so an
    /// action on the row reaches all of them. `filter` is applied to the whole thread before
    /// `limit` and `offset`.
    pub fn list_threads(
        &self,
        account_id: &str,
        mailbox_id: &str,
        filter: ListFilter,
        limit: u32,
        offset: u32,
    ) -> Result<Vec<ThreadRow>> {
        self.list_threads_in(account_id, &[mailbox_id.to_string()], filter, limit, offset)
    }

    /// Like [`Store::list_threads`] for the mail of several mailboxes at once (a folder and the
    /// folders inside it): a message in more than one of them is listed once, and the list
    /// reaches back as far as every one of the mailboxes is cached without gaps.
    pub fn list_threads_in(
        &self,
        account_id: &str,
        mailbox_ids: &[String],
        filter: ListFilter,
        limit: u32,
        offset: u32,
    ) -> Result<Vec<ThreadRow>> {
        let mailbox_id = serde_json::to_string(mailbox_ids).map_err(|e| crate::Error::store(e.to_string()))?;
        let mailbox_id = mailbox_id.as_str();
        self.read(|c| {
            // The newest message of each thread of the page, and what the whole thread adds up to.
            let page_sql = format!(
                "WITH {CANDIDATES},
                 ranked AS (
                    SELECT k, id, received_at,
                           ROW_NUMBER() OVER (PARTITION BY k ORDER BY received_at DESC, id DESC) AS rn,
                           SUM(is_unread) OVER (PARTITION BY k) AS unread,
                           MAX(is_flagged) OVER (PARTITION BY k) AS flagged,
                           MAX(has_attachment) OVER (PARTITION BY k) AS attached,
                           MAX(is_answered) OVER (PARTITION BY k) AS answered,
                           MAX(is_forwarded) OVER (PARTITION BY k) AS forwarded
                    FROM candidates
                 )
                 SELECT k, id, unread, flagged, attached, answered, forwarded FROM ranked
                 WHERE rn = 1 AND received_at >= {WINDOW} AND CASE ?3 WHEN 1 THEN unread > 0 WHEN 2 THEN flagged = 1
                                          WHEN 3 THEN attached = 1 ELSE 1 END
                 ORDER BY received_at DESC, id DESC LIMIT ?4 OFFSET ?5"
            );
            type PageRow = (String, String, u32, bool, bool, bool, bool);
            let page: Vec<PageRow> = c
                .prepare(&page_sql)?
                .query_map(params![account_id, mailbox_id, filter_code(filter), limit, offset], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?))
                })?
                .collect::<rusqlite::Result<_>>()?;
            if page.is_empty() {
                return Ok(Vec::new());
            }

            let keys = serde_json::to_string(&page.iter().map(|p| &p.0).collect::<Vec<_>>())
                .map_err(|e| crate::Error::store(e.to_string()))?;
            let newest_ids = serde_json::to_string(&page.iter().map(|p| &p.1).collect::<Vec<_>>())
                .map_err(|e| crate::Error::store(e.to_string()))?;

            // Every member of those threads, oldest first.
            let members_sql = format!(
                "WITH {CANDIDATES}
                 SELECT k, id, from_name, from_email FROM candidates
                 WHERE k IN (SELECT value FROM json_each(?3)) ORDER BY received_at, id"
            );
            let member_rows: Vec<(String, String, String, String)> = c
                .prepare(&members_sql)?
                .query_map(params![account_id, mailbox_id, keys], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
                .collect::<rusqlite::Result<_>>()?;
            let nameless: Vec<String> = member_rows
                .iter()
                .filter(|(_, _, name, email)| name.trim().is_empty() && !email.trim().is_empty())
                .map(|(_, _, _, email)| email.clone())
                .collect();
            let contact_names = super::contacts::contact_names_in(c, account_id, &nameless)?;
            let mut members: HashMap<String, Members> = HashMap::new();
            for (key, id, name, email) in member_rows {
                let entry = members.entry(key).or_default();
                entry.message_ids.push(id);
                let sender = if !name.trim().is_empty() {
                    name
                } else {
                    contact_names.get(&email.trim().to_lowercase()).cloned().unwrap_or(email)
                };
                if !sender.is_empty() && !entry.senders.contains(&sender) {
                    entry.senders.push(sender);
                }
            }

            let newest_sql = format!(
                "SELECT {COLUMNS} FROM messages m WHERE m.account_id = ?1 AND m.id IN (SELECT value FROM json_each(?2))"
            );
            let mut newest: HashMap<String, MessageHeader> =
                query_headers(c, &newest_sql, params![account_id, newest_ids], account_id)?
                    .into_iter()
                    .map(|h| (h.id.clone(), h))
                    .collect();

            Ok(page
                .into_iter()
                .filter_map(|(key, id, unread, flagged, attached, answered, forwarded)| {
                    let Members { message_ids, senders } = members.remove(&key)?;
                    Some(ThreadRow {
                        newest: newest.remove(&id)?,
                        message_ids,
                        unread_count: unread,
                        is_flagged: flagged,
                        has_attachment: attached,
                        senders,
                        is_answered: answered,
                        is_forwarded: forwarded,
                    })
                })
                .collect())
        })
    }

    /// Every cached message of a thread, in any mailbox, oldest first. An empty thread id
    /// (a message the server gave none) has no thread: nothing.
    pub fn thread_messages(&self, account_id: &str, thread_id: &str) -> Result<Vec<MessageHeader>> {
        if thread_id.is_empty() {
            return Ok(Vec::new());
        }
        self.read(|c| {
            let sql = format!(
                "SELECT {COLUMNS} FROM messages m WHERE m.account_id = ?1 AND m.thread_id = ?2
                 ORDER BY m.received_at, m.id"
            );
            query_headers(c, &sql, [account_id, thread_id], account_id)
        })
    }

    /// Messages whose sender, subject or preview contains `query`, newest first, in one
    /// mailbox or in all. Upper and lower case match only for the letters A to Z (SQLite's
    /// `LIKE`); the server's search is the thorough one.
    pub fn search_messages(
        &self,
        account_id: &str,
        query: &str,
        mailbox_id: Option<&str>,
        limit: u32,
    ) -> Result<Vec<MessageHeader>> {
        self.search_messages_with(account_id, query, &crate::model::SearchFilter::in_mailbox(mailbox_id), limit)
    }

    /// Like [`Store::search_messages`], narrowed by the sender, an attachment, a date and unread.
    pub fn search_messages_with(
        &self,
        account_id: &str,
        query: &str,
        narrow: &crate::model::SearchFilter,
        limit: u32,
    ) -> Result<Vec<MessageHeader>> {
        let folders = (!narrow.mailbox_ids.is_empty())
            .then(|| serde_json::to_string(&narrow.mailbox_ids))
            .transpose()
            .map_err(|e| crate::Error::invalid(e.to_string()))?;
        let after = narrow.after_secs;
        // The sender is matched in Rust (whole words, like the server), so the page is cut afterwards.
        let sql_limit = if narrow.sender().is_some() { SENDER_PREREAD } else { limit };
        let found = self.read(|c| {
            let sql = format!(
                "SELECT {COLUMNS} FROM messages m
                 WHERE m.account_id = ?1
                   AND (?3 IS NULL OR EXISTS (SELECT 1 FROM message_mailboxes mm
                        WHERE mm.account_id = m.account_id AND mm.message_id = m.id
                          AND mm.mailbox_id IN (SELECT value FROM json_each(?3))))
                   AND (m.subject LIKE ?2 ESCAPE '\\' OR m.from_name LIKE ?2 ESCAPE '\\'
                        OR m.from_email LIKE ?2 ESCAPE '\\' OR m.preview LIKE ?2 ESCAPE '\\')
                   AND (?5 = 0 OR m.has_attachment = 1)
                   AND (?6 IS NULL OR m.received_at >= ?6)
                   AND (?7 = 0 OR m.is_unread = 1)
                   AND (?8 IS NULL OR m.received_at < ?8)
                 ORDER BY m.received_at DESC, m.id DESC LIMIT ?4"
            );
            query_headers(
                c,
                &sql,
                params![
                    account_id,
                    like_pattern(query),
                    folders,
                    sql_limit,
                    narrow.has_attachment,
                    after,
                    narrow.unread_only,
                    narrow.before_secs
                ],
                account_id,
            )
        })?;
        Ok(found
            .into_iter()
            .filter(|m| narrow.sender_matches(&m.from_name, &m.from_email))
            .take(limit as usize)
            .collect())
    }
}
