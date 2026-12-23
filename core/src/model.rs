//! The data the core hands out. Plain records: they cross the UniFFI bridge as they are.
//! Times are Unix seconds, UTC.

/// The signed-in account. Phase 1 has one; every table is keyed by `id` so more can follow.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Account {
    /// The JMAP account id.
    pub id: String,
    /// `https://host[:port]` of the Stalwart server.
    pub server_url: String,
    pub username: String,
    /// Mail that arrived before this is never notified.
    pub signed_in_at: i64,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Mailbox {
    pub id: String,
    pub name: String,
    /// JMAP role in lower case: "inbox", "archive", "trash", "drafts", "sent", "junk".
    pub role: Option<String>,
    pub parent_id: Option<String>,
    pub sort_order: u32,
    pub total_emails: u32,
    pub unread_emails: u32,
    /// New mail in this folder notifies. Always true for the Inbox; for any other folder the
    /// user's choice ([`crate::ffi::Core::set_mailbox_notify`]), kept on this device, off at first.
    pub notify: bool,
}

/// One mail address as a header carries it.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, uniffi::Record)]
pub struct Address {
    /// Display name; empty when the header had none.
    pub name: String,
    pub email: String,
}

/// What a message list row and a notification need. No body.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct MessageHeader {
    pub id: String,
    pub thread_id: String,
    pub mailbox_ids: Vec<String>,
    /// Display name of the first sender; empty when the server gave none.
    pub from_name: String,
    pub from_email: String,
    /// The To header: what a row in Sent or Drafts shows in place of the sender.
    pub to: Vec<Address>,
    pub subject: String,
    pub preview: String,
    pub received_at: i64,
    /// No `$seen` keyword.
    pub is_unread: bool,
    /// `$flagged` keyword.
    pub is_flagged: bool,
    pub has_attachment: bool,
    pub size: u64,
    /// `$answered` keyword.
    #[uniffi(default = false)]
    pub is_answered: bool,
    /// `$forwarded` keyword.
    #[uniffi(default = false)]
    pub is_forwarded: bool,
}

/// Something the user did that the server has to hear about. Queued when offline.
#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum Action {
    MarkRead {
        message_id: String,
    },
    MarkUnread {
        message_id: String,
    },
    Archive {
        message_id: String,
    },
    /// Move to Trash.
    Delete {
        message_id: String,
    },
    /// Remove for good. `Delete` on a message that is already in Trash becomes this.
    Destroy {
        message_id: String,
    },
    /// Set the `$flagged` keyword (the star).
    Flag {
        message_id: String,
    },
    Unflag {
        message_id: String,
    },
    /// Move to another mailbox, out of whatever it is in. Also how Archive and Delete are undone
    /// and how mail is marked as spam (the Junk mailbox).
    Move {
        message_id: String,
        mailbox_id: String,
    },
}

/// Which conversations of a mailbox a list shows (the chips above the list).
#[derive(Debug, Clone, Copy, PartialEq, uniffi::Enum)]
pub enum ListFilter {
    All,
    /// Conversations with unread mail in this mailbox.
    Unread,
    Flagged,
    /// Conversations with an attachment.
    Attachments,
}

/// One conversation as a row of a mailbox list. Everything in it is about the messages of the
/// thread that are in that mailbox and in the cache (mail of the thread in other mailboxes,
/// such as the replies in Sent, is not counted here).
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct ThreadRow {
    /// The newest message: its subject, preview and time are the row's.
    pub newest: MessageHeader,
    /// Ids of the messages, oldest first: what a swipe on the row acts on.
    pub message_ids: Vec<String>,
    pub unread_count: u32,
    /// Any of them is flagged.
    pub is_flagged: bool,
    /// Any of them has an attachment.
    pub has_attachment: bool,
    /// The distinct senders, oldest first: display name, or the address when there is none.
    pub senders: Vec<String>,
    /// Any of them has `$answered`.
    #[uniffi(default = false)]
    pub is_answered: bool,
    /// Any of them has `$forwarded`.
    #[uniffi(default = false)]
    pub is_forwarded: bool,
}

/// A file carried by a message.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, uniffi::Record)]
pub struct Attachment {
    /// What [`crate::ffi::Core::download_blob`] takes.
    pub blob_id: String,
    /// File name; empty when the part had none.
    pub name: String,
    pub mime_type: String,
    pub size: u64,
    /// Content-ID without the angle brackets: the HTML refers to it as `cid:<content_id>`.
    pub content_id: Option<String>,
    /// The HTML body shows it itself (it refers to its Content-ID), so it is not listed as a file.
    pub is_inline: bool,
}

/// The parts of a message a list does not need: recipients, text and files. Kept in the cache
/// once fetched, so a message that was opened (or prefetched) can be read offline.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, uniffi::Record)]
pub struct MessageBody {
    pub message_id: String,
    /// The blob of the whole message as it was received (RFC 5322).
    pub blob_id: String,
    pub to: Vec<Address>,
    pub cc: Vec<Address>,
    pub bcc: Vec<Address>,
    pub reply_to: Vec<Address>,
    /// The Date header. `None` when the message has none.
    pub sent_at: Option<i64>,
    /// The HTML version exactly as sent. It is NOT cleaned: the host must show it with scripts
    /// off and must not load remote content unless the user allows it. `None` when the message
    /// has only plain text.
    pub html: Option<String>,
    /// The plain-text version. `None` when the message has only HTML.
    pub text: Option<String>,
    pub attachments: Vec<Attachment>,
    /// The text was longer than the core fetches; the end is missing.
    pub is_truncated: bool,
}

/// What narrows a search besides its words. Every field is optional; an empty filter is "all mail".
#[derive(Debug, Clone, Default, PartialEq, uniffi::Record)]
pub struct SearchFilter {
    /// Only mail in one of these folders (a folder and, when the user shows it so, its subfolders);
    /// empty means all mail.
    pub mailbox_ids: Vec<String>,
    /// Only mail whose sender name or address has these words (blank counts as none). Like the
    /// server's own `from` condition it matches whole words, not parts of a word.
    pub from: Option<String>,
    /// Only mail with a file attached.
    pub has_attachment: bool,
    /// Only mail received at or after this time (seconds).
    pub after_secs: Option<i64>,
    /// Only mail not read yet.
    pub unread_only: bool,
    /// Only mail received before this time (seconds); the app's own search leaves it out, the
    /// assistant's `search_mail` sets it.
    pub before_secs: Option<i64>,
}

impl SearchFilter {
    /// The folder alone, which is what a search without chips asks for.
    pub fn in_mailbox(mailbox_id: Option<&str>) -> Self {
        Self { mailbox_ids: mailbox_id.map(str::to_owned).into_iter().collect(), ..Self::default() }
    }

    /// Whether a sender (name and address) has every word of [`SearchFilter::sender`], the way the
    /// server's `from` condition does (seen on Stalwart 1.1: whole words, any case, the words of an
    /// address split at its punctuation, no folding of accents). No sender condition matches all.
    pub fn sender_matches(&self, name: &str, email: &str) -> bool {
        let Some(wanted) = self.sender() else { return true };
        let words = |text: &str| -> Vec<String> {
            text.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_lowercase).collect()
        };
        let have = [words(name), words(email)].concat();
        words(wanted).iter().all(|w| have.contains(w))
    }

    /// Whether a condition besides the folder narrows the search (a sender, attachments, dates, unread). Such a
    /// search needs no words: the chips alone ask for "unread mail with attachments from last week".
    pub fn narrows(&self) -> bool {
        self.sender().is_some()
            || self.has_attachment
            || self.after_secs.is_some()
            || self.before_secs.is_some()
            || self.unread_only
    }

    /// The sender part, trimmed; None when blank or when it has no word in it (only punctuation,
    /// which the server's search would not find anything with either).
    pub fn sender(&self) -> Option<&str> {
        self.from.as_deref().map(str::trim).filter(|s| s.chars().any(char::is_alphanumeric))
    }
}

/// The answer to a search.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct SearchResult {
    /// Newest first.
    pub messages: Vec<MessageHeader>,
    /// The server could not be reached: these are only the matches among cached headers
    /// (sender, subject, preview), not a search of the whole mailbox.
    pub from_cache: bool,
}

/// An address the server lets the user send as (JMAP Identity).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, uniffi::Record)]
pub struct Identity {
    pub id: String,
    /// The display name that goes with the address; may be empty.
    pub name: String,
    pub email: String,
    /// Plain-text signature; empty when there is none.
    pub signature: String,
    /// The signature in HTML as the server holds it; empty when it has only the text one (or
    /// none). It is drawn only while the draft's plain signature is still `signature`.
    #[serde(default)]
    #[uniffi(default = "")]
    pub html_signature: String,
}

/// What a new draft starts from.
#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum DraftKind {
    /// An empty message.
    New,
    /// An answer to the sender of a message.
    Reply { message_id: String },
    /// An answer to the sender and everyone else on a message, without the user's own address.
    ReplyAll { message_id: String },
    /// A message passed on, with its attachments.
    Forward { message_id: String },
    /// A draft that is in the Drafts mailbox on the server (written here or elsewhere).
    Existing { message_id: String },
}

/// How a stretch of the user's own text is drawn in the HTML part of a message.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, uniffi::Enum)]
pub enum FormatKind {
    Bold,
    Italic,
    Underline,
    /// A link; only http, https and mailto are ever drawn (see `compose::html`).
    Link {
        url: String,
    },
}

/// A stretch of [`Draft::body`] drawn with [`FormatKind`] in the HTML part. `start` and `end`
/// are UTF-16 code units, as Kotlin strings count them.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, uniffi::Record)]
pub struct TextFormat {
    pub start: u32,
    pub end: u32,
    pub kind: FormatKind,
}

/// A message being written. It lives in the cache from the first keystroke, so nothing typed
/// is lost offline or when the app is killed; the core keeps a copy in Drafts on the server.
/// The text is plain text: its formatting is in [`Draft::formats`].
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, uniffi::Record)]
pub struct Draft {
    /// Made by the core; stays the same for the life of the draft.
    pub id: String,
    /// Which [`Identity`] it is sent as.
    pub identity_id: String,
    pub to: Vec<Address>,
    pub cc: Vec<Address>,
    pub bcc: Vec<Address>,
    pub subject: String,
    /// The whole text, the quoted original of a reply included.
    pub body: String,
    pub attachments: Vec<Attachment>,
    /// The message this answers or passes on. Sending marks it answered or forwarded.
    pub source_message_id: Option<String>,
    /// It passes the source on (Forward); otherwise it answers it.
    pub is_forward: bool,
    /// The id of its copy in Drafts on the server; `None` until it has been saved there.
    pub server_id: Option<String>,
    /// Why the last try to send it failed; `None` when it was never sent or the try worked.
    pub send_error: Option<String>,
    pub updated_at: i64,
    /// Whether to sign and to encrypt it when it is sent (M9; only offered while the encryption
    /// feature is on). Drafts written before this existed have neither.
    #[serde(default)]
    pub protection: Protection,
    /// How the user's own text is drawn in the HTML part. Kept in the row beside the draft (the
    /// column of migration 16), not in its JSON: empty for a draft written before formatting.
    #[serde(skip)]
    #[uniffi(default = [])]
    pub formats: Vec<TextFormat>,
    /// Whether any edit has been saved to this draft since it was created (`drafts.rev > 0`).
    /// Kept in the row beside the draft JSON, like `formats`, so it survives screen reopenings
    /// and process death.
    #[serde(skip)]
    #[uniffi(default = false)]
    pub edited: bool,
}

/// What a reply or a forward keeps of the original for its HTML part. Kept beside the draft, not
/// in it: the app never edits it, and it is not part of the draft's record.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct DraftQuote {
    /// The original's HTML as it can be quoted (see `compose::clean`).
    pub html: String,
    /// The plain quote exactly as it was made, so a send can tell whether the user left it.
    pub plain: String,
    /// The original's inline pictures, which its HTML shows by their Content-ID.
    pub inline: Vec<Attachment>,
}

/// What the user asked for on one message: signed, encrypted, or both.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize, uniffi::Record)]
pub struct Protection {
    pub sign: bool,
    pub encrypt: bool,
    /// The text quotes a message that was encrypted (set by the core when it made the reply; never by the user).
    pub quotes_decrypted: bool,
    /// The user agreed to send text quoted from an encrypted message without encrypting it. Without this the core
    /// refuses to send such a message (M9; set only by the user's answer to that question).
    #[serde(default)]
    #[uniffi(default = false)]
    pub plain_confirmed: bool,
}

impl Protection {
    pub fn any(self) -> bool {
        self.sign || self.encrypt
    }
}

/// A message the user sent that the core still holds back, so the send can be undone.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct PendingSend {
    pub draft_id: String,
    pub subject: String,
    /// When it goes to the server.
    pub send_at: i64,
    /// Until this time (Unix seconds) it is not known whether the server has it: its hand-over got
    /// no answer, and the request may still be carried out. Undo stays on offer until then. 0 when
    /// it is known.
    pub unsure_until: i64,
    /// The user asked to take it back while that was not known: it is taken back as soon as it is,
    /// and `Core::undo_reports` says how it went. No Undo is offered again.
    pub taking_back: bool,
}

/// How a take-back that had to wait ended (see [`PendingSend::taking_back`]).
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct UndoReport {
    pub draft_id: String,
    pub subject: String,
    /// It is a draft again; false: it had already gone out.
    pub taken_back: bool,
}

/// How much of one limit of the account is used (JMAP Quota).
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Quota {
    pub name: String,
    /// What is counted: "octets" (bytes) or "count" (objects).
    pub resource: String,
    pub used: u64,
    /// The limit; `None` when the server sets none.
    pub limit: Option<u64>,
}

/// One of the user's calendars.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, uniffi::Record)]
pub struct Calendar {
    pub id: String,
    pub name: String,
    /// A CSS colour as the server has it ("#3a7bd5", "teal"); `None` when it has none.
    pub color: Option<String>,
    pub is_default: bool,
    /// Whether its events are shown (the server's `isVisible`).
    pub is_visible: bool,
    /// The user may add and change events in it.
    pub may_write: bool,
}

/// How often an event comes back.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize, uniffi::Enum)]
pub enum Frequency {
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

/// A repeat rule the app can show and edit. A rule on the server that says more than this
/// (several rules, by-month-day lists, exceptions) is kept as it is and reported as
/// `EventDetail::has_complex_repeat`.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, uniffi::Record)]
pub struct RepeatRule {
    pub frequency: Frequency,
    /// Every n-th day, week, month or year; 1 or more.
    pub interval: u32,
    /// For a weekly rule: the weekdays as "mo", "tu", "we", "th", "fr", "sa", "su". Empty means
    /// the weekday of the start.
    pub by_day: Vec<String>,
    /// The last day it happens, as a local date "2026-12-31"; `None` when it has no end date.
    pub until: Option<String>,
    /// How many times it happens; `None` when it is not limited by count.
    pub count: Option<u32>,
}

/// One entry of the agenda: an event, one occurrence of a repeating event, or a task.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, uniffi::Record)]
pub struct Occurrence {
    pub event_id: String,
    /// Which occurrence of a repeating event this is; `None` for one that does not repeat.
    pub recurrence_id: Option<String>,
    pub calendar_id: String,
    pub title: String,
    pub location: String,
    /// When it starts (a task: when it is due), Unix seconds. For an all-day entry and a
    /// floating time this is that wall-clock time read in the zone the agenda was asked for.
    pub starts_at: i64,
    /// When it ends; equal to `starts_at` for a task or an entry without a length.
    pub ends_at: i64,
    pub all_day: bool,
    pub is_task: bool,
    /// A task that is done.
    pub is_done: bool,
    pub is_recurring: bool,
    /// The user's answer when it is an invitation: "needs-action", "accepted", "tentative",
    /// "declined". `None` when the user is not a participant.
    pub my_status: Option<String>,
}

/// Someone invited to an event.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, uniffi::Record)]
pub struct Participant {
    pub name: String,
    pub email: String,
    /// "needs-action", "accepted", "tentative", "declined".
    pub status: String,
    pub is_organizer: bool,
    pub is_me: bool,
}

/// What the user can set on an event or a task. Times are local to `time_zone`, as JSCalendar
/// has them: the same form whether it is read or written.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, uniffi::Record)]
pub struct EventInput {
    pub calendar_id: String,
    pub title: String,
    pub location: String,
    pub description: String,
    /// Local date-time "2026-11-12T10:00:00" (a task: when it is due). For an all-day entry
    /// the time is "00:00:00".
    pub start: String,
    /// IANA zone of `start`; `None` is a floating time.
    pub time_zone: Option<String>,
    /// Length in seconds; whole days for an all-day entry; 0 for a task.
    pub duration_secs: u64,
    pub all_day: bool,
    pub is_task: bool,
    pub repeat: Option<RepeatRule>,
    /// Reminders, as minutes before the start.
    pub alert_minutes: Vec<u32>,
}

/// A guest an update of a meeting goes to.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct UpdateGuest {
    /// The name the event gives, empty when it gives none.
    pub name: String,
    /// The address, lower case.
    pub address: String,
}

/// One entry to delete in a batch: the whole event, or with `recurrence_id` one occurrence of it.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct EventDeletion {
    pub event_id: String,
    pub recurrence_id: Option<String>,
    /// The guest addresses the user agreed would be told (lower case). If someone else would be told
    /// when the event is read just before deleting, it is left alone and counted as not done.
    pub agreed_guests: Vec<String>,
}

/// What deleting one event came to.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum DeleteOutcome {
    /// The event (or occurrence) was deleted, or was already gone.
    Deleted,
    /// Someone would be told who was not among the agreed addresses: nothing was deleted and
    /// nobody was told. Ask again with these current guests.
    GuestsChanged { guests: Vec<UpdateGuest> },
}

/// What a batch delete did. It stops at the first entry that fails; an entry whose guests changed
/// since the question is left alone and counted in `not_done`.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct DeletedEvents {
    /// What puts back each entry that was deleted without telling guests (opaque; for `restore_events`).
    pub undo: Vec<String>,
    /// How many entries are deleted (one already gone counts).
    pub deleted: u32,
    /// The event ids of the entries that are deleted.
    pub deleted_ids: Vec<String>,
    /// How many entries are not deleted: any skipped because their guests changed, plus the one
    /// that failed and those after it.
    pub not_done: u32,
}

/// How the user stands to an event when deleting it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum DeleteRole {
    /// Nobody else is on it.
    Alone,
    /// The user organises it and others are invited: deleting it tells them.
    Organiser,
    /// The user organises it and others are invited, but it is already over: the server tells nobody.
    OrganiserPast,
    /// Invited by someone else: deleting takes it off the user's own calendar only.
    Guest,
    /// The server could not say.
    Unknown,
}

/// How the user stands to one event (and optionally one occurrence) before deleting it, together
/// with the guests who would be told.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct DeleteInfo {
    /// Role for the whole event (or whole series for a repeating one).
    pub role: DeleteRole,
    /// Guests who would be told when deleting the whole event/series (sorted by address; empty unless `role == Organiser`).
    pub guests: Vec<UpdateGuest>,
    /// When a single occurrence was asked about, role for deleting only that occurrence; `None` otherwise.
    pub occurrence_role: Option<DeleteRole>,
    /// Guests who would be told when deleting only that occurrence (empty unless `occurrence_role == Some(Organiser)`).
    pub occurrence_guests: Vec<UpdateGuest>,
}

/// One entry to look up before deleting: the whole event (`recurrence_id: None`) or one occurrence.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct DeleteTarget {
    pub event_id: String,
    pub recurrence_id: Option<String>,
}

/// The role and guests of one target (`event_id`, optional `recurrence_id`), for the delete questions.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct EventRole {
    pub event_id: String,
    pub recurrence_id: Option<String>,
    pub role: DeleteRole,
    /// Guests who would be told when deleting this target (sorted by address; empty unless `role == Organiser`).
    pub guests: Vec<UpdateGuest>,
}

/// An event or task in full, for its own screen and for editing; for one occurrence of a
/// repeating event when [`Core::event`](crate::ffi::Core::event) was asked for it.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, uniffi::Record)]
pub struct EventDetail {
    pub event_id: String,
    /// What can be edited, as it is now.
    pub input: EventInput,
    pub is_done: bool,
    pub participants: Vec<Participant>,
    /// The user's own answer, as in [`Occurrence::my_status`].
    pub my_status: Option<String>,
    /// The repeat rule says more than [`RepeatRule`] can: `input.repeat` is `None`, the rule
    /// is shown as "repeats" only, and saving leaves it untouched.
    pub has_complex_repeat: bool,
    /// The user may change or delete it.
    pub may_write: bool,
}

/// The agenda of a span of time. The occurrences of a repeating event are worked out in the
/// core from its rules: daily, weekly, monthly and yearly with `interval`, `count`, `until`,
/// `byDay` (with an ordinal in a monthly or yearly rule), `byMonthDay`, `byMonth` and, monthly
/// and yearly, `bySetPosition`. A series whose rule says more than that (`byYearDay`,
/// `byWeekNo`, time parts, finer frequencies, another calendar, `skip`, a first day of the week
/// other than Monday, or several rules one of which is such) is not guessed at: it shows only
/// its first occurrence, and those an override changed or added, in every span.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Agenda {
    /// By start time, all-day entries first within a day.
    pub entries: Vec<Occurrence>,
    /// The server could not be reached: this is what the cache holds for the span, which may
    /// be incomplete or out of date.
    pub from_cache: bool,
}

/// One of the user's address books.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, uniffi::Record)]
pub struct AddressBook {
    pub id: String,
    pub name: String,
    pub is_default: bool,
    /// The user may add and change contacts in it.
    pub may_write: bool,
}

/// A value of a contact with what it is for: a mail address, a phone number, a postal address.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, uniffi::Record)]
pub struct Labeled {
    /// "work", "private" or a word of the user's own; empty when it says nothing.
    pub label: String,
    pub value: String,
}

/// What the user can see and set on a contact. A card on the server can hold more (pictures,
/// several names, online services, anniversaries): that stays as it is when the contact is saved.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, uniffi::Record)]
pub struct Contact {
    pub address_book_id: String,
    /// The name as it is shown and sorted; never empty for a stored contact (the first mail
    /// address stands in when the card has no name).
    pub name: String,
    pub given_name: String,
    pub family_name: String,
    pub organization: String,
    pub emails: Vec<Labeled>,
    pub phones: Vec<Labeled>,
    /// Postal addresses, each as free text with line breaks.
    pub addresses: Vec<Labeled>,
    pub notes: String,
}

/// A row of the contact list.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, uniffi::Record)]
pub struct ContactRow {
    pub id: String,
    pub name: String,
    /// The first mail address; empty when there is none.
    pub email: String,
    pub organization: String,
}

/// The contact list.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct ContactList {
    /// Sorted by name, without regard to case and accents as far as the core can tell.
    pub rows: Vec<ContactRow>,
    /// The server could not be reached: this is what the cache holds.
    pub from_cache: bool,
}

/// A contact in full.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct ContactDetail {
    pub id: String,
    pub contact: Contact,
    /// The user may change or delete it.
    pub may_write: bool,
}

/// The automatic answer to incoming mail while the user is away (JMAP VacationResponse).
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct AwayMessage {
    pub is_enabled: bool,
    /// From when it answers, Unix seconds; `None` is from now on.
    pub from: Option<i64>,
    /// Until when; `None` is until switched off.
    pub until: Option<i64>,
    pub subject: String,
    /// The answer, as plain text.
    pub text: String,
}

/// One service the AI assistant can talk to, as the settings list them (`AiSettings::services`).
/// Every service speaks the OpenAI chat-completions protocol: a hosted one (OpenAI, OpenRouter,
/// Gemini, Mistral, DeepSeek, Groq) or a model on the user's own machine or network (Ollama, LM
/// Studio, vLLM). Each keeps its own address, model, effort, key and consent. The key is not in here.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct AiService {
    /// Made by the core when the service is first saved; never shown.
    pub id: String,
    /// What the user called it (made from its address when they gave no name).
    pub name: String,
    pub base_url: String,
    pub model: String,
    /// A key is stored for this service.
    pub has_key: bool,
    /// The user agreed to send mail to exactly this service's address and model.
    pub consented: bool,
    /// This is the service in use.
    pub active: bool,
    /// A ChatGPT sign-in (the user's ChatGPT plan through the Responses API) rather than an
    /// address with a key.
    pub chatgpt: bool,
}

/// How hard the model is asked to think. Sent only when the service itself listed the level for
/// the model in use (see `AiModel::efforts`), as `reasoning_effort` (OpenRouter:
/// `reasoning.effort`). A level the service never named for that address and model is kept and
/// not sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize, uniffi::Enum)]
pub enum AiEffort {
    /// Nothing is sent: the model's own default.
    #[default]
    Default,
    /// Thinking switched off (`none`); only some services list it.
    Off,
    /// Some services only.
    Minimal,
    Low,
    Medium,
    High,
    XHigh,
    Max,
}

/// How much mail and looked-up text the assistant may send to a service in one request. A
/// small model, or one billed by the word, may want less; `Small` is what the app sent before
/// 0.3.5. The numbers are in `assistant::request::Limits`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize, uniffi::Enum)]
pub enum AiContextSize {
    Small,
    #[default]
    Normal,
    Large,
}

/// A model the service offers.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct AiModel {
    /// What is sent as the model's name.
    pub id: String,
    /// What the user reads; the id when the service gives no other name.
    pub name: String,
    /// The effort levels the model takes, lowest first, without `Default`, as the service itself
    /// listed them (OpenRouter's `reasoning.supported_efforts`).
    /// Empty when the model takes none or the service does not say; nothing is then sent.
    pub efforts: Vec<AiEffort>,
}

/// The models of a service.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct AiModelList {
    pub models: Vec<AiModel>,
}

/// How the AI assistant is set up: the service in use, and what is allowed. The user keeps a list
/// of services (`services`); each keeps its own address, model, effort, key and consent, so
/// switching to another and back loses nothing. The fields from `service_id` to
/// `tools_unsupported` are those of one service: the one in use, or the one asked for with
/// `ai_service`. The key is not in here: it lives in the secret store and never leaves the core.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct AiSettings {
    /// The assistant as a whole. Off until the user sets it up; nothing is ever sent while off.
    pub enabled: bool,
    /// The service these fields are of. Empty for a service that is not stored yet: saving it
    /// adds it to the list.
    pub service_id: String,
    /// Its name. A save with an empty name names it after its address.
    pub service_name: String,
    /// The service's address up to and including the version part, e.g.
    /// `https://api.openai.com/v1`, `http://192.168.1.20:11434/v1`.
    pub base_url: String,
    pub model: String,
    /// See [`AiEffort`]. `Default` when nothing was chosen.
    pub effort: AiEffort,
    /// How much mail one request may carry; see [`AiContextSize`]. Each service has its own.
    pub context_size: AiContextSize,
    /// A key is stored for this service.
    pub has_key: bool,
    /// The user has agreed to send mail to exactly this service and model. Cleared by the core
    /// whenever this service's address or model changes. Each service has its own.
    pub consented: bool,
    pub allow_summaries: bool,
    pub allow_drafts: bool,
    pub allow_rewrites: bool,
    /// Reply ideas for a message.
    pub allow_ideas: bool,
    /// Finding to-dos and dates in a message or conversation.
    pub allow_extract: bool,
    /// Explaining a message or a piece of text.
    pub allow_explain: bool,
    /// The chat, whose model itself chooses which mail, folders and calendar entries it reads.
    pub allow_chat: bool,
    /// The user agreed that the chat sends what it looks up to exactly this service and model. Like
    /// `has_key` this is an answer only: `set_ai_settings` ignores what the caller puts here. Set by
    /// `ai_chat_consent`, cleared by the core with `consented` (address or model change).
    pub chat_consented: bool,
    /// What the chat may do about changes. See [`AiActionMode`].
    pub actions: AiActionMode,
    /// The chat found that this model takes no tools (function calling). An answer only, like
    /// `has_key`: `set_ai_settings` ignores it. Kept while the address and model stay the same.
    pub tools_unsupported: bool,
    /// The user's own instructions to the assistant ("Your instructions"), per account and shared
    /// by every service: framed at the start of a user message on the wire, never kept in history.
    /// At most [`AI_INSTRUCTIONS_MAX`] characters. Never in a log or an error.
    pub instructions: String,
    /// Every service the user set up, in the order they were added, the one in use marked. An
    /// answer only: `set_ai_settings` ignores it.
    pub services: Vec<AiService>,
    /// This service is a ChatGPT sign-in (`ai_chatgpt_finish` makes one): its address is OpenAI's
    /// and cannot be changed, it has no key to type, and requests use the Responses API with the
    /// user's ChatGPT plan. An answer only: `set_ai_settings` keeps what is stored.
    pub chatgpt: bool,
    /// The ChatGPT account it is signed in as (its email, from OpenAI's ID token), when known.
    /// An answer only.
    pub chatgpt_account: String,
}

/// The longest the assistant instructions are (in characters).
pub const AI_INSTRUCTIONS_MAX: usize = 8000;

/// What the chat may do about changes. There is no "automatic": every change waits for a tap.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize, uniffi::Enum)]
pub enum AiActionMode {
    /// The model is given no change tools.
    Off,
    /// The model may suggest changes; each is done only when the user approves its card.
    #[default]
    AskFirst,
}

/// How a text is to be changed.
#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum RewriteStyle {
    Improve,
    Shorter,
    Formal,
    Friendly,
    FixSpelling,
    /// Into this language, named as the user would ("Turkish", "English").
    Translate {
        language: String,
    },
}

/// A ready-made wish for a reply draft, tapped by the user. Each says what the reply should do
/// (accept, decline, ask, ...), how it should sound (short, formal, friendly) or which language
/// it is written in. The words sent for it are the app's own (`assistant::prompts::preset_line`).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum ReplyPreset {
    /// Agree to or accept what the message asks or proposes.
    Accept,
    /// Decline politely.
    Decline,
    /// Ask for the details that are missing before answering.
    AskDetails,
    /// Suggest finding a time to meet or talk.
    ProposeMeeting,
    /// Thank the sender and confirm receipt.
    Thanks,
    /// Two or three sentences.
    Short,
    Formal,
    Friendly,
    /// Written in this language, named as the user would ("Turkish", "English"), whatever the mail's.
    InLanguage {
        language: String,
    },
}

/// One thing the assistant is asked to do. Mail goes to the service only for the task the
/// user started, and only the parts the task needs.
#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum AiTask {
    SummarizeMessage {
        message_id: String,
    },
    /// The newest messages of the thread, oldest first.
    SummarizeThread {
        thread_id: String,
    },
    /// A reply to this message. `instruction` is what the user wants it to say; may be empty.
    /// `presets` are the app's own ready-made wishes the user tapped (at most one of each group,
    /// see `assistant::prompts::preset_group`); their words are the app's, never mail.
    DraftReply {
        message_id: String,
        instruction: String,
        presets: Vec<ReplyPreset>,
    },
    /// The user's own text, changed as asked. No mail is sent with it.
    Rewrite {
        text: String,
        style: RewriteStyle,
    },
    /// Up to three short directions a reply could take.
    ReplyIdeas {
        message_id: String,
    },
    /// To-dos and dates in one message. `today` is the phone's local date "YYYY-MM-DD" and `time_zone`
    /// its IANA zone: both are part of the request text, so the preview shows exactly what is sent.
    Extract {
        message_id: String,
        today: String,
        time_zone: String,
    },
    /// The same for the newest messages of a conversation.
    ExtractThread {
        thread_id: String,
        today: String,
        time_zone: String,
    },
    /// `text` not blank: explain that text (only it is sent). `text` blank and `message_id` given:
    /// explain that message. Neither: Error::Invalid "there is nothing to explain".
    Explain {
        message_id: Option<String>,
        text: String,
    },
}

/// One thing found by Extract.
#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum AiFinding {
    Todo {
        text: String,
    },
    /// `start` is local "YYYY-MM-DDTHH:MM:SS" (00:00:00 when `all_day`).
    Date {
        title: String,
        start: String,
        all_day: bool,
    },
}

/// The four risk classes. Read and Ui run at once; Change and Confirm never run without the user's tap,
/// except a Change of a kind in `assistant::changes::automatic` in a chat the user switched to automatic.
/// Confirm is a change the card must warn about (more than 10 messages).
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum AiRisk {
    Read,
    Ui,
    Change,
    Confirm,
}

/// The closed list of tools. None sends mail; what deletes or reports is a card done only on the user's tap.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum AiToolKind {
    SearchMail,
    ListMessages,
    ReadMessage,
    ReadThread,
    ListFolders,
    ListLabels,
    ListEvents,
    ReadEvent,
    OpenMessage,
    DraftReply,
    Archive,
    Move,
    Mark,
    Tag,
    AddEvent,
    /// Open tasks (id, title, due), own calendars only. Read-only.
    ListTasks,
    /// Suggests a new task (a title and an optional due time); a card, done only on the user's tap.
    AddTask,
    /// The mail filter rules, read only.
    ListFilters,
    /// The away message, read only.
    ReadAway,
    /// Suggests a new filter rule; a card, done only on the user's tap.
    AddFilter,
    /// Suggests changing one filter rule.
    ChangeFilter,
    /// Suggests switching one filter rule on or off.
    ToggleFilter,
    /// Suggests switching the away message on with a text.
    SetAway,
    /// Suggests switching the away message off.
    EndAway,
    /// Suggests a new label.
    CreateLabel,
    /// Suggests a new folder.
    CreateFolder,
    /// The free time between the user's calendar entries over some days, read only.
    FindFreeTime,
    /// Suggests marking a task done or not done.
    MarkTask,
    /// Suggests a new due date for a task.
    ChangeTaskDue,
    /// Suggests deleting a task; done only on the user's tap.
    DeleteTask,
    /// Suggests changing an event, or one occurrence of it.
    ChangeEvent,
    /// Suggests deleting an event, or one occurrence of it; done only on the user's tap.
    DeleteEvent,
    /// Suggests answering an invitation; a reply goes to the organiser on the user's tap.
    AnswerInvitation,
    /// Suggests reporting messages as spam; done only on the user's tap.
    ReportSpam,
    /// Suggests blocking a sender with a filter rule; done only on the user's tap.
    BlockSender,
    /// Suggests leaving a mailing list; the request goes out only on the user's tap.
    Unsubscribe,
    /// Suggests moving messages to the Trash; done only on the user's tap.
    MoveToTrash,
    /// Finds the user's own contacts by name or address, read only.
    FindContacts,
    /// Suggests saving a reply or a new mail as a draft (never sent); done only on the user's tap.
    SaveDraft,
    /// Suggests a new contact in the user's own address book.
    AddContact,
    /// Suggests changing a contact's name, address, phone or note.
    ChangeContact,
    /// Suggests deleting a contact; done only on the user's tap.
    DeleteContact,
    /// Suggests marking every unread message of one folder read; done only on the user's tap.
    MarkFolderRead,
    /// Suggests marking messages in Junk as not spam (back to the Inbox); done only on the user's tap.
    NotSpam,
    /// Suggests deleting messages in the Trash or Junk for good; done only on the user's tap.
    DeleteForever,
    /// Suggests renaming a folder the user made.
    RenameFolder,
    /// Suggests moving a folder the user made into another folder or to the top level.
    MoveFolder,
    /// Suggests deleting an empty folder the user made; done only on the user's tap.
    DeleteFolder,
    /// Suggests switching new-mail notifications for a folder on or off (on this device).
    FolderNotifications,
    /// Suggests taking a label off the user's list; done only on the user's tap.
    DeleteLabel,
    /// Suggests moving one filter rule to another place in the order.
    MoveFilter,
    /// Suggests removing one filter rule; done only on the user's tap.
    RemoveFilter,
    /// The messages the server holds back until their time (scheduled sends), read only.
    ListScheduled,
    /// Suggests taking one scheduled message back to Drafts; done only on the user's tap.
    CancelScheduled,
    /// The senders whose remote pictures load without a tap, read only.
    ListTrustedSenders,
    /// Suggests letting a sender's remote pictures load without a tap; done only on the user's tap.
    TrustSender,
    /// Suggests asking again before a sender's remote pictures load.
    UntrustSender,
    /// The addresses the user sends as (name, reply-to, signature), read only.
    ListSendingAddresses,
    /// Suggests changing the name, reply-to or signature of one sending address; always asks.
    ChangeSendingAddress,
    /// The user's masked addresses, read only.
    ListMaskedAddresses,
    /// Suggests a new masked address; always asks.
    CreateMaskedAddress,
    /// Suggests changing a masked address's note or switching it on or off; always asks.
    ChangeMaskedAddress,
    /// Suggests deleting a masked address; done only on the user's tap.
    DeleteMaskedAddress,
}

/// A tool the model is using now. `detail` is plain text of at most 80 characters (the query, a subject,
/// a folder name, a count); never a mail body.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct AiStep {
    pub tool: AiToolKind,
    pub risk: AiRisk,
    pub detail: String,
}

/// A message named on a card or a chip; every field comes from this account's cache.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct AiMessageRef {
    pub id: String,
    pub thread_id: String,
    pub subject: String,
    pub from: String,
    pub mailbox_name: String,
}

/// Exactly what a suggestion would do. The card is drawn from this record and the same record is applied.
/// Every message is listed (at most 50).
#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum AiChange {
    Archive {
        messages: Vec<AiMessageRef>,
    },
    Move {
        messages: Vec<AiMessageRef>,
        mailbox_id: String,
        mailbox_name: String,
    },
    MarkRead {
        messages: Vec<AiMessageRef>,
        read: bool,
    },
    Star {
        messages: Vec<AiMessageRef>,
        on: bool,
    },
    Tag {
        messages: Vec<AiMessageRef>,
        label_id: String,
        label_name: String,
        on: bool,
    },
    /// A new event or task; nobody is invited. `input.repeat` is a rule the chat can make (every n
    /// days, weeks on chosen days, months or years; until a date or a count) and `input.alert_minutes`
    /// at most three reminders. One that repeats is never automatic: it waits for the user's tap.
    AddEvent {
        input: EventInput,
        calendar_name: String,
    },
    /// A new mail filter rule, last in the list. `rule_json` is the whole rule in the filter
    /// editor's (Bulwark's) JSON, without an id; it never forwards, rejects, discards or deletes.
    /// Never automatic.
    AddFilter {
        rule_json: String,
    },
    /// Rule `rule_id` replaced by `rule_json` (same id); `before_json` is the rule as it was when
    /// suggested, and it must still be so when applied. Never automatic.
    ChangeFilter {
        rule_id: String,
        before_json: String,
        rule_json: String,
    },
    /// Rule `rule_id` (shown whole as `rule_json`) switched on or off. Never automatic.
    ToggleFilter {
        rule_id: String,
        rule_json: String,
        on: bool,
    },
    /// The away message switched on with this subject, text and dates (`away.is_enabled` is true).
    /// Never automatic.
    SetAway {
        away: AwayMessage,
    },
    /// The away message switched off. Never automatic.
    EndAway,
    /// A new label with this name. Never automatic.
    CreateLabel {
        name: String,
    },
    /// A new folder `name` in `parent_id` (None: the top level). Never automatic.
    CreateFolder {
        name: String,
        parent_id: Option<String>,
        /// Empty at the top level.
        parent_name: String,
    },
    /// A task of the user's own calendar marked done (`done`) or not done. `due` is the task's
    /// `EventInput::start` (empty: no due date) with `all_day`; `zone` is the task's own time zone
    /// when it is not the phone's (None: the phone's, or a floating time). Never automatic.
    TaskDone {
        event_id: String,
        title: String,
        due: String,
        all_day: bool,
        zone: Option<String>,
        done: bool,
    },
    /// A task's due time moved from `before` to `due` (each `EventInput::start` and its
    /// `all_day`, in the task's own zone; empty: no due date). Only that is written. Never automatic.
    TaskDue {
        event_id: String,
        title: String,
        before: String,
        before_all_day: bool,
        due: String,
        all_day: bool,
        zone: Option<String>,
    },
    /// A task deleted. Done only by its own tap: never automatic, never in a batch. Its Undo makes
    /// it again from the server's own copy (a new id, the same uid).
    DeleteTask {
        event_id: String,
        title: String,
        due: String,
        all_day: bool,
        zone: Option<String>,
        done: bool,
        calendar_name: String,
    },
    /// An event of the user's own calendar changed: the series (or the one event), or with
    /// `recurrence_id` one occurrence. `before` is how it was when suggested, `after` what it
    /// becomes; only the fields that differ are written. `guests_told`: the user organises it and
    /// has guests, so the server sends them an update. Never automatic.
    ChangeEvent {
        event_id: String,
        recurrence_id: Option<String>,
        /// A repeating event changed as a whole.
        series: bool,
        calendar_name: String,
        before: AiEventFields,
        after: AiEventFields,
        guests_told: bool,
        /// Who the update goes to (name and address), when `guests_told`.
        guests: Vec<String>,
        /// The event's own time zone when it is not the phone's.
        zone: Option<String>,
    },
    /// An event deleted (or with `recurrence_id` one occurrence). Done only by its own tap: never
    /// automatic, never in a batch. `role` says who is told: an event the user organises with
    /// guests is cancelled for them (and cannot be undone); an invitation is only taken off the
    /// user's own calendar.
    DeleteEvent {
        event_id: String,
        recurrence_id: Option<String>,
        series: bool,
        calendar_name: String,
        fields: AiEventFields,
        /// Who the cancellation goes to, when `role` is `Organiser`.
        guests: Vec<String>,
        role: DeleteRole,
        zone: Option<String>,
    },
    /// An invitation answered: `answer` is "accepted", "tentative" or "declined". The server sends
    /// the reply to `organiser`. `previous` is the user's answer when suggested (an Undo sends that
    /// one again, when it is one of the three). Done only by its own tap.
    AnswerInvitation {
        event_id: String,
        title: String,
        start: String,
        all_day: bool,
        zone: Option<String>,
        /// The length of the event, checked again at the tap with the rest of its time.
        duration_secs: u64,
        /// The event's own time zone as the server has it (None: floating), checked at the tap.
        time_zone: Option<String>,
        answer: String,
        previous: Option<String>,
        /// The address the reply goes to, then the organiser's name: "boss@example.org (Boss)".
        organiser: String,
    },
    /// Messages reported as spam: moved to Junk and marked so (the server learns from it). Done
    /// only by its own tap; its Undo marks them not spam and puts them back.
    ReportSpam {
        messages: Vec<AiMessageRef>,
    },
    /// A filter rule "Blocked: address" first in the filters: mail from exactly that address goes
    /// to the Trash from now on. `messages` is the one message it was suggested from (it stays
    /// where it is). Done only by its own tap; its Undo puts the filters back.
    BlockSender {
        address: String,
        messages: Vec<AiMessageRef>,
        /// The filters do not run yet: they are switched on with the block, and this many other
        /// rules start running too. None: they run already.
        starts_filters: Option<u32>,
    },
    /// Leaving the list that sent `messages` (one message): a one-click request to the host
    /// `one_click_host` when the list takes one, else (or when that is refused) a mail to
    /// `mail_to` from the address the message came to (or the default identity). Sends a request;
    /// cannot be undone.
    Unsubscribe {
        messages: Vec<AiMessageRef>,
        one_click_host: Option<String>,
        mail_to: Option<String>,
        /// Exactly the subject and text of the mail, when one is sent.
        mail_subject: Option<String>,
        mail_body: Option<String>,
    },
    /// Messages moved to the Trash (not destroyed). Done only by its own tap; its Undo moves them
    /// back.
    MoveToTrash {
        messages: Vec<AiMessageRef>,
    },
    /// A draft saved in Drafts, never sent: a reply (or a reply to everyone) to `reply_to`, or a
    /// new mail without it. Exactly these recipients, subject and text; no Bcc and no files. A
    /// reply's recipients come from the app's reply rules. Done only by its own tap; it opens in
    /// Compose for the user, and its Undo deletes that draft while it is unchanged. Never automatic.
    SaveDraft {
        reply_to: Option<AiMessageRef>,
        reply_all: bool,
        to: Vec<AiRecipient>,
        cc: Vec<AiRecipient>,
        subject: String,
        text: String,
        /// The phone's zone when it was suggested (for the quote's date).
        zone: String,
    },
    /// A new contact in the user's own address book `book_name`, perhaps from the sender of
    /// `from_message`. Never automatic; its Undo deletes it while it is unchanged.
    AddContact {
        fields: AiContactFields,
        book_id: String,
        book_name: String,
        /// The uid the contact is made with, fixed when suggested: a second try finds it.
        uid: String,
        from_message: Option<AiMessageRef>,
    },
    /// A contact of the user's own address book changed from `before` to `after`; only the fields
    /// that differ are written. Never automatic.
    ChangeContact {
        contact_id: String,
        book_id: String,
        book_name: String,
        before: AiContactFields,
        after: AiContactFields,
    },
    /// A contact deleted. Done only by its own tap: never automatic, never in a batch. Its Undo
    /// makes it again from the server's own copy (the same uid).
    DeleteContact {
        contact_id: String,
        book_id: String,
        book_name: String,
        fields: AiContactFields,
    },
    /// Every unread message of the folder `mailbox_id` marked read, as the folder's own "Mark all
    /// read" does: the mail the phone keeps (its Undo marks exactly those unread again) and older
    /// unread mail on the server (not undone). `unread` is how many were unread when it was
    /// suggested; refused at the tap when more arrived since. Done only by its own tap.
    MarkFolderRead {
        mailbox_id: String,
        mailbox_name: String,
        unread: u32,
    },
    /// Messages in Junk marked not spam: back to the Inbox, and the server learns from it. Done
    /// only by its own tap; its Undo reports them as spam again.
    NotSpam {
        messages: Vec<AiMessageRef>,
    },
    /// Messages that are in the Trash or Junk (and nowhere else) deleted for good, at most 20.
    /// Done only by its own tap: never automatic, never in a batch, and it cannot be undone.
    DeleteForever {
        messages: Vec<AiMessageRef>,
    },
    /// A folder the user made renamed from `before` to `name`; `parent_name` is the folder it is in
    /// (empty: the top level). Never automatic; its Undo renames it back while it still has `name`.
    RenameFolder {
        mailbox_id: String,
        before: String,
        name: String,
        parent_name: String,
    },
    /// A folder the user made (`name`) moved from `from_parent_id` into `parent_id` (None: the top
    /// level; the names are empty there). Never automatic; its Undo moves it back while it is still
    /// where the change put it.
    MoveFolder {
        mailbox_id: String,
        name: String,
        from_parent_id: Option<String>,
        from_parent_name: String,
        parent_id: Option<String>,
        parent_name: String,
    },
    /// An empty folder the user made (no mail, no folders inside, named by no filter rule) deleted.
    /// Done only by its own tap: never automatic, never in a batch. Its Undo makes an empty folder of
    /// the same name in the same place again (a new folder: its notification choice is not kept).
    DeleteFolder {
        mailbox_id: String,
        name: String,
        parent_id: Option<String>,
        /// Empty at the top level.
        parent_name: String,
    },
    /// New mail in the folder notifies (`on`) or not, on this device only (as the folder's bell in
    /// the app). Never for the Inbox (it always notifies) and never on for Drafts, Sent, Trash or
    /// Junk. Never automatic; its Undo switches it back.
    FolderNotify {
        mailbox_id: String,
        /// The folder's path from the top level.
        name: String,
        on: bool,
    },
    /// A label taken off the user's list in the app. Messages that carry it keep it on the server;
    /// the app no longer shows it. Done only by its own tap; its Undo puts it back on the list.
    DeleteLabel {
        label_id: String,
        name: String,
    },
    /// Rule `rule_id` (shown whole as `rule_json`) moved from place `from` to place `position`
    /// (both counted from 1). `order` is the ids of all rules as they were when suggested: it must
    /// still be so when applied. Never automatic; its Undo puts the filters back as they were.
    MoveFilter {
        rule_id: String,
        rule_json: String,
        order: Vec<String>,
        from: u32,
        position: u32,
    },
    /// Rule `rule_id` (shown whole as `rule_json`) removed from the filters. Done only by its own
    /// tap; its Undo puts the filters back as they were, while they are as the removal left them.
    RemoveFilter {
        rule_id: String,
        rule_json: String,
    },
    /// The scheduled message `id` (its submission on the server) taken back: it is not sent and
    /// is a draft in Drafts again, by the app's own cancel (only a cancel the server confirmed makes
    /// it a draft). `subject`, `to` (addresses) and `send_at` (Unix seconds) are as the card showed
    /// them and must still be so at the tap. Done only by its own tap: never automatic, never in a
    /// batch. No Undo: scheduling it again would send it, which the chat never does.
    CancelScheduled {
        id: String,
        subject: String,
        to: Vec<String>,
        send_at: i64,
    },
    /// Remote pictures in mail from `address` (lower case) load without a tap from now on, in the
    /// user's own account only: never in a shared account or S/MIME content, whatever the list
    /// says. `messages` is the one message it was suggested from. Done only by its own tap; its
    /// Undo takes the address off the list again.
    TrustSender {
        address: String,
        messages: Vec<AiMessageRef>,
    },
    /// `address` taken off the trusted senders: its pictures wait for a tap again. Never
    /// automatic; its Undo trusts it again.
    UntrustSender {
        address: String,
    },
    /// The name, reply-to and signature of the sending address `email` changed from `before` to
    /// `after`, only while it is still `before`. Never its address; nothing is added or deleted.
    /// A new reply-to is only one of the user's own addresses. Never automatic, never in a batch;
    /// its Undo puts `before` back while it is still `after`.
    ChangeSendingAddress {
        identity_id: String,
        email: String,
        before: AiIdentityFields,
        after: AiIdentityFields,
    },
    /// A new masked address with this note and site (either may be empty); the server makes up the
    /// address. Never automatic, never in a batch, and no Undo: an address that may have been given
    /// out is not deleted again by itself.
    CreateMaskedAddress {
        description: String,
        for_domain: String,
    },
    /// The masked address `email` changed from `before` to `after` (its note, switched on or off),
    /// only while it is still `before`. Never automatic, never in a batch; its Undo puts `before`
    /// back while it is still `after`.
    ChangeMaskedAddress {
        masked_id: String,
        email: String,
        before: AiMaskedFields,
        after: AiMaskedFields,
    },
    /// A masked address deleted for good: mail to it is turned away from then on. Done only by its
    /// own tap, only while it is still as shown; never automatic, never in a batch, no Undo.
    DeleteMaskedAddress {
        masked_id: String,
        email: String,
        for_domain: String,
        fields: AiMaskedFields,
    },
}

/// What a card of the chat shows of a sending address, and what a change of it writes: the
/// display name, the reply-to addresses (", " between them; empty: none) and the plain signature.
#[derive(Debug, Clone, Default, PartialEq, uniffi::Record)]
pub struct AiIdentityFields {
    pub name: String,
    pub reply_to: String,
    pub signature: String,
}

/// What a card of the chat shows of a masked address, and what a change of it writes.
#[derive(Debug, Clone, Default, PartialEq, uniffi::Record)]
pub struct AiMaskedFields {
    pub description: String,
    pub enabled: bool,
}

/// A recipient on a draft card. `known`: the address is in the conversation, the user's
/// contacts or the user's own addresses; an unknown one is flagged on the card.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct AiRecipient {
    pub name: String,
    pub email: String,
    pub known: bool,
}

/// The user's edit of a draft card before it is saved (`ai_apply_draft`). `to` and `cc` are the
/// addresses kept from the card's own lists (an edit only takes recipients off: adding one is done
/// in Compose); `subject` and `text` replace the card's. The core checks it as it checks the card.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct AiDraftEdit {
    pub to: Vec<String>,
    pub cc: Vec<String>,
    pub subject: String,
    pub text: String,
}

/// What a contact card of the chat shows and writes: the name, the first mail address, the
/// first phone number and the note (empty: none).
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize, uniffi::Record)]
pub struct AiContactFields {
    pub name: String,
    pub email: String,
    pub phone: String,
    pub note: String,
}

/// What a card of the chat shows of an event, and what a change of it writes.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, uniffi::Record)]
pub struct AiEventFields {
    pub title: String,
    /// Local to the event's own zone, `2026-11-18T17:00:00`.
    pub start: String,
    pub duration_secs: u64,
    pub all_day: bool,
    pub location: String,
    pub description: String,
}

/// A change the chat suggests. It is done only by `ai_apply` with this `id`, once.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct AiProposal {
    pub id: String,
    pub risk: AiRisk,
    pub change: AiChange,
    /// Whether the core's allow-list (`changes::automatic`) permits this suggestion to run
    /// without a tap when the user switches automatic changes on for the chat.
    #[uniffi(default = false)]
    pub can_auto: bool,
}

/// Something the user may open by tapping; nothing opens by itself.
#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum AiLink {
    Message {
        message: AiMessageRef,
    },
    /// A reply to `message` with this text; recipients come from the app's own reply rules.
    ReplyDraft {
        message: AiMessageRef,
        text: String,
    },
}

/// Why a chat send ended. The limits end it with what there is, never silently.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum AiChatEnd {
    Answered,
    StepLimit,
    SizeLimit,
}

/// The outcome of one user message. `text` is the authoritative answer (the host replaces what it heard).
/// `tools_off`: the service takes no tools, the chat answers from the conversation only.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct AiChatTurn {
    pub text: String,
    pub proposals: Vec<AiProposal>,
    pub links: Vec<AiLink>,
    pub steps: u32,
    pub end: AiChatEnd,
    pub tools_off: bool,
    /// What the core applied by itself in this send (automatic changes), in order. Each of these
    /// suggestions is also in `proposals`; its card is shown in its done state.
    pub automatic: Vec<AiAutoResult>,
}

/// What became of a suggestion the core applied without a tap.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct AiAutoResult {
    pub proposal_id: String,
    /// False: it could not be done; `message` says why.
    pub applied: bool,
    pub can_undo: bool,
    /// Not applied and not closed: the card still waits for a tap, as in ask mode.
    pub left_open: bool,
    pub message: String,
}

/// One earlier chat in the list (`ai_chats`).
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct AiChatSummary {
    pub id: String,
    /// The first line of its first message.
    pub title: String,
    /// Unix seconds of its last message.
    pub updated_at: i64,
    /// The service it was last held with (`host` or `host:port`) and the model.
    pub service: String,
    pub model: String,
    /// The subject of the conversation it was opened about, when it was.
    pub about_subject: Option<String>,
    /// It was held with the service and model that are set now.
    pub current_service: bool,
}

/// One message of an earlier chat.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct AiChatMessage {
    pub from_user: bool,
    pub text: String,
}

/// An earlier chat opened again (`ai_chat_open`).
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct AiChatOpened {
    pub messages: Vec<AiChatMessage>,
    pub about_subject: Option<String>,
    /// The service and model the chat was held with.
    pub service: String,
    pub model: String,
    /// They are not the ones set now: the next message goes to the current ones.
    pub service_changed: bool,
}

/// One mail in a catch-up, with the sentence the assistant gave it.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct AiCatchUpItem {
    pub message: AiMessageRef,
    pub line: String,
    /// The sender expects an answer or an action.
    pub needs_answer: bool,
}

/// The catch-up items of one sender, newest first.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct AiCatchUpGroup {
    /// The name, else the address.
    pub sender: String,
    pub items: Vec<AiCatchUpItem>,
}

/// The result of "Catch me up".
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct AiCatchUp {
    pub groups: Vec<AiCatchUpGroup>,
    /// Mails that were sent.
    pub mails: u32,
    /// Unread mail since then that was left out (the most is 30): newer than every mail sent, for the next run.
    pub more: u32,
    /// The time it looked back to (Unix seconds).
    pub since: i64,
    pub usage: Option<AiUsage>,
    pub host: String,
    pub model: String,
    pub characters: u32,
}

/// The conversation a chat is about (`ai_chat_about`).
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct AiAbout {
    pub thread_id: String,
    pub subject: String,
    /// Messages of it that will be sent with the first message.
    pub messages: u32,
    /// Something was left out to stay within the limits.
    pub is_cut: bool,
}

/// What `ai_apply` did. `event_id`: the event an AddEvent made.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct AiApplied {
    pub can_undo: bool,
    pub event_id: Option<String>,
    /// A sentence for the user when it was done but not wholly (the away message is saved and the
    /// filters could not be put right); empty otherwise.
    #[uniffi(default = "")]
    pub notice: String,
    /// The draft a SaveDraft made, to open in Compose.
    #[uniffi(default = None)]
    pub draft_id: Option<String>,
}

/// What a task would send, for the user to see before it is sent.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct AiPreview {
    /// The host the text goes to, as in the settings' address.
    pub host: String,
    pub model: String,
    /// How many messages of the mailbox are part of it (0 for a rewrite).
    pub messages: u32,
    /// How many characters of mail and text are sent, after the limits were applied.
    pub characters: u32,
    /// Something was left out to stay within the limits.
    pub is_cut: bool,
}

/// What the server offers this account beyond mail, as far as the app's sign-in reaches.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct AccountFeatures {
    /// "enterprise", "community" (an Enterprise build without a licence), "oss", or empty when
    /// the server does not say.
    pub edition: String,
    /// Masked addresses can be used: the permission is there and the server answered a read.
    pub masked_email: bool,
    /// At least one part of the account's own security settings can be read (password, two-step codes,
    /// app passwords, API keys, passkeys, connected apps).
    pub security: bool,
    /// The server offers these things but this sign-in was made before the app asked for them:
    /// signing in again is all it takes. When true, the two flags above are false.
    pub needs_sign_in: bool,
}

/// An address the server made up that delivers to the user. It only receives.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct MaskedAddress {
    pub id: String,
    pub email: String,
    /// The user's note on what it is for; may be empty.
    pub description: String,
    /// The site it was made for; empty when none was given.
    pub for_domain: String,
    /// Mail to it is delivered. Off: the server turns such mail away.
    pub enabled: bool,
    /// Unix seconds.
    pub created_at: Option<i64>,
    pub expires_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct MaskedAddresses {
    /// Newest first.
    pub addresses: Vec<MaskedAddress>,
    /// How many the server allows this account, switched-off ones included; `None` when it
    /// does not say.
    pub limit: Option<u32>,
}

/// An app password or an API key of the account. The secret itself is never listed.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Credential {
    pub id: String,
    pub description: String,
    pub created_at: Option<i64>,
    pub expires_at: Option<i64>,
}

/// A secret the server shows once, right after it was made.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct NewSecret {
    pub id: String,
    pub secret: String,
    /// The server refused to give it all of the account's rights (this sign-in has fewer), so it was made
    /// with the rights this sign-in has: it cannot open Server administration.
    #[uniffi(default = false)]
    pub narrowed: bool,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Passkey {
    pub id: String,
    pub name: String,
    pub created_at: Option<i64>,
}

/// An app that was allowed to use the account.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct ConnectedApp {
    pub id: String,
    /// The app's name as it registered itself.
    pub name: String,
    /// What it may reach, in the server's scope names.
    pub scopes: Vec<String>,
    pub created_at: Option<i64>,
    /// This is the sign-in this app itself is using: revoking it signs the app out.
    pub is_this_app: bool,
}

/// The account's own security settings.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct AccountSecurity {
    /// Two-step codes are switched on.
    pub two_step: bool,
    pub app_passwords: Vec<Credential>,
    pub api_keys: Vec<Credential>,
    pub passkeys: Vec<Passkey>,
    pub connected_apps: Vec<ConnectedApp>,
    /// Which of the parts the server lets this account read. A part that is not allowed is empty here.
    pub access: SecurityAccess,
}

/// Which parts of the account's security settings the server lets this account read: its role may lack
/// the permission for any of them (an administrator can grant it).
#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct SecurityAccess {
    pub password: bool,
    pub app_passwords: bool,
    pub api_keys: bool,
    pub passkeys: bool,
    pub connected_apps: bool,
}

impl SecurityAccess {
    /// At least one part can be read.
    pub fn any(&self) -> bool {
        self.password || self.app_passwords || self.api_keys || self.passkeys || self.connected_apps
    }
}

/// What an authenticator app needs to start making two-step codes.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct TwoStepSetup {
    /// The `otpauth://` address, for a QR code or for opening the authenticator app.
    pub otpauth_url: String,
    /// The same secret for typing by hand, in groups of four characters.
    pub secret: String,
}

/// How a mailing list lets the reader leave it (the List-Unsubscribe header).
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Unsubscribe {
    /// The list takes a one-click request (RFC 8058): [`crate::ffi::Core::unsubscribe`] does it.
    pub one_click: bool,
    /// A request by mail is possible: [`crate::ffi::Core::unsubscribe`] sends it.
    pub by_mail: bool,
    /// A web page of the list (https only), for the host to open when neither of the above is
    /// there, or as the user's other choice.
    pub web_url: Option<String>,
}

/// How far the From address of a message can be trusted, from the server's own checks
/// (`Authentication-Results`, see [`crate::sender_check`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum SenderStatus {
    /// The server checked and the message is from the domain it says.
    Verified,
    /// The server wrote no checks for this message (it did not arrive from outside).
    NotChecked,
    /// Checked, but nothing proves the From domain.
    Unverified,
    /// A check failed: the From address is probably forged.
    Failed,
}

/// What one method (DMARC, DKIM, SPF) said about the From domain.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum MethodResult {
    NotRun,
    Pass,
    Fail,
    Other,
}

/// Why the status is what it is, for the sheet's one plain sentence.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum SenderReason {
    DmarcPass,
    DkimPass,
    SpfPass,
    DmarcFail,
    DkimFail,
    SpfFail,
    /// Something passed, but for a domain other than the one in the From line.
    NotAligned,
    NoResults,
    NotFromThisServer,
    NoSender,
}

/// The sender check of one message.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct SenderCheck {
    pub status: SenderStatus,
    pub reason: SenderReason,
    /// The domain of the From address, lower case.
    pub from_domain: String,
    pub dmarc: MethodResult,
    pub dkim: MethodResult,
    pub spf: MethodResult,
    /// The domain that signed the message when a signature for the From domain passed, else empty.
    pub signed_by: String,
}

/// A recipient the server refused while it took a message that went to the others: the thread
/// can say "not delivered to ...". `reply` is the server's own SMTP reply, not a secret.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, uniffi::Record)]
pub struct RefusedRecipient {
    pub address: String,
    pub reply: String,
}

/// A label the user puts on messages besides their folder. On the server it is a keyword.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, uniffi::Record)]
pub struct Label {
    /// The keyword; made by the core from the name.
    pub id: String,
    /// What the user reads. Any text of one line.
    pub name: String,
}

/// The labels of one message.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct MessageLabels {
    pub message_id: String,
    /// Ids of [`Label`]s the user has; keywords that are no label of the user's are left out.
    pub label_ids: Vec<String>,
}

/// A stretch of a text to draw as found, in UTF-16 units as Kotlin counts them.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct MarkRange {
    pub start: u32,
    pub end: u32,
}

/// A text with the found words marked.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Marked {
    /// Plain text: no markup of any kind.
    pub text: String,
    pub marks: Vec<MarkRange>,
}

/// Where a search hit is in a message.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Snippet {
    pub message_id: String,
    /// The subject with the hit marked; `None` when the hit is not there.
    pub subject: Option<Marked>,
    /// A piece of the text around the hit; `None` when the hit is not in the text.
    pub preview: Option<Marked>,
}

/// An address the user sends as, with everything that can be changed about it.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct IdentityDetail {
    pub id: String,
    pub name: String,
    /// One of the account's own addresses; fixed once the identity exists.
    pub email: String,
    /// Where answers should go, when not to `email`; empty for none.
    pub reply_to: String,
    /// Plain text, put under new messages; empty for none.
    pub signature: String,
    /// New messages start with this one.
    pub is_default: bool,
    pub may_delete: bool,
}

/// A message the server holds back until its time.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct ScheduledSend {
    /// Passed back to cancel it.
    pub id: String,
    pub subject: String,
    /// The recipients' addresses, To first.
    pub to: Vec<String>,
    /// When the server sends it, Unix seconds.
    pub send_at: i64,
    /// The message on the server (in Sent, held back): what a conversation shows it as.
    #[uniffi(default = "")]
    pub message_id: String,
}

/// What a message of a conversation is on its way out, as the cache knows it (see
/// `Core::outgoing_marks`). A message the server holds for a later time is not known here: the
/// server's list of scheduled messages says that.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum OutgoingKind {
    /// A draft: opened with `DraftKind::Existing`, it is the same draft, written on.
    Draft,
    /// A draft the user threw away; its server copy goes with the next pass. Not to be opened.
    Discarded,
    /// Sent from this phone and not settled: in its undo window, or being handed over or
    /// scheduled. Not to be opened: the user takes it back first.
    Sending,
}

/// One message of [`OutgoingKind`].
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct OutgoingMark {
    pub message_id: String,
    pub kind: OutgoingKind,
}

/// How far a share goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ShareLevel {
    /// See it.
    Read,
    /// See and change it: add, change and remove what is in it. Never share it onward, rename
    /// or delete the folder, calendar or address book itself.
    Write,
}

/// What of the user's own can be shared with another user.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ShareKind {
    Mailbox,
    Calendar,
    AddressBook,
    FileFolder,
}

/// A user of the same server.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Person {
    /// The server's id for them; passed back when sharing.
    pub id: String,
    /// Their name, or the address when the server gives no name.
    pub name: String,
    /// Empty when the server does not say.
    pub email: String,
}

/// One user something is shared with.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Share {
    /// When the server does not let the app look users up, `name` is the id and `email` empty.
    pub person: Person,
    pub level: ShareLevel,
}

/// Which part of a message a filter condition looks at.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, uniffi::Enum)]
pub enum FilterField {
    /// The whole From line, name and address.
    From,
    /// The To and Cc lines.
    Recipient,
    Subject,
    /// Another header, by its name (letters, digits and hyphens).
    Header {
        name: String,
    },
}

/// How a filter condition compares. Case is ignored.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize, uniffi::Enum)]
pub enum FilterMatch {
    Contains,
    Is,
    BeginsWith,
    EndsWith,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, uniffi::Record)]
pub struct FilterCondition {
    pub field: FilterField,
    pub how: FilterMatch,
    /// What to look for; one line, not blank.
    pub value: String,
}

/// One rule for arriving mail: when the conditions hold, the actions are done. Rules run in
/// the order of the list.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, uniffi::Record)]
pub struct FilterRule {
    /// Made by the core for a new rule (pass an empty text); kept after that.
    pub id: String,
    pub name: String,
    /// A rule that is off stays in the list and does nothing.
    pub enabled: bool,
    /// All conditions must hold; false: any one is enough. At least one condition.
    pub match_all: bool,
    pub conditions: Vec<FilterCondition>,
    /// Move the mail to this folder (a mailbox id of the user's own account).
    pub move_to: Option<String>,
    pub mark_read: bool,
    pub star: bool,
    /// Move the mail to the Trash. Not together with `move_to`.
    pub delete: bool,
    /// Later rules are not tried for this mail.
    pub stop: bool,
    /// Set by the core when read: `move_to` names a folder that no longer exists. Such a rule
    /// cannot be saved until the folder is changed. Ignored when saving.
    pub folder_missing: bool,
}

/// The user's mail filters as the server has them.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Filters {
    /// The rules of the app's own script; empty when there is none yet.
    pub rules: Vec<FilterRule>,
    /// The app's script is the one the server runs.
    pub is_active: bool,
    /// The script on the server is not what the rules give now (a folder was renamed, or an
    /// older version of the app wrote it): saving the rules again brings it up to date.
    pub is_stale: bool,
    /// The app's script was changed by hand or cannot be read as rules: `rules` is empty, the
    /// text is in `text`, and a save must say `overwrite`.
    pub is_edited: bool,
    /// The text of the app's script as it is on the server; empty when there is none.
    pub text: String,
    /// The away message is on. The server runs it in place of any filter script, so filters
    /// do nothing while it is on, and switching filters on switches it off.
    pub away_is_on: bool,
    /// A script that the app did not write is the active one: its name. Switching the app's
    /// filters on switches it off (the server runs one script).
    pub other_active: Option<String>,
    /// That script's text, for the user to read.
    pub other_text: Option<String>,
}

/// Another user's account from which something is shared with the signed-in user. Everything
/// in it is read live from the server, never cached, and never notifies. Ids of mail, folders,
/// events and contacts are only unique within one account, so every `shared_` function takes
/// the account.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct SharedAccount {
    /// The JMAP account id of the owner; passed back as `account`.
    pub account_id: String,
    /// The owner's address.
    pub name: String,
    /// At least one mail folder, calendar or address book is shared. The session does not say
    /// which, so the core asks for each.
    pub has_mail: bool,
    pub has_calendars: bool,
    pub has_contacts: bool,
}

/// A mail folder another user shared.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct SharedMailbox {
    pub id: String,
    pub name: String,
    /// The parent's id when the parent is shared too; `None` otherwise (also when the server
    /// names a parent the user cannot see).
    pub parent_id: Option<String>,
    pub total: u32,
    pub unread: u32,
    /// Messages may be marked read or unread, and flagged (the server gives both or neither).
    /// The marks are the owner's too: there is no reading state of one's own.
    pub may_mark: bool,
    /// Messages may be moved into this folder.
    pub may_add: bool,
    /// Messages may be moved out of this folder or deleted.
    pub may_remove: bool,
}

/// One page of a shared folder, newest first.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct SharedMessages {
    pub messages: Vec<MessageHeader>,
    /// How many messages the folder has in all.
    pub total: u32,
}

/// A message of a shared folder, ready to show.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct SharedMessage {
    pub header: MessageHeader,
    pub body: MessageBody,
}

/// What can be done to a message in a shared folder. Sent at once; there is no queue, so
/// without a connection it fails.
#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum SharedAction {
    MarkRead,
    MarkUnread,
    Flag,
    Unflag,
    /// Into another folder of the same account.
    Move {
        mailbox_id: String,
    },
    /// For good: a shared account has no bin of the user's.
    Delete,
}

/// A place that holds files: the user's own file storage, or the folders another user shared.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FileSpace {
    /// `None` is the user's own storage; otherwise the JMAP account id of the owner. Passed
    /// back as `account` to every `file_` function. Ids of files are only unique within one space.
    pub account_id: Option<String>,
    /// The owner's address for a shared space; empty for the user's own.
    pub name: String,
    /// A file or folder may be created at the top level (never in a shared space).
    pub may_add_at_top: bool,
    /// The largest file the server takes in one upload, in bytes.
    pub max_upload: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FileKind {
    Folder,
    File,
    /// Something the app cannot open (a link). Shown, with nothing to do on it but delete.
    Other,
}

/// A public link to one of the user's own files: anyone with it can download the file
/// until it expires. Only servers with share links have them (`core/src/jmap/public_links.rs`).
/// The URL is a secret: show it, copy it or share it on the user's tap, never log it.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct PublicLink {
    /// Names the link for [`crate::Core::public_link_revoke`].
    pub id: String,
    pub url: String,
    /// Unix seconds.
    pub created: i64,
    /// Unix seconds; the link stops working then.
    pub expires: i64,
}

/// What the server allows for public links, in seconds.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct PublicLinkLimits {
    pub default_expires_in: u64,
    pub min_expires_in: u64,
    pub max_expires_in: u64,
    /// Live links per file.
    pub max_per_file: u32,
}

/// A file or a folder on the server.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FileEntry {
    /// The space it is in, as in [`FileSpace::account_id`].
    pub account_id: Option<String>,
    pub id: String,
    /// `None` at the top level.
    pub parent_id: Option<String>,
    pub name: String,
    pub kind: FileKind,
    /// Bytes; 0 for a folder.
    pub size: u64,
    /// As the server stores it; empty for a folder.
    pub media_type: String,
    /// What to download; `None` for a folder.
    pub blob_id: Option<String>,
    /// When the content last changed, Unix seconds; `None` when the server does not say.
    pub modified: Option<i64>,
    /// A folder: files and folders may be created in it. A file: false.
    pub may_add: bool,
    /// May be renamed or moved. A file takes this from its folder.
    pub may_rename: bool,
    pub may_delete: bool,
    /// A file: its content may be replaced. A folder: false.
    pub may_replace: bool,
}

/// What is in a folder.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FileListing {
    /// The folder itself; `None` for the top level of the space.
    pub folder: Option<FileEntry>,
    /// The folders from the top level down to `folder`, for the path the user sees and for
    /// going up. Empty at the top level.
    pub path: Vec<FileEntry>,
    /// Folders first, then files, each by name without regard to case.
    pub entries: Vec<FileEntry>,
    /// A file or folder may be created here.
    pub may_add: bool,
}

/// A calendar or task reminder the server fired. Times stay as the server gives them: the
/// host has the time zone database and the user's locale, so it does the formatting.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Reminder {
    pub event_id: String,
    pub alert_id: String,
    /// Which occurrence of a repeating event the alert is for, as the server named it; `None`
    /// for one that does not repeat.
    pub recurrence_id: Option<String>,
    /// A task (due time) and not an event (start time).
    pub is_task: bool,
    /// Empty when the details could not be fetched; the host then shows a generic text.
    pub title: String,
    pub location: String,
    /// When this occurrence starts (or the task is due), as a JSCalendar local date-time
    /// like `2026-11-12T10:00:00`. `None` when unknown.
    pub local_start: Option<String>,
    /// IANA zone `local_start` is in. `None` is a floating time: the same wall-clock time
    /// wherever the phone is.
    pub time_zone: Option<String>,
    pub all_day: bool,
}

/// What the server's record of another person's action is about (a `CalendarEventNotification` or a
/// `ShareNotification`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum NoticeKind {
    /// Someone invited the user to an event (the event has guests).
    EventInvited,
    /// Someone put an event into one of the user's calendars.
    EventAdded,
    EventChanged,
    EventCancelled,
    /// Someone shared a mailbox, calendar, address book or folder with the user.
    ShareNew,
    /// What the user may do with something already shared was changed.
    ShareChanged,
    /// Someone stopped sharing it.
    ShareEnded,
}

/// What a share notice is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum NoticeThing {
    Event,
    Mailbox,
    Calendar,
    AddressBook,
    /// A folder of the files, or anything this version does not name.
    Other,
}

/// One notice of the server for the user: another person invited, changed, cancelled, shared. The
/// words are the host's (it has the language): the core gives who, what and when as the server did.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Notice {
    /// Stable and unique in the account (`ce:` or `sh:` and the server's id); the host's notification id comes from it.
    pub id: String,
    pub kind: NoticeKind,
    pub thing: NoticeThing,
    /// The name of the person (or, for a share, the account that gives it); never empty.
    pub who: String,
    /// The event's title; empty for a share and when the event has none.
    pub title: String,
    /// For an event: when it starts, as a JSCalendar local date-time (`2026-11-12T10:00:00`); `None` when unknown.
    pub local_start: Option<String>,
    /// IANA zone `local_start` is in; `None` is a floating time.
    pub time_zone: Option<String>,
    pub all_day: bool,
    /// When the server made the record (Unix seconds).
    pub at: i64,
}

/// The state of the live connection, for the "Connected" entry and the Delivery check screen.
#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum ConnectionStatus {
    SignedOut,
    Connecting,
    /// `last_event_at`: when the server last sent anything on the push stream.
    Live {
        last_event_at: i64,
    },
    Offline {
        reason: String,
    },
    SignInNeeded,
}

// ---- M12 stage 8, phase 2: the sparkle actions ----

/// What a button with a sparkle sends to the service. Each variant names exactly the items it sends
/// (the same ids the finding carries); nothing else of the mailbox or the calendar goes with it.
/// `today` is "YYYY-MM-DD" and `time_zone` an IANA zone, the phone's.
#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum AiSparkle {
    /// To-dos and dates in these mails (at most 5): sender, subject and text of each.
    AddDates { message_ids: Vec<String>, today: String, time_zone: String },
    /// That day's events (title, time, place) and the open tasks due by then (title, due). `day` is
    /// "YYYY-MM-DD".
    PlanMyDay { day: String, today: String, time_zone: String },
    /// Looks for the place or meeting link of one event: its title and time, then the mails the
    /// assistant chooses to read (read tools only, a few steps).
    LookInMail { event_id: String, recurrence_id: Option<String>, today: String, time_zone: String },
    /// Whether one mail finishes or changes one task: the task's title and that mail.
    CheckTheMail { task_id: String, message_id: String, today: String, time_zone: String },
    /// Three directions a reply to this mail could take (the stage 2 task, unchanged).
    ReplyIdeas { message_id: String },
}

/// What a sparkle run would send, before it is sent. `text` is the request exactly as it goes out
/// (the part after the system text); what the user sees is what is sent.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct AiSparklePreview {
    pub host: String,
    pub model: String,
    /// Mails in it (0 for Plan my day and Look in mail).
    pub messages: u32,
    /// Calendar entries in it (events for Plan my day, the one event for Look in mail).
    pub events: u32,
    /// Tasks in it.
    pub tasks: u32,
    pub characters: u32,
    pub is_cut: bool,
    /// Who the mails are from ("Name <address>"), in order.
    pub senders: Vec<String>,
    /// The run may read more mail with the read tools (Look in mail): the chat's own yes is needed.
    pub reads_mail: bool,
    pub text: String,
}

/// Tokens as the service reported them; a field is `None` when it said nothing. Never a log line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, uniffi::Record)]
pub struct AiUsage {
    pub input_tokens: Option<u32>,
    pub output_tokens: Option<u32>,
    /// Reported cache reads, already included in the input count.
    pub cached_tokens: Option<u32>,
}

/// Whether a mail finishes or changes a task.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum AiVerdictKind {
    /// The mail finishes the task (the user may mark it done).
    Finishes,
    /// The mail changes the task (a new time, a new place, other terms).
    Changes,
    /// The mail has nothing to do with it.
    Unrelated,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct AiVerdict {
    pub kind: AiVerdictKind,
    /// One short sentence, as the service wrote it (data: shown as text only).
    pub reason: String,
}

/// Where Look in mail found the place or link: the mail and the text. No change is made.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct AiFound {
    pub message: AiMessageRef,
    /// The place or meeting link, one line of at most 300 characters.
    pub text: String,
}

/// What a sparkle run gave. Only the part that fits the action is filled.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct AiSparkleResult {
    /// A plain sentence for the card when there is nothing else to show ("nothing found").
    pub text: String,
    /// Cards, registered under this run: applied only by `ai_apply` / `ai_apply_all` on a tap.
    /// AddDates: new events and new tasks. PlanMyDay: new events.
    pub proposals: Vec<AiProposal>,
    /// ReplyIdeas.
    pub ideas: Vec<String>,
    /// LookInMail.
    pub found: Option<AiFound>,
    /// CheckTheMail.
    pub verdict: Option<AiVerdict>,
    /// The settings let a card be applied (the actions switch is on). When false, a card can only
    /// be shown, and the host opens the editor with it filled in.
    pub changes_allowed: bool,
    pub usage: Option<AiUsage>,
    pub host: String,
    pub model: String,
    /// What was sent: mails, characters (the first request; Look in mail may send more).
    pub messages: u32,
    pub characters: u32,
    pub is_cut: bool,
    /// Tool calls made (Look in mail).
    pub steps: u32,
}

/// One suggestion `ai_apply_all` could not do.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct AiBatchFailure {
    pub proposal_id: String,
    pub message: String,
}

/// What `ai_apply_all` did. The ones that worked stay done, whatever failed.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct AiBatchApplied {
    /// (proposal id, what `ai_apply` would have said), in order.
    pub applied: Vec<AiBatchItem>,
    pub failed: Vec<AiBatchFailure>,
    /// One Undo for everything that was applied and can be taken back; `None` when nothing can.
    pub undo_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct AiBatchItem {
    pub proposal_id: String,
    pub applied: AiApplied,
}

/// What `ai_undo_batch` did: every one it took back, and the ones it could not.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct AiBatchUndone {
    pub undone: Vec<String>,
    pub failed: Vec<AiBatchFailure>,
}
