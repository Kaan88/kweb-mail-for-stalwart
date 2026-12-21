//! What a suggestion of the chat is and does. The loop only builds one ([`propose`]); it is
//! applied ([`apply`]) and taken back ([`undo`]) through a [`Writer`], which only `ai_apply` and
//! `ai_undo` hold, called by the host when the user taps. Nothing here sends mail (a draft is only
//! saved, `drafts`); deleting is a card done by its own tap (`tasks`, `events`, `people`).
//!
//! No network code, no `Store` and no `Core` in this file.
//!
//! A suggestion can mark, star, tag, archive or move up to 50 messages of the cache, or add one
//! calendar entry. Mail is never moved into Trash, Junk or Drafts, and mail that is there is left
//! where it is, so that neither a change nor its Undo ever deletes or reports anything.

use std::collections::HashSet;

use chrono::{Datelike, NaiveDate, NaiveDateTime, NaiveTime};
use serde_json::Value;

use super::{
    abilities, drafts, events, mail_acts, people, pictures, prompts, scheduled, senders, tasks,
    tools::{
        bool_arg, check_id, id_arg, int_arg, optional_id, text_arg, zone_of, Env, Look, Reader, ACTIONS_OFF,
        MESSAGES_PER_CHANGE, NO_FOLDER, NO_MESSAGE,
    },
};
use crate::{
    compose::rules,
    model::{
        Action, Address, AiActionMode, AiApplied, AiChange, AiContactFields, AiMessageRef, AiProposal, AiRisk,
        AiToolKind, AwayMessage, Calendar, EventInput, Frequency, Mailbox, MessageHeader, RepeatRule,
    },
    Error, Result,
};

/// The only way anything is changed; held by ai_apply and ai_undo alone, never by the loop.
pub trait Writer {
    /// The implementation refuses Delete and Destroy.
    fn submit_all(&self, actions: &[Action]) -> Result<()>;
    fn set_label(&self, ids: &[String], label_id: &str, on: bool) -> Result<()>;
    /// Saves a new event and returns its id.
    fn save_event(&self, input: &EventInput) -> Result<String>;
    fn delete_event(&self, id: &str) -> Result<()>;
    /// Reads the filter rules and writes what `edit` makes of them, in one run (the write fails when
    /// they changed in between). `edit` giving None writes nothing (and gives None).
    fn edit_filters(
        &self,
        edit: &dyn Fn(&abilities::FilterRules) -> Result<Option<Vec<crate::filters::bulwark::Rule>>>,
    ) -> Result<Option<abilities::FiltersDone>>;
    /// Writes the away message as given and keeps the filters that ran running beside it. `strict`:
    /// refuse before writing when they could not, and fail when they could not be switched on again.
    fn set_away(&self, away: &AwayMessage, strict: bool) -> Result<()>;
    /// The away message as the server has it now.
    fn away(&self) -> Result<AwayMessage>;
    /// Makes a label named `name` with the keyword `id` and returns its id.
    fn create_label(&self, name: &str, id: &str) -> Result<String>;
    /// Removes a label the assistant made; refused while mail carries it.
    fn remove_new_label(&self, id: &str) -> Result<()>;
    /// Makes a folder and returns its id.
    fn create_folder(&self, name: &str, parent_id: Option<&str>) -> Result<String>;
    /// Deletes a folder the assistant made; refused while it holds mail or folders.
    fn remove_new_folder(&self, id: &str) -> Result<()>;
    /// Marks a task of the user's own calendar done or not done.
    fn set_task_done(&self, id: &str, done: bool) -> Result<()>;
    /// Moves a task's due time from `from` to `to` (start, all day), only while it is still `from`.
    /// `field` names the property to write (`due` or `start`); None lets the server's object
    /// decide. Returns the property written.
    fn change_task_due(&self, id: &str, from: (&str, bool), to: (&str, bool), field: Option<&str>) -> Result<String>;
    /// Reads the task, lets `check` refuse it, and destroys it only while nothing changed since
    /// that read. Returns the task as the server had it (JSON), to make it again with. When the
    /// answer to the destroy is lost, the task is read again: gone counts as deleted; when that
    /// read fails too, the error comes with the copy, since the task may be gone.
    fn delete_task(
        &self,
        id: &str,
        check: &dyn Fn(&crate::jmap::TaskFacts) -> Result<()>,
    ) -> std::result::Result<String, (Error, Option<String>)>;
    /// Makes an entry again from the server's JSON of it (its uid kept); returns the new id.
    fn recreate(&self, raw: &str) -> Result<String>;
    /// Changes an event (or one occurrence) from `before` to `after`, only the fields that differ,
    /// only while it is still `before`; already `after` is done. A meeting the user organises with
    /// guests is changed with an update to them; an invitation is refused.
    fn change_event_fields(
        &self,
        id: &str,
        recurrence_id: Option<&str>,
        before: &crate::model::AiEventFields,
        after: &crate::model::AiEventFields,
        role: crate::model::DeleteRole,
        guests: &[String],
    ) -> Result<()>;
    /// Reads the event, lets `check` refuse it, and deletes it (or the occurrence) as of that
    /// read. Returns what puts it back, None when the guests were told. When it is not known
    /// whether it was deleted, the error comes with that snapshot.
    #[allow(clippy::type_complexity)]
    fn delete_event_checked(
        &self,
        id: &str,
        recurrence_id: Option<&str>,
        check: &(dyn Fn(&crate::model::AiEventFields, crate::model::DeleteRole, &[String]) -> Result<()> + Sync),
    ) -> std::result::Result<Option<String>, (Error, Option<String>)>;
    /// Puts back what `delete_event_checked` kept.
    fn restore_event(&self, snapshot: &str) -> Result<()>;
    /// Makes the filters run (`on`) or stop, as the filter screen's switch does. Returns whether
    /// they ran before.
    fn set_filters_running(&self, on: bool) -> Result<bool>;
    /// Which script the server runs now and which one is the filters (their ids).
    fn filter_scripts(&self) -> Result<Scripts>;
    /// Makes `id` the script the server runs (None: none), only while `while_active` is the one
    /// that runs; when another one runs (the user changed it), nothing is done.
    fn activate_script_while(&self, id: Option<&str>, while_active: &str) -> Result<bool>;
    /// Reports the messages as spam (`is_spam`) or as not spam.
    fn report_spam(&self, ids: &[String], is_spam: bool) -> Result<()>;
    /// Moves the messages to the Trash (never destroys one).
    fn move_to_trash(&self, ids: &[String]) -> Result<()>;
    /// Marks every unread message of the folder read, as the folder's own "Mark all read" does,
    /// and returns the ids of the ones the phone kept: an Undo marks exactly those unread again.
    fn mark_folder_read(&self, _mailbox_id: &str) -> Result<Vec<String>> {
        Err(Error::invalid("mail cannot be changed here"))
    }
    /// Deletes these messages for good: at most [`mail_acts::DESTROY_MOST`], and only while each
    /// is in the Trash or Junk and nowhere else. The one way the assistant deletes mail; it is
    /// never part of `submit_all`.
    fn destroy_messages(&self, _ids: &[String]) -> Result<()> {
        Err(Error::invalid("mail cannot be deleted here"))
    }
    /// Answers an invitation; the server sends the reply to the organiser. With `expect`, only
    /// while the user's answer is still that one.
    fn respond_to_event(&self, id: &str, answer: &str, expect: Option<&str>) -> Result<()>;
    /// Leaves the list that sent the message, only while it still offers exactly what the card
    /// showed (the one-click host and the mail address).
    fn unsubscribe(&self, message_id: &str, expected: &ListWay) -> Result<()>;
    /// Makes a draft as `spec` says through the app's own compose path and stores it (it goes to
    /// Drafts on the server with the next pass). Never sends. Returns the draft as stored.
    fn save_chat_draft(&self, _spec: &super::drafts::DraftSpec) -> Result<crate::model::Draft> {
        Err(Error::invalid("drafts cannot be saved here"))
    }
    /// Throws away a draft the chat saved, only while it is still exactly `saved`; one that is
    /// gone already is as good as thrown away.
    fn discard_chat_draft(&self, _saved: &crate::model::Draft) -> Result<()> {
        Err(Error::invalid("drafts cannot be thrown away here"))
    }
    /// Makes a contact in the user's own address book with `uid`, or finds the one an earlier try
    /// made with it; returns its id.
    fn add_contact(&self, _contact: &crate::model::Contact, _uid: &str) -> Result<String> {
        Err(Error::invalid("contacts cannot be changed here"))
    }
    /// Changes a contact from `before` to `after` (the fields the chat shows), only what differs and
    /// only while it is still `before`, as of the state it was read at. Returns the touched
    /// properties of the card exactly as they were (JSON), for the Undo.
    /// None: it showed `after` already. When it is not known whether it was written, the error
    /// comes with that record.
    fn change_contact(
        &self,
        _id: &str,
        _before: &AiContactFields,
        _after: &AiContactFields,
    ) -> std::result::Result<Option<String>, (Error, Option<String>)> {
        Err((Error::invalid("contacts cannot be changed here"), None))
    }
    /// The id of the user's own contact made with `uid`, checked on the card itself; None when
    /// there is none or the lookup fails.
    fn contact_with_uid(&self, _uid: &str) -> Result<Option<String>> {
        Ok(None)
    }
    /// Puts back the properties `change_contact` kept, only while the contact still shows `after`.
    fn restore_contact(&self, _id: &str, _props: &str, _after: &AiContactFields) -> Result<()> {
        Err(Error::invalid("contacts cannot be changed here"))
    }
    /// Reads the contact, lets `check` refuse it, and deletes it as of that read. Returns the
    /// card as the server had it (JSON), to make it again with; when it is not known whether it
    /// was deleted, the error comes with that copy.
    fn delete_contact_checked(
        &self,
        _id: &str,
        _check: &dyn Fn(&crate::model::Contact) -> Result<()>,
    ) -> std::result::Result<String, (Error, Option<String>)> {
        Err((Error::invalid("contacts cannot be changed here"), None))
    }
    /// Makes a contact again from the server's JSON of it (its uid kept); returns the new id.
    fn recreate_contact(&self, _raw: &str) -> Result<String> {
        Err(Error::invalid("contacts cannot be changed here"))
    }
    /// Deletes a contact the chat made, only while it still shows `fields`.
    fn remove_new_contact(&self, _id: &str, _fields: &AiContactFields) -> Result<()> {
        Err(Error::invalid("contacts cannot be changed here"))
    }
    /// Renames a folder from `from` to `to`, only while it is still named `from`; already `to` is done.
    fn rename_folder(&self, _id: &str, _from: &str, _to: &str) -> Result<()> {
        Err(Error::invalid("folders cannot be changed here"))
    }
    /// Moves a folder from the parent `from` into `to` (None: the top level), only while it is still
    /// in `from`; already in `to` is done.
    fn move_folder(&self, _id: &str, _from: Option<&str>, _to: Option<&str>) -> Result<()> {
        Err(Error::invalid("folders cannot be changed here"))
    }
    /// Deletes a folder without its mail: refused while it holds mail or folders.
    fn delete_folder(&self, _id: &str) -> Result<()> {
        Err(Error::invalid("folders cannot be changed here"))
    }
    /// Switches new-mail notifications of a folder on or off, as the folder's bell in the app does.
    fn set_folder_notify(&self, _id: &str, _on: bool) -> Result<()> {
        Err(Error::invalid("folders cannot be changed here"))
    }
    /// Takes a label off the user's list, as the app's own delete does (mail keeps the keyword).
    fn delete_label(&self, _id: &str) -> Result<()> {
        Err(Error::invalid("labels cannot be changed here"))
    }
    /// Puts a label back on the list, only while no label has its id or its name.
    fn restore_label(&self, _label: &crate::model::Label) -> Result<()> {
        Err(Error::invalid("labels cannot be changed here"))
    }
    /// Takes a scheduled message back through the app's own cancel: not sent, a draft in Drafts
    /// again. Never sends anything.
    fn cancel_scheduled(&self, _id: &str) -> Result<()> {
        Err(Error::invalid("scheduled messages cannot be changed here"))
    }
    /// Lets remote pictures in mail from `address` load without a tap (the user's own account).
    fn trust_sender(&self, _address: &str) -> Result<()> {
        Err(Error::invalid("the trusted senders cannot be changed here"))
    }
    /// Takes `address` off the trusted senders.
    fn untrust_sender(&self, _address: &str) -> Result<()> {
        Err(Error::invalid("the trusted senders cannot be changed here"))
    }
    /// The addresses the user sends as, as the server has them now (`senders` checks them).
    fn identities_now(&self) -> Result<Vec<crate::model::IdentityDetail>> {
        Err(Error::invalid("sending addresses cannot be changed here"))
    }
    /// Writes the name, reply-to and signature of the sending address `id` as given; the server
    /// keeps what does not differ. Never its address.
    fn save_identity(&self, _id: &str, _fields: &crate::model::AiIdentityFields) -> Result<()> {
        Err(Error::invalid("sending addresses cannot be changed here"))
    }
    /// The masked addresses as the server has them now.
    fn masked_now(&self) -> Result<crate::model::MaskedAddresses> {
        Err(Error::invalid("masked addresses cannot be changed here"))
    }
    /// Has the server make a masked address with this note and site; returns the address.
    fn create_masked_address(&self, _description: &str, _for_domain: &str) -> Result<String> {
        Err(Error::invalid("masked addresses cannot be changed here"))
    }
    /// Switches a masked address on or off and, with `description`, changes its note.
    fn update_masked_address(&self, _id: &str, _enabled: bool, _description: Option<&str>) -> Result<()> {
        Err(Error::invalid("masked addresses cannot be changed here"))
    }
    /// Deletes a masked address for good.
    fn delete_masked_address(&self, _id: &str) -> Result<()> {
        Err(Error::invalid("masked addresses cannot be changed here"))
    }
}

/// The scripts as the server has them: the one it runs and the filters' own.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Scripts {
    pub active: Option<String>,
    pub filters: Option<String>,
    /// The away message answers (on its own, or inside the filters).
    pub away_on: bool,
    /// The away message's own script.
    pub vacation: Option<String>,
}

/// The way out of a list as a card showed it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ListWay {
    pub one_click_host: Option<String>,
    pub mail_to: Option<String>,
    pub mail_subject: Option<String>,
    pub mail_body: Option<String>,
}

/// How an applied change is taken back.
#[derive(Debug, Clone, PartialEq)]
pub enum Undo {
    Actions(Vec<Action>),
    Label {
        ids: Vec<String>,
        label_id: String,
        on: bool,
    },
    Event {
        id: String,
    },
    /// The filter rules as JSON lists: put back `before` while they are still `after`.
    Filters {
        before: String,
        after: String,
    },
    /// The away message as it was, while the server still has what was set.
    Away {
        before: AwayMessage,
        set: AwayMessage,
    },
    NewLabel {
        id: String,
    },
    NewFolder {
        id: String,
    },
    TaskDone {
        id: String,
        done: bool,
    },
    TaskDue {
        id: String,
        from: (String, bool),
        to: (String, bool),
        /// The property the change wrote, so that the Undo writes the same one.
        field: String,
    },
    /// A deleted task made again from the server's JSON of it (a new id, the same uid).
    Recreate {
        raw: String,
    },
    /// An event's fields set back from `from` to `to`, only while they are still `from`.
    EventFields {
        id: String,
        recurrence_id: Option<String>,
        from: crate::model::AiEventFields,
        to: crate::model::AiEventFields,
        /// The role the card showed: the Undo tells the guests again as the change did.
        role: crate::model::DeleteRole,
        /// The guests the card named: the Undo goes only while they are the same.
        guests: Vec<String>,
    },
    /// A deleted event or occurrence put back from its snapshot.
    RestoreEvent {
        snapshot: String,
    },
    /// Messages marked not spam again, then moved back where they were.
    NotSpam {
        ids: Vec<String>,
        back: Vec<Action>,
    },
    /// Messages the chat marked not spam, reported as spam again (back into Junk).
    Spam {
        ids: Vec<String>,
    },
    /// A block rule taken out again (the filters as they were), and the filters stopped again when
    /// they did not run before.
    Unblock {
        before: String,
        after: String,
        /// The script that ran before the block (None: none), put back while the filters still run.
        previous_active: Option<String>,
        filters_id: Option<String>,
        /// The away message answered before the block: it answers again after the Undo.
        away_was_on: bool,
    },
    /// The answer to an invitation sent again as it was (another reply to the organiser).
    Answer {
        id: String,
        answer: String,
        /// The answer the change sent: the Undo goes only while it is still that one.
        expect: String,
    },
    /// A draft the chat saved, thrown away while it is still as it was saved.
    Draft {
        saved: Box<crate::model::Draft>,
    },
    /// A contact the chat made, deleted while it still shows `fields`.
    NewContact {
        id: String,
        fields: AiContactFields,
    },
    /// A contact's touched properties put back exactly (`props`, JSON), only while it shows `after`.
    ContactRestore {
        id: String,
        props: String,
        after: AiContactFields,
    },
    /// A deleted contact made again from the server's JSON of it (a new id, the same uid).
    RecreateContact {
        raw: String,
    },
    /// A folder renamed back from `from` to `to`, only while it is still named `from`.
    FolderName {
        id: String,
        from: String,
        to: String,
    },
    /// A folder moved back from the parent `from` to `to` (None: the top level), only while it is
    /// still in `from`.
    FolderParent {
        id: String,
        from: Option<String>,
        to: Option<String>,
    },
    /// A deleted empty folder made again, empty, with its name in its place (a new id).
    RecreateFolder {
        name: String,
        parent_id: Option<String>,
    },
    /// A folder's notifications switched back to `on`.
    FolderNotify {
        id: String,
        on: bool,
    },
    /// A label put back on the list.
    RestoreLabel {
        label: crate::model::Label,
    },
    /// A sender trusted with pictures again.
    Trust {
        address: String,
    },
    /// A sender the chat trusted taken off the list again.
    Untrust {
        address: String,
    },
    /// A sending address set back to `before`, only while it still shows `after`.
    IdentityRestore {
        id: String,
        before: crate::model::AiIdentityFields,
        after: crate::model::AiIdentityFields,
    },
    /// A masked address set back to `before`, only while it still shows `after`.
    MaskedRestore {
        id: String,
        before: crate::model::AiMaskedFields,
        after: crate::model::AiMaskedFields,
    },
}

/// More messages than this in one change and its card warns ([`AiRisk::Confirm`]).
const CONFIRM_ABOVE: usize = 10;
/// Limits of a new calendar entry.
const TITLE_CHARS: usize = 300;
const LOCATION_CHARS: usize = 500;
const DESCRIPTION_CHARS: usize = 4_000;
/// The longest entry, in minutes (31 days).
const MOST_MINUTES: u64 = 44_640;
pub(super) const LOCAL_FORMAT: &str = "%Y-%m-%dT%H:%M:%S";

const NO_IDS: &str = "name at least one message in 'message_ids'";
const NOT_A_LIST: &str = "the argument 'message_ids' must be a list of message ids";
const TOO_MANY: &str = "one suggestion can name at most 50 messages; suggest fewer at a time";
const NO_ARCHIVE: &str = "the account has no Archive folder";
const NEVER_DELETES: &str = "the assistant never deletes mail: nothing can be moved to Trash";
const NEVER_JUNK: &str = "the assistant never reports spam: nothing can be moved to Junk";
const NEVER_DRAFTS: &str = "the assistant never moves mail into Drafts";
const LEFT_ALONE: &str = "mail in Trash, Junk or Drafts is left where it is";
const NOT_ONE_FOLDER: &str = "a message that is in more than one folder cannot be moved by the assistant";
const ONE_MARK: &str = "give exactly one of 'read' and 'starred'";
const NO_LABEL: &str = "there is no such label; use an id from list_labels, or suggest a new one with create_label";
const NO_CALENDAR: &str = "there is no such calendar; use an id from list_events";
const READ_ONLY: &str = "that calendar cannot be added to";
const NO_WRITABLE: &str = "the user has no calendar that can be added to";
const BAD_START: &str = "the argument 'start' must be a local date and time such as 2026-11-12T10:00:00";
/// The most reminders of a new entry, and how long before its start one may be (four weeks).
pub(super) const REMINDERS: usize = 3;
const MOST_REMINDER: u64 = 40_320;
/// The most of a repeat: every this many days, weeks, months or years; this many times.
const MOST_INTERVAL: u64 = 99;
const MOST_COUNT: u64 = 999;
const WEEKDAYS: [&str; 7] = ["mo", "tu", "we", "th", "fr", "sa", "su"];
const BAD_REPEAT: &str = "the argument 'repeat' must be an object with a frequency";
const BAD_FREQUENCY: &str = "the repeat's 'frequency' must be daily, weekly, monthly or yearly";
const BAD_INTERVAL: &str = "the repeat's 'interval' must be between 1 and 99";
const BAD_WEEKDAYS: &str = "the repeat's 'weekdays' must be a list of mo, tu, we, th, fr, sa, su";
const WEEKDAYS_WEEKLY: &str = "weekdays can only be given for a weekly repeat";
const BAD_UNTIL: &str = "the repeat's 'until' must be a local date such as 2026-12-31, on or after the start";
const BAD_COUNT: &str = "the repeat's 'count' must be between 1 and 999";
const UNTIL_OR_COUNT: &str = "a repeat ends on a date or after a number of times, not both";
const BAD_REMINDERS: &str =
    "the argument 'reminders' must be a list of at most 3 numbers of minutes before the start, each at most 40320";
const UNDATED: &str = "a task without a due date cannot repeat or have reminders";
const NOT_A_CHANGE: &str = "that tool suggests no change";
const GONE: &str = "one of these messages is no longer there";

fn refuse<T>(sentence: &str) -> Result<T> {
    Err(Error::invalid(sentence))
}

/// A message as a card or a chip names it, from the cache, with the name of its first folder.
pub(crate) fn message_ref(header: &MessageHeader, folders: &[Mailbox]) -> AiMessageRef {
    let first = header.mailbox_ids.first();
    AiMessageRef {
        id: header.id.clone(),
        thread_id: header.thread_id.clone(),
        subject: header.subject.clone(),
        from: rules::address_text(&Address { name: header.from_name.clone(), email: header.from_email.clone() }),
        mailbox_name: first
            .and_then(|id| folders.iter().find(|f| &f.id == id))
            .map_or(String::new(), |f| f.name.clone()),
    }
}

/// Validates a change tool's arguments against the cache and builds the card. Err(Invalid) = a sentence for the model.
pub fn propose(reader: &dyn Reader, env: &Env<'_>, kind: AiToolKind, args: &serde_json::Value) -> Result<AiChange> {
    if env.actions != AiActionMode::AskFirst {
        return refuse(ACTIONS_OFF);
    }
    let look = Look(reader);
    match kind {
        AiToolKind::Archive | AiToolKind::Move | AiToolKind::Mark | AiToolKind::Tag => {}
        AiToolKind::AddEvent => return new_event(&look, env, args),
        AiToolKind::AddTask => return new_task(&look, env, args),
        AiToolKind::AddFilter
        | AiToolKind::ChangeFilter
        | AiToolKind::ToggleFilter
        | AiToolKind::SetAway
        | AiToolKind::EndAway
        | AiToolKind::CreateLabel
        | AiToolKind::CreateFolder
        | AiToolKind::RenameFolder
        | AiToolKind::MoveFolder
        | AiToolKind::DeleteFolder
        | AiToolKind::FolderNotifications
        | AiToolKind::DeleteLabel
        | AiToolKind::MoveFilter
        | AiToolKind::RemoveFilter => return abilities::propose(&look, env, kind, args),
        AiToolKind::MarkTask | AiToolKind::ChangeTaskDue | AiToolKind::DeleteTask => {
            return tasks::propose(&look, env, kind, args)
        }
        AiToolKind::ChangeEvent | AiToolKind::DeleteEvent => return events::propose(&look, env, kind, args),
        AiToolKind::AnswerInvitation
        | AiToolKind::ReportSpam
        | AiToolKind::BlockSender
        | AiToolKind::Unsubscribe
        | AiToolKind::MoveToTrash
        | AiToolKind::MarkFolderRead
        | AiToolKind::NotSpam
        | AiToolKind::DeleteForever => return mail_acts::propose(&look, env, kind, args),
        AiToolKind::SaveDraft => return drafts::propose(&look, env, args),
        AiToolKind::AddContact | AiToolKind::ChangeContact | AiToolKind::DeleteContact => {
            return people::propose(&look, kind, args)
        }
        AiToolKind::CancelScheduled => return scheduled::propose(&look, args),
        AiToolKind::TrustSender | AiToolKind::UntrustSender => {
            return pictures::propose(&look, kind == AiToolKind::UntrustSender, args)
        }
        AiToolKind::ChangeSendingAddress
        | AiToolKind::CreateMaskedAddress
        | AiToolKind::ChangeMaskedAddress
        | AiToolKind::DeleteMaskedAddress => return senders::propose(&look, kind, args),
        _ => return refuse(NOT_A_CHANGE),
    }
    let ids = ids_arg(args)?;
    let folders = look.folders()?;
    let mut headers = Vec::with_capacity(ids.len());
    for id in &ids {
        headers.push(look.header(id)?.ok_or_else(|| Error::invalid(NO_MESSAGE))?);
    }
    let messages: Vec<AiMessageRef> = headers.iter().map(|h| message_ref(h, &folders)).collect();
    match kind {
        AiToolKind::Archive => {
            archive_folder(&folders)?;
            headers.iter().try_for_each(|h| movable(h, &folders))?;
            Ok(AiChange::Archive { messages })
        }
        AiToolKind::Move => {
            let target = target_folder(&folders, &id_arg(args, "folder_id")?)?;
            headers.iter().try_for_each(|h| movable(h, &folders))?;
            Ok(AiChange::Move { messages, mailbox_id: target.id.clone(), mailbox_name: target.name.clone() })
        }
        AiToolKind::Mark => match (bool_arg(args, "read")?, bool_arg(args, "starred")?) {
            (Some(read), None) => Ok(AiChange::MarkRead { messages, read }),
            (None, Some(on)) => Ok(AiChange::Star { messages, on }),
            _ => refuse(ONE_MARK),
        },
        AiToolKind::Tag => {
            let label_id = id_arg(args, "label_id")?;
            let Some(label) = look.labels()?.into_iter().find(|l| l.id == label_id) else {
                return refuse(NO_LABEL);
            };
            let Some(on) = bool_arg(args, "on")? else {
                return refuse("the argument 'on' is missing");
            };
            Ok(AiChange::Tag { messages, label_id: label.id, label_name: label.name, on })
        }
        _ => refuse(NOT_A_CHANGE),
    }
}

/// 1 to 50 distinct ids, in the order given.
pub(super) fn ids_arg(args: &Value) -> Result<Vec<String>> {
    let list = match args.get("message_ids") {
        Some(Value::Array(list)) => list,
        None | Some(Value::Null) => return refuse(NO_IDS),
        Some(_) => return refuse(NOT_A_LIST),
    };
    // Not even looked at: a list this long is no honest suggestion.
    if list.len() > 4 * MESSAGES_PER_CHANGE {
        return refuse(TOO_MANY);
    }
    let (mut seen, mut ids) = (HashSet::new(), Vec::new());
    for item in list {
        let Some(text) = item.as_str() else {
            return refuse(NOT_A_LIST);
        };
        let id = check_id(text, "message_ids")?;
        if seen.insert(id.clone()) {
            ids.push(id);
        }
    }
    match ids.len() {
        0 => refuse(NO_IDS),
        n if n > MESSAGES_PER_CHANGE => refuse(TOO_MANY),
        _ => Ok(ids),
    }
}

fn archive_folder(folders: &[Mailbox]) -> Result<&Mailbox> {
    folders.iter().find(|f| role_of(f).as_deref() == Some("archive")).ok_or_else(|| Error::invalid(NO_ARCHIVE))
}

pub(super) fn role_of(folder: &Mailbox) -> Option<String> {
    folder.role.as_deref().map(|r| r.trim().to_ascii_lowercase())
}

/// Why nothing goes into this folder, if nothing does.
fn kept_out(folder: &Mailbox) -> Option<&'static str> {
    match role_of(folder).as_deref() {
        Some("trash") => Some(NEVER_DELETES),
        Some("junk") => Some(NEVER_JUNK),
        Some("drafts") => Some(NEVER_DRAFTS),
        _ => None,
    }
}

/// The folder a move goes to: it is there, and it is not Trash, Junk or Drafts.
fn target_folder<'a>(folders: &'a [Mailbox], id: &str) -> Result<&'a Mailbox> {
    let target = folders.iter().find(|f| f.id == id).ok_or_else(|| Error::invalid(NO_FOLDER))?;
    match kept_out(target) {
        Some(sentence) => refuse(sentence),
        None => Ok(target),
    }
}

/// A message can be archived or moved when it is in exactly one folder (so that Undo can put
/// it back) and that folder is not Trash, Junk or Drafts (so that Undo never moves into one).
pub(super) fn movable(header: &MessageHeader, folders: &[Mailbox]) -> Result<()> {
    let [only] = header.mailbox_ids.as_slice() else {
        return refuse(NOT_ONE_FOLDER);
    };
    match folders.iter().find(|f| &f.id == only) {
        None => refuse("the folder of one of these messages is not known"),
        Some(folder) if kept_out(folder).is_some() => refuse(LEFT_ALONE),
        Some(_) => Ok(()),
    }
}

/// The calendar a new entry goes to: the one named, else the default, else the first the user
/// may write to.
fn calendar_for<'a>(calendars: &'a [Calendar], id: Option<&str>) -> Result<&'a Calendar> {
    match id {
        Some(id) => match calendars.iter().find(|c| c.id == id) {
            None => refuse(NO_CALENDAR),
            Some(c) if !c.may_write => refuse(READ_ONLY),
            Some(c) => Ok(c),
        },
        None => calendars
            .iter()
            .find(|c| c.is_default && c.may_write)
            .or_else(|| calendars.iter().find(|c| c.may_write))
            .ok_or_else(|| Error::invalid(NO_WRITABLE)),
    }
}

/// `2026-11-12T10:00:00`, `2026-11-12T10:00` or the bare date; the flag says it was only a date.
pub(super) fn parse_start(text: &str) -> Option<(NaiveDateTime, bool)> {
    let at = match text.len() {
        19 => (NaiveDateTime::parse_from_str(text, LOCAL_FORMAT).ok()?, false),
        16 => (NaiveDateTime::parse_from_str(text, "%Y-%m-%dT%H:%M").ok()?, false),
        10 => (NaiveDate::parse_from_str(text, "%Y-%m-%d").ok()?.and_time(NaiveTime::MIN), true),
        _ => return None,
    };
    (1970..=2200).contains(&at.0.year()).then_some(at)
}

fn new_event(look: &Look<'_>, env: &Env<'_>, args: &Value) -> Result<AiChange> {
    zone_of(env.zone)?;
    let short = |key: &str, most: usize, long: &str| -> Result<String> {
        let text = prompts::flatten(text_arg(args, key)?.unwrap_or("")).trim().to_string();
        if text.chars().count() > most {
            return refuse(long);
        }
        Ok(text)
    };
    let title = short("title", TITLE_CHARS, "the title is too long")?;
    if title.is_empty() {
        return refuse("the argument 'title' is missing");
    }
    let location = short("location", LOCATION_CHARS, "the location is too long")?;
    let description = text_arg(args, "description")?.unwrap_or("").trim().to_string();
    if description.chars().count() > DESCRIPTION_CHARS {
        return refuse("the description is too long; write at most 4,000 characters");
    }
    let is_task = bool_arg(args, "is_task")?.unwrap_or(false);
    let Some((start, only_date)) = parse_start(text_arg(args, "start")?.unwrap_or("").trim()) else {
        return refuse(BAD_START);
    };
    let all_day = bool_arg(args, "all_day")?.unwrap_or(only_date);
    let minutes = int_arg(args, "duration_minutes")?;
    if minutes.is_some_and(|m| !(1..=MOST_MINUTES).contains(&m)) {
        return refuse("the argument 'duration_minutes' must be between 1 and 44640");
    }
    // All day: whole days from midnight. A task has no length.
    let start = if all_day { start.date().and_time(NaiveTime::MIN) } else { start };
    let duration_secs = match (is_task, all_day) {
        (true, _) => 0,
        (false, true) => minutes.map_or(1, |m| m.div_ceil(1_440)) * 86_400,
        (false, false) => minutes.unwrap_or(60) * 60,
    };
    let repeat = repeat_arg(args, start.date())?;
    let alert_minutes = reminders_arg(args)?;
    let calendars = look.calendars()?;
    let calendar = calendar_for(&calendars, optional_id(args, "calendar_id")?.as_deref())?;
    Ok(AiChange::AddEvent {
        input: EventInput {
            calendar_id: calendar.id.clone(),
            title,
            location,
            description,
            start: start.format(LOCAL_FORMAT).to_string(),
            time_zone: Some(env.zone.to_string()),
            duration_secs,
            all_day,
            is_task,
            repeat,
            alert_minutes,
        },
        calendar_name: calendar.name.clone(),
    })
}

/// A new task: a title, a due date or time if there is one (and with one, perhaps a repeat and
/// reminders), nobody invited, in a calendar the user may write to. The same change as an event with `is_task`, so it is applied,
/// taken back and (in a chat the user switched to automatic) done by the same path.
fn new_task(look: &Look<'_>, env: &Env<'_>, args: &Value) -> Result<AiChange> {
    zone_of(env.zone)?;
    let title = prompts::flatten(text_arg(args, "title")?.unwrap_or("")).trim().to_string();
    if title.is_empty() {
        return refuse("the argument 'title' is missing");
    }
    if title.chars().count() > TITLE_CHARS {
        return refuse("the title is too long");
    }
    let description = text_arg(args, "description")?.unwrap_or("").trim().to_string();
    if description.chars().count() > DESCRIPTION_CHARS {
        return refuse("the description is too long; write at most 4,000 characters");
    }
    // No due time at all is a task without a date.
    let (start, all_day) = match text_arg(args, "due")?.map(str::trim).filter(|t| !t.is_empty()) {
        None => (String::new(), false),
        Some(due) => match parse_start(due) {
            Some((at, only_date)) => (at.format(LOCAL_FORMAT).to_string(), only_date),
            None => {
                return refuse("the argument 'due' must be a local date or date and time such as 2026-11-12T10:00:00")
            }
        },
    };
    let (repeat, alert_minutes) = match parse_start(&start) {
        Some((due, _)) => (repeat_arg(args, due.date())?, reminders_arg(args)?),
        None if has_arg(args, "repeat") || has_arg(args, "reminders") => return refuse(UNDATED),
        None => (None, Vec::new()),
    };
    let calendars = look.calendars()?;
    let calendar = calendar_for(&calendars, optional_id(args, "calendar_id")?.as_deref())?;
    Ok(AiChange::AddEvent {
        input: EventInput {
            calendar_id: calendar.id.clone(),
            title,
            location: String::new(),
            description,
            start,
            time_zone: Some(env.zone.to_string()),
            duration_secs: 0,
            all_day,
            is_task: true,
            repeat,
            alert_minutes,
        },
        calendar_name: calendar.name.clone(),
    })
}

/// An argument that is given (not left out, not null).
fn has_arg(args: &Value, key: &str) -> bool {
    !matches!(args.get(key), None | Some(Value::Null))
}

/// The repeat of a new entry whose first day is `first`: None when it is left out.
fn repeat_arg(args: &Value, first: NaiveDate) -> Result<Option<RepeatRule>> {
    let repeat = match args.get("repeat") {
        None | Some(Value::Null) => return Ok(None),
        Some(Value::Object(repeat)) => Value::Object(repeat.clone()),
        Some(_) => return refuse(BAD_REPEAT),
    };
    let frequency = match text_arg(&repeat, "frequency").map_err(|_| Error::invalid(BAD_FREQUENCY))? {
        None => return refuse(BAD_REPEAT),
        Some(text) => match text.trim().to_ascii_lowercase().as_str() {
            "daily" => Frequency::Daily,
            "weekly" => Frequency::Weekly,
            "monthly" => Frequency::Monthly,
            "yearly" => Frequency::Yearly,
            _ => return refuse(BAD_FREQUENCY),
        },
    };
    let interval = int_arg(&repeat, "interval").map_err(|_| Error::invalid(BAD_INTERVAL))?.unwrap_or(1);
    if !(1..=MOST_INTERVAL).contains(&interval) {
        return refuse(BAD_INTERVAL);
    }
    let by_day = match repeat.get("weekdays") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(days)) => {
            let mut named = Vec::new();
            for day in days {
                let day = day.as_str().map(|d| d.trim().to_ascii_lowercase()).unwrap_or_default();
                let Some(at) = WEEKDAYS.iter().position(|w| *w == day) else { return refuse(BAD_WEEKDAYS) };
                named.push(at);
            }
            named.sort_unstable();
            named.dedup();
            named.into_iter().map(|at| WEEKDAYS[at].to_string()).collect()
        }
        Some(_) => return refuse(BAD_WEEKDAYS),
    };
    let until = match text_arg(&repeat, "until").map_err(|_| Error::invalid(BAD_UNTIL))? {
        None => None,
        Some(text) if text.trim().is_empty() => None,
        Some(text) => match parse_start(text.trim()) {
            Some((at, true)) => Some(at.date().format("%Y-%m-%d").to_string()),
            _ => return refuse(BAD_UNTIL),
        },
    };
    let count = int_arg(&repeat, "count").map_err(|_| Error::invalid(BAD_COUNT))?;
    if count.is_some_and(|c| !(1..=MOST_COUNT).contains(&c)) {
        return refuse(BAD_COUNT);
    }
    let rule = RepeatRule { frequency, interval: interval as u32, by_day, until, count: count.map(|c| c as u32) };
    repeat_fits(&rule, first)?;
    Ok(Some(rule))
}

/// Whether a repeat is one a card can show and the calendar takes, for an entry whose first day
/// is `first`. Checked when it is suggested and again at the tap.
fn repeat_fits(rule: &RepeatRule, first: NaiveDate) -> Result<()> {
    if !(1..=MOST_INTERVAL).contains(&u64::from(rule.interval)) {
        return refuse(BAD_INTERVAL);
    }
    if rule.by_day.iter().any(|d| !WEEKDAYS.contains(&d.as_str())) {
        return refuse(BAD_WEEKDAYS);
    }
    if !rule.by_day.is_empty() && rule.frequency != Frequency::Weekly {
        return refuse(WEEKDAYS_WEEKLY);
    }
    if let Some(until) = &rule.until {
        match parse_start(until) {
            Some((at, true)) if at.date() >= first => {}
            _ => return refuse(BAD_UNTIL),
        }
    }
    if rule.count.is_some_and(|c| !(1..=MOST_COUNT).contains(&u64::from(c))) {
        return refuse(BAD_COUNT);
    }
    if rule.until.is_some() && rule.count.is_some() {
        return refuse(UNTIL_OR_COUNT);
    }
    Ok(())
}

/// The reminders of a new entry, minutes before its start, soonest last, each once.
fn reminders_arg(args: &Value) -> Result<Vec<u32>> {
    let list = match args.get("reminders") {
        None | Some(Value::Null) => return Ok(Vec::new()),
        Some(Value::Array(list)) if list.len() <= 4 * REMINDERS => list,
        Some(_) => return refuse(BAD_REMINDERS),
    };
    let mut minutes = Vec::new();
    for item in list {
        let one = json_minutes(item).ok_or_else(|| Error::invalid(BAD_REMINDERS))?;
        if !minutes.contains(&one) {
            minutes.push(one);
        }
    }
    minutes.sort_unstable_by(|a, b| b.cmp(a));
    reminders_fit(&minutes)?;
    Ok(minutes)
}

fn json_minutes(item: &Value) -> Option<u32> {
    let n = int_arg(&serde_json::json!({ "m": item }), "m").ok()??;
    (n <= MOST_REMINDER).then_some(n as u32)
}

/// At most three reminders, each once, none further ahead than four weeks.
fn reminders_fit(minutes: &[u32]) -> Result<()> {
    let distinct: HashSet<&u32> = minutes.iter().collect();
    if minutes.len() > REMINDERS
        || distinct.len() != minutes.len()
        || minutes.iter().any(|m| u64::from(*m) > MOST_REMINDER)
    {
        return refuse(BAD_REMINDERS);
    }
    Ok(())
}

/// What the card of a new entry promised beyond its time and calendar: a repeat and reminders
/// as a suggestion can make them, and neither on a task without a due date.
fn extras_fit(input: &EventInput) -> Result<()> {
    if input.repeat.is_none() && input.alert_minutes.is_empty() {
        return Ok(());
    }
    let Some((start, _)) = parse_start(&input.start) else { return refuse(UNDATED) };
    if let Some(rule) = &input.repeat {
        repeat_fits(rule, start.date())?;
    }
    reminders_fit(&input.alert_minutes)
}

fn messages_of(change: &AiChange) -> &[AiMessageRef] {
    match change {
        AiChange::Archive { messages }
        | AiChange::Move { messages, .. }
        | AiChange::MarkRead { messages, .. }
        | AiChange::Star { messages, .. }
        | AiChange::Tag { messages, .. } => messages,
        _ => &[],
    }
}

/// Confirm above 10 messages, else Change.
pub fn risk(change: &AiChange) -> AiRisk {
    if abilities::is_own(change) {
        return abilities::risk(change);
    }
    if tasks::is_own(change) {
        return tasks::risk(change);
    }
    if events::is_own(change) {
        return events::risk(change);
    }
    if mail_acts::is_own(change) {
        return AiRisk::Confirm;
    }
    if drafts::is_own(change) {
        return AiRisk::Change;
    }
    if people::is_own(change) {
        return people::risk(change);
    }
    if scheduled::is_own(change) {
        return scheduled::risk(change);
    }
    if pictures::is_own(change) {
        return pictures::risk(change);
    }
    if senders::is_own(change) {
        return senders::risk(change);
    }
    if messages_of(change).len() > CONFIRM_ABOVE {
        AiRisk::Confirm
    } else {
        AiRisk::Change
    }
}

/// Whether a change may be applied without a tap when the user switched automatic changes on for
/// the chat. An explicit allow-list: a kind that is not named here asks, in every mode. Only what
/// stays inside the mailbox, is not mailed to anyone and is taken back by [`undo`] is named, and
/// not a change of more than [`CONFIRM_ABOVE`] messages (its card asks first, as always).
///
/// A new calendar entry is named too (owner), a new task included (`add_task` makes the same
/// `AddEvent` with `is_task`): it is made in the user's own calendar, has no
/// participants (so saving mails no invitation: `EventInput` has no way to name any), and its
/// Undo deletes it again. One that repeats is not named: it always waits for the user's tap
/// (M14), since it fills the calendar far ahead. Reminders alone do not change that. Anything in a shared calendar is not a change of the
/// chat at all. Marking a task, a new due time and deleting a task (`tasks`) are changes of the
/// chat that always ask (owner, 2026-12-06: task titles can come from invitations); a new kind
/// asks until it is named here.
///
/// A filter rule, the away message, a new label and a new folder (`abilities`) are never named
/// (owner, 2026-12-06): they change what happens to mail still to come, or what others receive.
/// Neither is a draft nor any change of a contact (`drafts`, `people`; owner, 2026-12-06).
/// Nor taking a scheduled message back or a change of the trusted senders (`scheduled`,
/// `pictures`; M14): the first is a Confirm card, and pictures tell a sender the mail was opened.
/// Nor any change of a sending address or a masked address (`senders`; M14): what others receive
/// from the user, and where their replies go, is never changed without a tap.
pub fn automatic(change: &AiChange, risk: AiRisk) -> bool {
    risk == AiRisk::Change
        && match change {
            AiChange::MarkRead { .. }
            | AiChange::Star { .. }
            | AiChange::Tag { .. }
            | AiChange::Archive { .. }
            | AiChange::Move { .. } => true,
            AiChange::AddEvent { input, .. } => input.repeat.is_none(),
            _ => false,
        }
}

/// Builds a suggestion with its core-decided risk and automatic-change flag, so the UI never
/// duplicates the allow-list in [`automatic`].
pub fn proposal(id: String, change: AiChange) -> AiProposal {
    let risk = risk(&change);
    let can_auto = automatic(&change, risk);
    AiProposal { id, risk, change, can_auto }
}

/// The one mail action a change means for one message; None for a tag and a calendar entry.
fn action_for(change: &AiChange, id: &str) -> Option<Action> {
    let message_id = id.to_string();
    Some(match change {
        AiChange::Archive { .. } => Action::Archive { message_id },
        AiChange::Move { mailbox_id, .. } => Action::Move { message_id, mailbox_id: mailbox_id.clone() },
        AiChange::MarkRead { read: true, .. } => Action::MarkRead { message_id },
        AiChange::MarkRead { read: false, .. } => Action::MarkUnread { message_id },
        AiChange::Star { on: true, .. } => Action::Flag { message_id },
        AiChange::Star { on: false, .. } => Action::Unflag { message_id },
        _ => return None,
    })
}

/// The mail actions a change stands for: only MarkRead, MarkUnread, Archive, Flag, Unflag, Move.
pub fn actions_of(change: &AiChange) -> Vec<Action> {
    messages_of(change).iter().filter_map(|m| action_for(change, &m.id)).collect()
}

/// What [`apply`] did.
pub struct Applied {
    pub result: Result<AiApplied>,
    /// What to take back, also after a failed mail change.
    pub undo: Option<Undo>,
}

/// What applying a change comes to, worked out from the state as it is now.
enum Plan {
    /// Everything is already as the change wants it.
    Nothing,
    Mail {
        actions: Vec<Action>,
        back: Vec<Action>,
    },
    Label {
        ids: Vec<String>,
        label_id: String,
        on: bool,
    },
    Event(EventInput),
}

/// A draft card the user edited before the tap: the edit is checked against the card
/// ([drafts::edited]), the card against the mailbox now as [apply] does, and the edited draft is
/// saved once. Anything but a draft card is refused.
pub fn apply_edited(
    reader: &dyn Reader,
    writer: &dyn Writer,
    change: &AiChange,
    edit: &crate::model::AiDraftEdit,
) -> Applied {
    match drafts::edited(change, edit) {
        Ok(edited) => drafts::apply_as(&Look(reader), writer, change, &edited),
        Err(e) => Applied { result: Err(e), undo: None },
    }
}

/// Reads the state now, validates again, acts once.
pub fn apply(reader: &dyn Reader, writer: &dyn Writer, change: &AiChange) -> Applied {
    let done = |event_id: Option<String>, undo: Option<Undo>| Applied {
        result: Ok(AiApplied { can_undo: undo.is_some(), event_id, notice: String::new(), draft_id: None }),
        undo,
    };
    if abilities::is_own(change) {
        return abilities::apply(&Look(reader), writer, change);
    }
    if tasks::is_own(change) {
        return tasks::apply(&Look(reader), writer, change);
    }
    if events::is_own(change) {
        return events::apply(writer, change);
    }
    if mail_acts::is_own(change) {
        return mail_acts::apply(&Look(reader), writer, change);
    }
    if drafts::is_own(change) {
        return drafts::apply(&Look(reader), writer, change);
    }
    if people::is_own(change) {
        return people::apply(&Look(reader), writer, change);
    }
    if scheduled::is_own(change) {
        return scheduled::apply(&Look(reader), writer, change);
    }
    if pictures::is_own(change) {
        return pictures::apply(&Look(reader), writer, change);
    }
    if senders::is_own(change) {
        return senders::apply(writer, change);
    }
    // The inverse is complete before anything is done.
    match plan(&Look(reader), change) {
        Err(e) => Applied { result: Err(e), undo: None },
        Ok(Plan::Nothing) => done(None, None),
        Ok(Plan::Mail { actions, back }) => {
            let undo = Some(Undo::Actions(back));
            match writer.submit_all(&actions) {
                Ok(()) => done(None, undo),
                // The core stops at the first error; what came before it stays done.
                Err(e) => Applied { result: Err(e), undo },
            }
        }
        Ok(Plan::Label { ids, label_id, on }) => {
            let result = writer.set_label(&ids, &label_id, on);
            let undo = Some(Undo::Label { ids, label_id, on: !on });
            match result {
                Ok(()) => done(None, undo),
                Err(e) => Applied { result: Err(e), undo },
            }
        }
        Ok(Plan::Event(input)) => match writer.save_event(&input) {
            Ok(id) => done(Some(id.clone()), Some(Undo::Event { id })),
            Err(e) => Applied { result: Err(e), undo: None },
        },
    }
}

fn plan(look: &Look<'_>, change: &AiChange) -> Result<Plan> {
    if let AiChange::AddEvent { input, .. } = change {
        // The card promised a repeat and reminders a suggestion can make, in a calendar that is
        // still there.
        extras_fit(input)?;
        calendar_for(&look.calendars()?, Some(&input.calendar_id))?;
        return Ok(Plan::Event(input.clone()));
    }
    let named = messages_of(change);
    if named.is_empty() {
        return refuse(NO_IDS);
    }
    if named.len() > MESSAGES_PER_CHANGE {
        return refuse(TOO_MANY);
    }
    let mut now = Vec::with_capacity(named.len());
    for message in named {
        now.push(look.header(&message.id)?.ok_or_else(|| Error::invalid(GONE))?);
    }
    let changing: Vec<&MessageHeader> = match change {
        AiChange::Archive { .. } | AiChange::Move { .. } => {
            let folders = look.folders()?;
            let target = match change {
                AiChange::Move { mailbox_id, .. } => target_folder(&folders, mailbox_id)?,
                _ => archive_folder(&folders)?,
            };
            let elsewhere: Vec<&MessageHeader> =
                now.iter().filter(|h| h.mailbox_ids.as_slice() != std::slice::from_ref(&target.id)).collect();
            elsewhere.iter().try_for_each(|h| movable(h, &folders))?;
            elsewhere
        }
        AiChange::MarkRead { read, .. } => now.iter().filter(|h| h.is_unread == *read).collect(),
        AiChange::Star { on, .. } => now.iter().filter(|h| h.is_flagged != *on).collect(),
        AiChange::Tag { label_id, on, .. } => {
            if !look.labels()?.iter().any(|l| &l.id == label_id) {
                return refuse(NO_LABEL);
            }
            let ids: Vec<String> = now.iter().map(|h| h.id.clone()).collect();
            let have = look.labels_of(&ids)?;
            let tagged = |id: &String| have.get(id).is_some_and(|keywords| keywords.contains(label_id));
            let ids: Vec<String> = ids.into_iter().filter(|id| tagged(id) != *on).collect();
            return Ok(if ids.is_empty() {
                Plan::Nothing
            } else {
                Plan::Label { ids, label_id: label_id.clone(), on: *on }
            });
        }
        _ => Vec::new(),
    };
    let (mut actions, mut back) = (Vec::new(), Vec::new());
    for header in changing {
        let Some(action) = action_for(change, &header.id) else { continue };
        let message_id = header.id.clone();
        back.push(match &action {
            Action::MarkRead { .. } => Action::MarkUnread { message_id },
            Action::MarkUnread { .. } => Action::MarkRead { message_id },
            Action::Flag { .. } => Action::Unflag { message_id },
            Action::Unflag { .. } => Action::Flag { message_id },
            // `movable` saw that it is in exactly one folder.
            Action::Archive { .. } | Action::Move { .. } => match header.mailbox_ids.first() {
                Some(folder) => Action::Move { message_id, mailbox_id: folder.clone() },
                None => return refuse(NOT_ONE_FOLDER),
            },
            Action::Delete { .. } | Action::Destroy { .. } => return refuse(NEVER_DELETES),
        });
        actions.push(action);
    }
    Ok(if actions.is_empty() { Plan::Nothing } else { Plan::Mail { actions, back } })
}

/// Takes an applied change back, once.
pub fn undo(writer: &dyn Writer, undo: &Undo) -> Result<()> {
    match undo {
        Undo::Actions(actions) => {
            if actions.iter().any(|a| matches!(a, Action::Delete { .. } | Action::Destroy { .. })) {
                return refuse(NEVER_DELETES);
            }
            writer.submit_all(actions)
        }
        Undo::Label { ids, label_id, on } => writer.set_label(ids, label_id, *on),
        Undo::Event { id } => writer.delete_event(id),
        Undo::Filters { before, after } => abilities::undo_filters(writer, before, after),
        Undo::Away { before, set } => abilities::undo_away(writer, before, set),
        Undo::NewLabel { id } => writer.remove_new_label(id),
        Undo::NewFolder { id } => writer.remove_new_folder(id),
        Undo::TaskDone { id, done } => writer.set_task_done(id, *done),
        Undo::TaskDue { id, from, to, field } => {
            writer.change_task_due(id, (&from.0, from.1), (&to.0, to.1), Some(field)).map(|_| ())
        }
        Undo::Recreate { raw } => writer.recreate(raw).map(|_| ()),
        Undo::EventFields { id, recurrence_id, from, to, role, guests } => {
            writer.change_event_fields(id, recurrence_id.as_deref(), from, to, *role, guests)
        }
        Undo::RestoreEvent { snapshot } => writer.restore_event(snapshot),
        Undo::NotSpam { ids, back } => {
            writer.report_spam(ids, false)?;
            writer.submit_all(back)
        }
        Undo::Spam { ids } => writer.report_spam(ids, true),
        Undo::Answer { id, answer, expect } => writer.respond_to_event(id, answer, Some(expect)),
        Undo::Draft { saved } => writer.discard_chat_draft(saved),
        Undo::NewContact { id, fields } => writer.remove_new_contact(id, fields),
        Undo::ContactRestore { id, props, after } => writer.restore_contact(id, props, after),
        Undo::RecreateContact { raw } => writer.recreate_contact(raw).map(|_| ()),
        Undo::FolderName { id, from, to } => writer.rename_folder(id, from, to),
        Undo::FolderParent { id, from, to } => writer.move_folder(id, from.as_deref(), to.as_deref()),
        Undo::RecreateFolder { name, parent_id } => writer.create_folder(name, parent_id.as_deref()).map(|_| ()),
        Undo::FolderNotify { id, on } => writer.set_folder_notify(id, *on),
        Undo::RestoreLabel { label } => writer.restore_label(label),
        Undo::Trust { address } => writer.trust_sender(address),
        Undo::Untrust { address } => writer.untrust_sender(address),
        Undo::IdentityRestore { id, before, after } => senders::undo_identity(writer, id, before, after),
        Undo::MaskedRestore { id, before, after } => senders::undo_masked(writer, id, before, after),
        Undo::Unblock { before, after, previous_active, filters_id, away_was_on } => {
            mail_acts::unblock_rules(writer, before, after)?;
            match filters_id {
                // What ran before (other filters or nothing) runs again, unless the user switched
                // something else on since; and the away message answers again when it did.
                Some(filters) if previous_active.as_deref() != Some(filters.as_str()) => {
                    // Read before anything stops: an away message the user ended since stays ended.
                    let away = writer.away()?;
                    // The away message is switched on through its own path (which activates its
                    // script), not by naming its script.
                    let target = if *away_was_on { None } else { previous_active.as_deref() };
                    let switched = writer.activate_script_while(target, filters)?;
                    // A second try after the first stopped the filters but did not get the away
                    // message back: nothing runs now, so its step is done here.
                    let half_done = !switched && writer.filter_scripts()?.active.is_none();
                    if *away_was_on && ((switched && away.is_enabled) || half_done) {
                        writer.set_away(&AwayMessage { is_enabled: true, ..away }, true)?;
                    }
                    Ok(())
                }
                _ => Ok(()),
            }
        }
    }
}

/// Whether an Undo that failed may be tried again: one write that did not go through left
/// nothing half done (a new entry still there, a task not yet set back or made again).
pub fn may_retry(undo: &Undo) -> bool {
    matches!(
        undo,
        Undo::Event { .. }
            | Undo::TaskDone { .. }
            | Undo::TaskDue { .. }
            | Undo::Recreate { .. }
            | Undo::EventFields { .. }
            | Undo::RestoreEvent { .. }
            | Undo::Unblock { .. }
            | Undo::Draft { .. }
            | Undo::NewContact { .. }
            | Undo::ContactRestore { .. }
            | Undo::RecreateContact { .. }
            | Undo::FolderName { .. }
            | Undo::FolderParent { .. }
            | Undo::FolderNotify { .. }
            | Undo::RestoreLabel { .. }
            | Undo::Trust { .. }
            | Undo::Untrust { .. }
            | Undo::IdentityRestore { .. }
            | Undo::MaskedRestore { .. }
    )
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{
        super::tools::fake::{calendar, message, Call, Down, Fake},
        *,
    };

    const ZONE: &str = "Europe/Istanbul";
    const ENV: Env<'static> = Env {
        zone: ZONE,
        now: 1_794_000_000,
        actions: AiActionMode::AskFirst,
        limits: crate::assistant::request::Limits::SMALL,
    };

    fn suggest(fake: &Fake, kind: AiToolKind, args: Value) -> AiChange {
        propose(fake, &ENV, kind, &args).expect("a suggestion")
    }

    fn refused(fake: &Fake, kind: AiToolKind, args: Value) -> String {
        match propose(fake, &ENV, kind, &args) {
            Err(Error::Invalid { msg }) => msg,
            Err(e) => panic!("another error: {e}"),
            Ok(change) => panic!("not refused: {change:?}"),
        }
    }

    fn ids(n: usize) -> Vec<String> {
        (1..=n).map(|i| format!("m{i}")).collect()
    }

    fn named(change: &AiChange) -> Vec<&str> {
        messages_of(change).iter().map(|m| m.id.as_str()).collect()
    }

    fn submitted(fake: &Fake) -> Vec<Call> {
        fake.calls.borrow().clone()
    }

    fn invalid(applied: &Applied) -> &str {
        match &applied.result {
            Err(Error::Invalid { msg }) => msg,
            _ => panic!("not refused"),
        }
    }

    #[test]
    fn a_suggestion_names_every_message_from_the_cache_and_writes_nothing() {
        let fake = Fake::with_mail(3);
        fake.edit("m2", |m| m.mailbox_ids = vec!["work".into()]);
        let change = suggest(&fake, AiToolKind::Archive, json!({ "message_ids": ["m1", "m2", "m1"] }));
        let AiChange::Archive { messages } = &change else { panic!("{change:?}") };
        assert_eq!(
            messages[..],
            [
                AiMessageRef {
                    id: "m1".into(),
                    thread_id: "t-m1".into(),
                    subject: "Subject m1".into(),
                    from: "Ann <ann@example.test>".into(),
                    mailbox_name: "Inbox".into(),
                },
                AiMessageRef {
                    id: "m2".into(),
                    thread_id: "t-m2".into(),
                    subject: "Subject m2".into(),
                    from: "Ann <ann@example.test>".into(),
                    mailbox_name: "Work".into(),
                },
            ]
        );
        let moved = suggest(&fake, AiToolKind::Move, json!({ "message_ids": ["m3"], "folder_id": "work" }));
        assert!(
            matches!(&moved, AiChange::Move { mailbox_id, mailbox_name, .. } if mailbox_id == "work" && mailbox_name == "Work")
        );
        let read = suggest(&fake, AiToolKind::Mark, json!({ "message_ids": ["m1"], "read": false }));
        assert!(matches!(read, AiChange::MarkRead { read: false, .. }));
        let star = suggest(&fake, AiToolKind::Mark, json!({ "message_ids": ["m1"], "starred": true }));
        assert!(matches!(star, AiChange::Star { on: true, .. }));
        let tag = suggest(&fake, AiToolKind::Tag, json!({ "message_ids": ["m1"], "label_id": "todo", "on": true }));
        assert!(
            matches!(&tag, AiChange::Tag { label_id, label_name, on: true, .. } if label_id == "todo" && label_name == "To do")
        );
        assert!(submitted(&fake).is_empty());
        assert_eq!(fake.get("m1"), message("m1", "in"), "the cache is as it was");
    }

    #[test]
    fn what_must_not_be_suggested_is_refused_with_a_sentence() {
        let fake = Fake::with_mail(4);
        fake.edit("m2", |m| m.mailbox_ids = vec!["in".into(), "work".into()]);
        fake.edit("m3", |m| m.mailbox_ids = vec!["bin".into()]);
        fake.edit("m4", |m| m.mailbox_ids = vec!["junk".into()]);
        let to = |folder: &str| json!({ "message_ids": ["m1"], "folder_id": folder });
        let cases = [
            // Never into Trash, Junk or Drafts.
            (AiToolKind::Move, to("bin"), NEVER_DELETES),
            (AiToolKind::Move, to("junk"), NEVER_JUNK),
            (AiToolKind::Move, to("dr"), NEVER_DRAFTS),
            (AiToolKind::Move, to("nope"), NO_FOLDER),
            (AiToolKind::Move, json!({ "message_ids": ["m1"] }), "the argument 'folder_id' is missing"),
            // Not out of more than one folder, and not out of Trash or Junk.
            (AiToolKind::Move, json!({ "message_ids": ["m1", "m2"], "folder_id": "work" }), NOT_ONE_FOLDER),
            (AiToolKind::Archive, json!({ "message_ids": ["m2"] }), NOT_ONE_FOLDER),
            (AiToolKind::Archive, json!({ "message_ids": ["m3"] }), LEFT_ALONE),
            (AiToolKind::Move, json!({ "message_ids": ["m4"], "folder_id": "in" }), LEFT_ALONE),
            // Only messages of the cache, and at least one.
            (AiToolKind::Archive, json!({ "message_ids": ["m1", "gone"] }), NO_MESSAGE),
            (AiToolKind::Archive, json!({ "message_ids": [] }), NO_IDS),
            (AiToolKind::Archive, json!({}), NO_IDS),
            (AiToolKind::Archive, json!({ "message_ids": "m1" }), NOT_A_LIST),
            (AiToolKind::Archive, json!({ "message_ids": ["m1", 2] }), NOT_A_LIST),
            // Exactly one mark.
            (AiToolKind::Mark, json!({ "message_ids": ["m1"] }), ONE_MARK),
            (AiToolKind::Mark, json!({ "message_ids": ["m1"], "read": true, "starred": true }), ONE_MARK),
            (
                AiToolKind::Mark,
                json!({ "message_ids": ["m1"], "read": "yes" }),
                "the argument 'read' must be true or false",
            ),
            // Only labels the user has; none is created.
            (AiToolKind::Tag, json!({ "message_ids": ["m1"], "label_id": "new", "on": true }), NO_LABEL),
            (AiToolKind::Tag, json!({ "message_ids": ["m1"], "label_id": "todo" }), "the argument 'on' is missing"),
            // A tool that is no change tool builds no card.
            (AiToolKind::ReadMessage, json!({ "message_ids": ["m1"] }), NOT_A_CHANGE),
            (AiToolKind::DraftReply, json!({ "message_id": "m1", "text": "x" }), NOT_A_CHANGE),
        ];
        for (kind, args, sentence) in cases {
            assert_eq!(refused(&fake, kind, args.clone()), sentence, "{kind:?} {args}");
        }
        // Marks and tags do not move anything, so they may name mail anywhere.
        suggest(&fake, AiToolKind::Mark, json!({ "message_ids": ["m2", "m3"], "read": true }));
        // Roles are compared whatever their case.
        fake.folders.borrow_mut()[2].role = Some("Trash".into());
        assert_eq!(refused(&fake, AiToolKind::Move, to("bin")), NEVER_DELETES);
        // No Archive folder, no archiving.
        fake.folders.borrow_mut().retain(|f| f.id != "arch");
        assert_eq!(refused(&fake, AiToolKind::Archive, json!({ "message_ids": ["m1"] })), NO_ARCHIVE);
        // With actions off nothing is suggested at all.
        let off =
            Env { zone: ZONE, now: 0, actions: AiActionMode::Off, limits: crate::assistant::request::Limits::SMALL };
        let said = propose(&fake, &off, AiToolKind::Mark, &json!({ "message_ids": ["m1"], "read": true }));
        assert!(matches!(said, Err(Error::Invalid { msg }) if msg == ACTIONS_OFF));
        assert!(submitted(&fake).is_empty());
    }

    #[test]
    fn what_the_reader_says_never_becomes_the_sentence() {
        let fake = Fake::with_mail(1);
        fake.down.set(Down::Invalid);
        let said = refused(&fake, AiToolKind::Archive, json!({ "message_ids": ["m1"] }));
        assert!(!said.contains("server said"), "{said}");
        fake.down.set(Down::SignIn);
        let stop = propose(&fake, &ENV, AiToolKind::Archive, &json!({ "message_ids": ["m1"] }));
        assert!(matches!(stop, Err(Error::SignInNeeded { .. })));
    }

    #[test]
    fn eleven_messages_need_confirming_and_fifty_one_are_refused() {
        let fake = Fake::with_mail(60);
        let mark = |n: usize| json!({ "message_ids": ids(n), "read": true });
        assert_eq!(risk(&suggest(&fake, AiToolKind::Mark, mark(1))), AiRisk::Change);
        assert_eq!(risk(&suggest(&fake, AiToolKind::Mark, mark(10))), AiRisk::Change);
        assert_eq!(risk(&suggest(&fake, AiToolKind::Mark, mark(11))), AiRisk::Confirm);
        let fifty = suggest(&fake, AiToolKind::Archive, json!({ "message_ids": ids(50) }));
        assert_eq!((named(&fifty).len(), risk(&fifty)), (50, AiRisk::Confirm));
        assert_eq!(refused(&fake, AiToolKind::Archive, json!({ "message_ids": ids(51) })), TOO_MANY);
        assert_eq!(refused(&fake, AiToolKind::Mark, mark(51)), TOO_MANY);
        // The same id over and over is one message; a flood of them is not counted at all.
        let same = suggest(&fake, AiToolKind::Mark, json!({ "message_ids": vec!["m1"; 60], "read": true }));
        assert_eq!(named(&same), ["m1"]);
        assert_eq!(refused(&fake, AiToolKind::Mark, json!({ "message_ids": vec!["m1"; 201], "read": true })), TOO_MANY);
        // A record with too many messages is not applied either.
        let Applied { result, undo } = apply(
            &fake,
            &fake,
            &AiChange::MarkRead {
                messages: fake.mail.borrow().iter().take(51).map(|h| message_ref(h, &[])).collect(),
                read: true,
            },
        );
        assert!(matches!(result, Err(Error::Invalid { msg }) if msg == TOO_MANY) && undo.is_none());
        assert!(submitted(&fake).is_empty());
        let event = suggest(&fake, AiToolKind::AddEvent, json!({ "title": "Lunch", "start": "2026-11-20T12:00:00" }));
        assert_eq!(risk(&event), AiRisk::Change);
    }

    fn refs(fake: &Fake, ids: &[&str]) -> Vec<AiMessageRef> {
        ids.iter().map(|id| message_ref(&fake.get(id), &fake.folders.borrow())).collect()
    }

    fn every_change(fake: &Fake) -> Vec<AiChange> {
        let messages = refs(fake, &["m1", "m2"]);
        vec![
            AiChange::Archive { messages: messages.clone() },
            AiChange::Move { messages: messages.clone(), mailbox_id: "work".into(), mailbox_name: "Work".into() },
            AiChange::Move { messages: messages.clone(), mailbox_id: "bin".into(), mailbox_name: "Trash".into() },
            AiChange::MarkRead { messages: messages.clone(), read: true },
            AiChange::MarkRead { messages: messages.clone(), read: false },
            AiChange::Star { messages: messages.clone(), on: true },
            AiChange::Star { messages: messages.clone(), on: false },
            AiChange::Tag { messages: messages.clone(), label_id: "todo".into(), label_name: "To do".into(), on: true },
            AiChange::Tag { messages, label_id: "todo".into(), label_name: "To do".into(), on: false },
            suggest(fake, AiToolKind::AddEvent, json!({ "title": "Lunch", "start": "2026-11-20T12:00:00" })),
        ]
    }

    #[test]
    fn no_change_stands_for_a_delete() {
        let fake = Fake::with_mail(2);
        let m = |id: &str| id.to_string();
        let changes = every_change(&fake);
        for change in &changes {
            for action in actions_of(change) {
                assert!(!matches!(action, Action::Delete { .. } | Action::Destroy { .. }), "{change:?}");
            }
        }
        assert_eq!(
            actions_of(&changes[0]),
            [Action::Archive { message_id: m("m1") }, Action::Archive { message_id: m("m2") }]
        );
        assert_eq!(actions_of(&changes[1])[1], Action::Move { message_id: m("m2"), mailbox_id: m("work") });
        assert_eq!(actions_of(&changes[3])[0], Action::MarkRead { message_id: m("m1") });
        assert_eq!(actions_of(&changes[4])[0], Action::MarkUnread { message_id: m("m1") });
        assert_eq!(actions_of(&changes[5])[0], Action::Flag { message_id: m("m1") });
        assert_eq!(actions_of(&changes[6])[0], Action::Unflag { message_id: m("m1") });
        assert!(actions_of(&changes[7]).is_empty() && actions_of(&changes[9]).is_empty());
        // Whatever is applied, and whatever is taken back, the writer never hears a delete; a
        // record that names Trash is refused when it is applied, too.
        for change in &changes {
            let fake = Fake::with_mail(2);
            let applied = apply(&fake, &fake, change);
            if let Some(record) = &applied.undo {
                undo(&fake, record).unwrap();
            }
            for call in submitted(&fake) {
                let Call::Submit(actions) = call else { continue };
                assert!(actions.iter().all(|a| !matches!(a, Action::Delete { .. } | Action::Destroy { .. })));
                let into_trash = |a: &Action| matches!(a, Action::Move { mailbox_id, .. } if mailbox_id == "bin");
                assert!(!actions.iter().any(into_trash), "{change:?}");
            }
        }
        let fake = Fake::with_mail(2);
        assert_eq!(invalid(&apply(&fake, &fake, &changes[2])), NEVER_DELETES);
        assert!(submitted(&fake).is_empty());
        // An undo record cannot be made to delete.
        let forged = Undo::Actions(vec![Action::Delete { message_id: m("m1") }]);
        assert!(undo(&fake, &forged).is_err() && submitted(&fake).is_empty());
    }

    #[test]
    fn applying_skips_what_is_already_so_and_undo_puts_it_back() {
        let m = |id: &str| id.to_string();
        // Read: m2 is read already.
        let fake = Fake::with_mail(2);
        fake.edit("m2", |h| h.is_unread = false);
        let before = fake.mail.borrow().clone();
        let change = AiChange::MarkRead { messages: refs(&fake, &["m1", "m2"]), read: true };
        let Applied { result, undo: record } = apply(&fake, &fake, &change);
        assert_eq!(
            result.unwrap(),
            AiApplied { can_undo: true, event_id: None, notice: String::new(), draft_id: None }
        );
        assert_eq!(submitted(&fake), [Call::Submit(vec![Action::MarkRead { message_id: m("m1") }])]);
        assert_eq!(record, Some(Undo::Actions(vec![Action::MarkUnread { message_id: m("m1") }])));
        assert!(!fake.get("m1").is_unread);
        undo(&fake, &record.unwrap()).unwrap();
        assert_eq!(*fake.mail.borrow(), before);

        // Star off: only m1 has one.
        let fake = Fake::with_mail(2);
        fake.edit("m1", |h| h.is_flagged = true);
        let before = fake.mail.borrow().clone();
        let change = AiChange::Star { messages: refs(&fake, &["m1", "m2"]), on: false };
        let record = apply(&fake, &fake, &change).undo.unwrap();
        assert_eq!(record, Undo::Actions(vec![Action::Flag { message_id: m("m1") }]));
        assert!(!fake.get("m1").is_flagged);
        undo(&fake, &record).unwrap();
        assert_eq!(*fake.mail.borrow(), before);

        // Archive: m2 is there already, m3 comes from Work and goes back to Work.
        let fake = Fake::with_mail(3);
        fake.edit("m2", |h| h.mailbox_ids = vec![m("arch")]);
        fake.edit("m3", |h| h.mailbox_ids = vec![m("work")]);
        let before = fake.mail.borrow().clone();
        let change = AiChange::Archive { messages: refs(&fake, &["m1", "m2", "m3"]) };
        let record = apply(&fake, &fake, &change).undo.unwrap();
        assert_eq!(
            submitted(&fake),
            [Call::Submit(vec![Action::Archive { message_id: m("m1") }, Action::Archive { message_id: m("m3") }])]
        );
        assert_eq!(
            record,
            Undo::Actions(vec![
                Action::Move { message_id: m("m1"), mailbox_id: m("in") },
                Action::Move { message_id: m("m3"), mailbox_id: m("work") },
            ])
        );
        assert_eq!(fake.get("m3").mailbox_ids, ["arch"]);
        undo(&fake, &record).unwrap();
        assert_eq!(*fake.mail.borrow(), before);

        // Move: the state at the tap counts, not the state when it was suggested.
        let fake = Fake::with_mail(2);
        let change = suggest(&fake, AiToolKind::Move, json!({ "message_ids": ["m1", "m2"], "folder_id": "work" }));
        fake.edit("m1", |h| h.mailbox_ids = vec![m("arch")]);
        fake.edit("m2", |h| h.mailbox_ids = vec![m("work")]);
        let record = apply(&fake, &fake, &change).undo.unwrap();
        assert_eq!(record, Undo::Actions(vec![Action::Move { message_id: m("m1"), mailbox_id: m("arch") }]));
        undo(&fake, &record).unwrap();
        assert_eq!((fake.get("m1").mailbox_ids, fake.get("m2").mailbox_ids), (vec![m("arch")], vec![m("work")]));

        // Tag: m1 has the label already; only m2 gets it, and only m2 loses it again.
        let fake = Fake::with_mail(2);
        fake.keywords.borrow_mut().insert(m("m1"), vec![m("$seen"), m("todo")]);
        let tag = |on| AiChange::Tag {
            messages: refs(&fake, &["m1", "m2"]),
            label_id: m("todo"),
            label_name: m("To do"),
            on,
        };
        let Applied { result, undo: record } = apply(&fake, &fake, &tag(true));
        assert!(result.unwrap().can_undo);
        assert_eq!(submitted(&fake), [Call::Label(vec![m("m2")], m("todo"), true)]);
        assert_eq!(record, Some(Undo::Label { ids: vec![m("m2")], label_id: m("todo"), on: false }));
        undo(&fake, &record.unwrap()).unwrap();
        assert_eq!(fake.keywords.borrow()["m1"], [m("$seen"), m("todo")]);
        assert!(fake.keywords.borrow()["m2"].is_empty());
        let off = apply(&fake, &fake, &tag(false)).undo.unwrap();
        assert_eq!(off, Undo::Label { ids: vec![m("m1")], label_id: m("todo"), on: true });
    }

    #[test]
    fn a_change_that_changes_nothing_has_no_undo_and_reaches_no_writer() {
        let fake = Fake::with_mail(2);
        fake.edit("m1", |h| (h.is_unread, h.mailbox_ids) = (false, vec!["arch".into()]));
        fake.edit("m2", |h| (h.is_unread, h.mailbox_ids) = (false, vec!["arch".into()]));
        let messages = refs(&fake, &["m1", "m2"]);
        let idle = [
            AiChange::MarkRead { messages: messages.clone(), read: true },
            AiChange::Star { messages: messages.clone(), on: false },
            AiChange::Archive { messages: messages.clone() },
            AiChange::Move { messages: messages.clone(), mailbox_id: "arch".into(), mailbox_name: "Archive".into() },
            AiChange::Tag { messages, label_id: "todo".into(), label_name: "To do".into(), on: false },
        ];
        for change in idle {
            let Applied { result, undo } = apply(&fake, &fake, &change);
            assert_eq!(
                result.unwrap(),
                AiApplied { can_undo: false, event_id: None, notice: String::new(), draft_id: None },
                "{change:?}"
            );
            assert_eq!(undo, None);
        }
        assert!(submitted(&fake).is_empty());
    }

    #[test]
    fn the_state_is_checked_again_at_the_tap() {
        type Break = fn(&Fake);
        type Build<'a> = &'a dyn Fn(&Fake) -> AiChange;
        let archive = |f: &Fake| AiChange::Archive { messages: refs(f, &["m1", "m2"]) };
        let to_work =
            |f: &Fake| suggest(f, AiToolKind::Move, json!({ "message_ids": ["m1", "m2"], "folder_id": "work" }));
        let tag =
            |f: &Fake| suggest(f, AiToolKind::Tag, json!({ "message_ids": ["m1"], "label_id": "todo", "on": true }));
        let mark = |f: &Fake| suggest(f, AiToolKind::Mark, json!({ "message_ids": ["m1", "m2"], "read": true }));
        let event =
            |f: &Fake| suggest(f, AiToolKind::AddEvent, json!({ "title": "Lunch", "start": "2026-11-20T12:00:00" }));
        let cases: [(Build, Break, &str); 10] = [
            (&mark, |f| f.mail.borrow_mut().retain(|h| h.id != "m2"), GONE),
            (&archive, |f| f.mail.borrow_mut().retain(|h| h.id != "m2"), GONE),
            (&archive, |f| f.folders.borrow_mut().retain(|x| x.id != "arch"), NO_ARCHIVE),
            (&archive, |f| f.edit("m2", |h| h.mailbox_ids.push("work".into())), NOT_ONE_FOLDER),
            (&archive, |f| f.edit("m2", |h| h.mailbox_ids = vec!["bin".into()]), LEFT_ALONE),
            (&to_work, |f| f.folders.borrow_mut().retain(|x| x.id != "work"), NO_FOLDER),
            (&to_work, |f| f.folders.borrow_mut()[5].role = Some("junk".into()), NEVER_JUNK),
            (&tag, |f| f.labels.borrow_mut().clear(), NO_LABEL),
            (&event, |f| f.calendars.borrow_mut()[1].may_write = false, READ_ONLY),
            (&event, |f| drop(f.calendars.borrow_mut().remove(1)), NO_CALENDAR),
        ];
        for (build, spoil, sentence) in cases {
            let fake = Fake::with_mail(2);
            let change = build(&fake);
            spoil(&fake);
            let before = fake.mail.borrow().clone();
            let applied = apply(&fake, &fake, &change);
            assert_eq!(invalid(&applied), sentence, "{change:?}");
            assert_eq!(applied.undo, None);
            // Not even the messages that were fine were touched.
            assert!(submitted(&fake).is_empty(), "{change:?}");
            assert_eq!(*fake.mail.borrow(), before);
        }
        // The reader failing is no change either, and its words are not passed on.
        let fake = Fake::with_mail(2);
        let change = mark(&fake);
        fake.down.set(Down::Offline);
        let applied = apply(&fake, &fake, &change);
        assert!(matches!(&applied.result, Err(Error::Temporary { msg }) if !msg.contains("secret")));
        assert!(applied.undo.is_none() && submitted(&fake).is_empty());
    }

    #[test]
    fn a_failed_write_gives_the_error_and_what_to_take_back() {
        let m = |id: &str| id.to_string();
        let fake = Fake::with_mail(2);
        let before = fake.mail.borrow().clone();
        fake.fail_write.set(true);
        let change = AiChange::Archive { messages: refs(&fake, &["m1", "m2"]) };
        let Applied { result, undo: record } = apply(&fake, &fake, &change);
        assert!(matches!(result, Err(Error::Temporary { .. })));
        // The first went through before the error: the inverse covers everything that was tried.
        assert_eq!((fake.get("m1").mailbox_ids, fake.get("m2").mailbox_ids), (vec![m("arch")], vec![m("in")]));
        let record = record.expect("an inverse");
        assert_eq!(
            record,
            Undo::Actions(vec![
                Action::Move { message_id: m("m1"), mailbox_id: m("in") },
                Action::Move { message_id: m("m2"), mailbox_id: m("in") },
            ])
        );
        fake.fail_write.set(false);
        undo(&fake, &record).unwrap();
        assert_eq!(*fake.mail.borrow(), before);

        // A tag that fails keeps its inverse too.
        let fake = Fake::with_mail(1);
        fake.fail_write.set(true);
        let change = suggest(&fake, AiToolKind::Tag, json!({ "message_ids": ["m1"], "label_id": "todo", "on": true }));
        let Applied { result, undo: record } = apply(&fake, &fake, &change);
        assert!(result.is_err());
        assert_eq!(record, Some(Undo::Label { ids: vec![m("m1")], label_id: m("todo"), on: false }));

        // An entry that was not saved leaves nothing to take back.
        let change = suggest(&fake, AiToolKind::AddEvent, json!({ "title": "Lunch", "start": "2026-11-20T12:00:00" }));
        let Applied { result, undo: record } = apply(&fake, &fake, &change);
        assert!(matches!(result, Err(Error::Temporary { .. })) && record.is_none());
    }

    fn event(fake: &Fake, args: Value) -> (EventInput, String) {
        match suggest(fake, AiToolKind::AddEvent, args) {
            AiChange::AddEvent { input, calendar_name } => (input, calendar_name),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_new_entry_has_the_shape_the_calendar_takes() {
        let fake = Fake::new();
        let (input, calendar_name) =
            event(&fake, json!({ "title": " Lunch\nwith Ann ", "start": "2026-11-20T12:30:00" }));
        assert_eq!(
            input,
            EventInput {
                calendar_id: "home".into(),
                title: "Lunch with Ann".into(),
                location: String::new(),
                description: String::new(),
                start: "2026-11-20T12:30:00".into(),
                time_zone: Some(ZONE.into()),
                duration_secs: 3_600,
                all_day: false,
                is_task: false,
                repeat: None,
                alert_minutes: vec![],
            }
        );
        assert_eq!(calendar_name, "Home");

        let (input, calendar_name) = event(
            &fake,
            json!({
                "title": "Review", "start": "2026-11-20T09:00", "duration_minutes": 45, "location": "Room 2",
                "description": "Line one\nline two", "calendar_id": "team",
            }),
        );
        assert_eq!((input.start.as_str(), input.duration_secs), ("2026-11-20T09:00:00", 2_700));
        assert_eq!((input.location.as_str(), input.description.as_str()), ("Room 2", "Line one\nline two"));
        assert_eq!((input.calendar_id.as_str(), calendar_name.as_str()), ("team", "Team"));

        // All day: whole days from midnight, whatever time was given.
        let all_day = |args: Value| {
            let (input, _) = event(&fake, args);
            assert!(input.all_day && !input.is_task);
            (input.start, input.duration_secs)
        };
        let midnight = "2026-11-20T00:00:00".to_string();
        assert_eq!(
            all_day(json!({ "title": "Trip", "start": "2026-11-20T15:30:00", "all_day": true })),
            (midnight.clone(), 86_400)
        );
        assert_eq!(all_day(json!({ "title": "Trip", "start": "2026-11-20" })), (midnight.clone(), 86_400));
        assert_eq!(
            all_day(json!({ "title": "Trip", "start": "2026-11-20", "all_day": true, "duration_minutes": 2_000 })),
            (midnight.clone(), 2 * 86_400)
        );
        assert_eq!(
            all_day(json!({ "title": "Trip", "start": "2026-11-20", "duration_minutes": 2_880 })),
            (midnight, 2 * 86_400)
        );

        // A task is due at its start and has no length.
        let (task, _) = event(
            &fake,
            json!({ "title": "Pay rent", "start": "2026-11-20T17:00:00", "is_task": true, "duration_minutes": 30 }),
        );
        assert_eq!((task.is_task, task.all_day, task.duration_secs), (true, false, 0));
        assert_eq!(task.start, "2026-11-20T17:00:00");
        let (day_task, _) = event(&fake, json!({ "title": "Pay rent", "start": "2026-11-20", "is_task": true }));
        assert_eq!(
            (day_task.all_day, day_task.duration_secs, day_task.start.as_str()),
            (true, 0, "2026-11-20T00:00:00")
        );
        // Never a repeat, never a reminder, always the phone's zone.
        for input in [&task, &day_task] {
            assert_eq!((&input.repeat, &input.alert_minutes, input.time_zone.as_deref()), (&None, &vec![], Some(ZONE)));
        }

        // Without a default the first calendar the user may write to.
        fake.calendars.borrow_mut()[1].is_default = false;
        fake.calendars.borrow_mut()[0].is_default = true;
        assert_eq!(event(&fake, json!({ "title": "x", "start": "2026-11-20" })).1, "Home");
        fake.calendars.borrow_mut().remove(1);
        assert_eq!(event(&fake, json!({ "title": "x", "start": "2026-11-20" })).1, "Team");
    }

    #[test]
    fn a_new_entry_that_cannot_be_is_refused() {
        let fake = Fake::new();
        let with = |key: &str, value: Value| {
            let mut args = json!({ "title": "Lunch", "start": "2026-11-20T12:00:00" });
            args[key] = value;
            refused(&fake, AiToolKind::AddEvent, args)
        };
        assert_eq!(with("title", json!("  ")), "the argument 'title' is missing");
        assert_eq!(with("title", json!("x".repeat(301))), "the title is too long");
        assert_eq!(with("title", json!(5)), "the argument 'title' must be text");
        for bad in [
            "tomorrow",
            "",
            "2026-11-20T10:00:00Z",
            "2026-11-20T10:00:00+03:00",
            "2026-13-01",
            "2026-11-20 10:00",
            "0026-11-20",
        ] {
            assert_eq!(with("start", json!(bad)), BAD_START, "{bad}");
        }
        assert!(with("duration_minutes", json!(0)).contains("between 1 and 44640"));
        assert!(with("duration_minutes", json!(44_641)).contains("between 1 and 44640"));
        assert_eq!(with("duration_minutes", json!(-5)), "the argument 'duration_minutes' must be a whole number");
        assert_eq!(with("all_day", json!("maybe")), "the argument 'all_day' must be true or false");
        assert!(with("description", json!("x".repeat(4_001))).starts_with("the description is too long"));
        assert_eq!(with("location", json!("x".repeat(501))), "the location is too long");
        assert_eq!(with("calendar_id", json!("hol")), READ_ONLY);
        assert_eq!(with("calendar_id", json!("nope")), NO_CALENDAR);
        *fake.calendars.borrow_mut() = vec![calendar("hol", "Holidays", true, false)];
        assert_eq!(with("location", json!("here")), NO_WRITABLE);
        let mars = Env {
            zone: "Mars/Base",
            now: 0,
            actions: AiActionMode::AskFirst,
            limits: crate::assistant::request::Limits::SMALL,
        };
        let said = propose(&Fake::new(), &mars, AiToolKind::AddEvent, &json!({ "title": "x", "start": "2026-11-20" }));
        assert!(matches!(said, Err(Error::Invalid { msg }) if msg == "the time zone of the phone is not known"));
    }

    #[test]
    fn a_new_entry_is_saved_as_shown_and_undo_removes_it() {
        let fake = Fake::new();
        let change = suggest(&fake, AiToolKind::AddEvent, json!({ "title": "Lunch", "start": "2026-11-20T12:00:00" }));
        let AiChange::AddEvent { input, .. } = &change else { panic!() };
        let Applied { result, undo: record } = apply(&fake, &fake, &change);
        assert_eq!(
            result.unwrap(),
            AiApplied { can_undo: true, event_id: Some("ev-new".into()), notice: String::new(), draft_id: None }
        );
        assert_eq!(submitted(&fake), [Call::SaveEvent(input.clone())]);
        assert_eq!(record, Some(Undo::Event { id: "ev-new".into() }));
        undo(&fake, &record.unwrap()).unwrap();
        assert_eq!(submitted(&fake)[1], Call::DeleteEvent("ev-new".into()));
        // A record whose repeat or reminders a suggestion cannot make is not saved.
        let rule = RepeatRule { frequency: Frequency::Monthly, interval: 1, by_day: vec![], until: None, count: None };
        let odd_rules = [
            RepeatRule { by_day: vec!["mo".into()], ..rule.clone() },
            RepeatRule { interval: 0, ..rule.clone() },
            RepeatRule { until: Some("2026-11-19".into()), ..rule.clone() },
            RepeatRule { until: Some("2026-12-31".into()), count: Some(3), ..rule.clone() },
            RepeatRule { count: Some(0), ..rule.clone() },
        ];
        for odd_rule in odd_rules {
            let odd = EventInput { repeat: Some(odd_rule.clone()), ..input.clone() };
            let applied = apply(&fake, &fake, &AiChange::AddEvent { input: odd, calendar_name: "Home".into() });
            assert!(applied.result.is_err() && applied.undo.is_none(), "{odd_rule:?}");
        }
        for odd_alerts in [vec![5, 10, 15, 20], vec![5, 5], vec![40_321]] {
            let odd = EventInput { alert_minutes: odd_alerts.clone(), ..input.clone() };
            let applied = apply(&fake, &fake, &AiChange::AddEvent { input: odd, calendar_name: "Home".into() });
            assert!(applied.result.is_err() && applied.undo.is_none(), "{odd_alerts:?}");
        }
        let undated = EventInput {
            start: String::new(),
            is_task: true,
            duration_secs: 0,
            alert_minutes: vec![5],
            ..input.clone()
        };
        assert!(apply(&fake, &fake, &AiChange::AddEvent { input: undated, calendar_name: "Home".into() })
            .result
            .is_err());
        assert_eq!(submitted(&fake).len(), 2);
        // One the card could show is saved as it is.
        let fine = EventInput { repeat: Some(rule), alert_minutes: vec![60, 0], ..input.clone() };
        let applied = apply(&fake, &fake, &AiChange::AddEvent { input: fine.clone(), calendar_name: "Home".into() });
        assert!(applied.result.is_ok());
        assert_eq!(submitted(&fake)[2], Call::SaveEvent(fine));
    }

    #[test]
    fn a_new_entry_repeats_and_reminds_as_asked() {
        let fake = Fake::new();
        let lunch = |extra: Value| {
            let mut args = json!({ "title": "Lunch", "start": "2026-11-20T12:00:00" });
            for (key, value) in extra.as_object().unwrap() {
                args[key] = value.clone();
            }
            args
        };
        let (input, _) = event(
            &fake,
            lunch(json!({
                "repeat": { "frequency": "Weekly", "interval": 2, "weekdays": ["fr", "MO", "fr"], "until": "2027-03-01" },
                "reminders": [15, 60, 15, 0],
            })),
        );
        assert_eq!(
            input.repeat,
            Some(RepeatRule {
                frequency: Frequency::Weekly,
                interval: 2,
                by_day: vec!["mo".into(), "fr".into()],
                until: Some("2027-03-01".into()),
                count: None,
            })
        );
        assert_eq!(input.alert_minutes, vec![60, 15, 0]);
        let (input, _) = event(&fake, lunch(json!({ "repeat": { "frequency": "yearly", "count": 5 } })));
        assert_eq!(
            input.repeat,
            Some(RepeatRule { frequency: Frequency::Yearly, interval: 1, by_day: vec![], until: None, count: Some(5) })
        );
        assert!(input.alert_minutes.is_empty());
        // Left out or null: none.
        let (input, _) = event(&fake, lunch(json!({ "repeat": null, "reminders": null })));
        assert_eq!((input.repeat, input.alert_minutes), (None, vec![]));

        let bad = |extra: Value| refused(&fake, AiToolKind::AddEvent, lunch(extra));
        assert_eq!(bad(json!({ "repeat": "weekly" })), BAD_REPEAT);
        assert_eq!(bad(json!({ "repeat": {} })), BAD_REPEAT);
        assert_eq!(bad(json!({ "repeat": { "frequency": "hourly" } })), BAD_FREQUENCY);
        assert_eq!(bad(json!({ "repeat": { "frequency": "daily", "interval": 0 } })), BAD_INTERVAL);
        assert_eq!(bad(json!({ "repeat": { "frequency": "daily", "interval": 100 } })), BAD_INTERVAL);
        assert_eq!(bad(json!({ "repeat": { "frequency": "weekly", "weekdays": ["monday"] } })), BAD_WEEKDAYS);
        assert_eq!(bad(json!({ "repeat": { "frequency": "weekly", "weekdays": "mo" } })), BAD_WEEKDAYS);
        assert_eq!(bad(json!({ "repeat": { "frequency": "daily", "weekdays": ["mo"] } })), WEEKDAYS_WEEKLY);
        assert_eq!(bad(json!({ "repeat": { "frequency": "daily", "until": "2026-11-19" } })), BAD_UNTIL);
        assert_eq!(bad(json!({ "repeat": { "frequency": "daily", "until": "2026-12-01T10:00:00" } })), BAD_UNTIL);
        assert_eq!(bad(json!({ "repeat": { "frequency": "daily", "count": 0 } })), BAD_COUNT);
        assert_eq!(bad(json!({ "repeat": { "frequency": "daily", "count": 1_000 } })), BAD_COUNT);
        assert_eq!(
            bad(json!({ "repeat": { "frequency": "daily", "count": 3, "until": "2026-12-01" } })),
            UNTIL_OR_COUNT
        );
        assert_eq!(bad(json!({ "reminders": [5, 10, 15, 20] })), BAD_REMINDERS);
        assert_eq!(bad(json!({ "reminders": [40_321] })), BAD_REMINDERS);
        assert_eq!(bad(json!({ "reminders": [-5] })), BAD_REMINDERS);
        assert_eq!(bad(json!({ "reminders": 15 })), BAD_REMINDERS);

        // A task: only with a due date.
        let task = |args: Value| match suggest(&fake, AiToolKind::AddTask, args) {
            AiChange::AddEvent { input, .. } => input,
            other => panic!("{other:?}"),
        };
        let input = task(
            json!({ "title": "Rent", "due": "2026-12-01", "repeat": { "frequency": "monthly" }, "reminders": [1_440] }),
        );
        assert_eq!(input.repeat.map(|r| r.frequency), Some(Frequency::Monthly));
        assert_eq!(input.alert_minutes, vec![1_440]);
        assert_eq!(refused(&fake, AiToolKind::AddTask, json!({ "title": "Rent", "reminders": [5] })), UNDATED);
        assert_eq!(
            refused(&fake, AiToolKind::AddTask, json!({ "title": "Rent", "repeat": { "frequency": "daily" } })),
            UNDATED
        );
        assert_eq!(task(json!({ "title": "Rent", "repeat": null })).repeat, None);
    }

    /// Every kind a change can be, and whether it is applied without a tap. A new kind has no
    /// entry in `automatic`, so it asks until someone decides here.
    #[test]
    fn only_undoable_changes_inside_the_mailbox_are_automatic() {
        let messages = vec![AiMessageRef {
            id: "m1".into(),
            thread_id: "t1".into(),
            subject: "s".into(),
            from: "f".into(),
            mailbox_name: "Inbox".into(),
        }];
        let kinds = [
            (AiChange::MarkRead { messages: messages.clone(), read: true }, true),
            (AiChange::Star { messages: messages.clone(), on: true }, true),
            (
                AiChange::Tag { messages: messages.clone(), label_id: "l".into(), label_name: "L".into(), on: true },
                true,
            ),
            (AiChange::Archive { messages: messages.clone() }, true),
            (
                AiChange::Move { messages: messages.clone(), mailbox_id: "work".into(), mailbox_name: "Work".into() },
                true,
            ),
            (
                AiChange::AddEvent {
                    input: EventInput {
                        calendar_id: "c".into(),
                        title: "t".into(),
                        location: String::new(),
                        description: String::new(),
                        start: "2026-11-20T10:00:00".into(),
                        time_zone: None,
                        duration_secs: 3600,
                        all_day: false,
                        is_task: false,
                        repeat: None,
                        alert_minutes: vec![],
                    },
                    calendar_name: "Home".into(),
                },
                true,
            ),
            // Marking a whole folder, marking not spam and deleting for good always ask.
            (AiChange::MarkFolderRead { mailbox_id: "in".into(), mailbox_name: "Inbox".into(), unread: 1 }, false),
            (AiChange::NotSpam { messages: messages.clone() }, false),
            (AiChange::DeleteForever { messages: messages.clone() }, false),
        ];
        // A new entry that repeats always waits for the tap; reminders alone do not.
        let AiChange::AddEvent { input, calendar_name } =
            kinds.iter().find(|(c, _)| matches!(c, AiChange::AddEvent { .. })).unwrap().0.clone()
        else {
            unreachable!()
        };
        let rule = RepeatRule { frequency: Frequency::Daily, interval: 1, by_day: vec![], until: None, count: Some(3) };
        let repeating = EventInput { repeat: Some(rule), ..input.clone() };
        let reminded = EventInput { alert_minutes: vec![15], ..input };
        let kinds = kinds.into_iter().chain([
            (AiChange::AddEvent { input: repeating, calendar_name: calendar_name.clone() }, false),
            (AiChange::AddEvent { input: reminded, calendar_name }, true),
        ]);
        for (change, allowed) in kinds {
            assert_eq!(automatic(&change, AiRisk::Change), allowed, "{change:?}");
            // A change that needs the user's eye (more than ten messages) asks, whatever it is.
            assert!(!automatic(&change, AiRisk::Confirm), "{change:?}");
            let built = proposal("p".into(), change.clone());
            assert_eq!(built.can_auto, allowed, "{change:?}");
        }
        // More than ten messages turns an otherwise automatic kind into Confirm and can_auto false.
        let many: Vec<AiMessageRef> = (0..=CONFIRM_ABOVE)
            .map(|i| AiMessageRef {
                id: format!("m{i}"),
                thread_id: "t1".into(),
                subject: "s".into(),
                from: "f".into(),
                mailbox_name: "Inbox".into(),
            })
            .collect();
        let big = proposal("big".into(), AiChange::Archive { messages: many });
        assert_eq!((big.risk, big.can_auto), (AiRisk::Confirm, false));
        // Settings and folder/label/filter changes have risk Change but are never automatic.
        let never = [
            AiChange::RenameFolder {
                mailbox_id: "w".into(),
                before: "Work".into(),
                name: "Jobs".into(),
                parent_name: String::new(),
            },
            AiChange::MoveFolder {
                mailbox_id: "w".into(),
                name: "Work".into(),
                from_parent_id: None,
                from_parent_name: String::new(),
                parent_id: None,
                parent_name: String::new(),
            },
            AiChange::FolderNotify { mailbox_id: "w".into(), name: "Work".into(), on: true },
            AiChange::CreateFolder { name: "Tax".into(), parent_id: None, parent_name: String::new() },
            AiChange::CreateLabel { name: "todo".into() },
            AiChange::AddFilter { rule_json: "{}".into() },
            AiChange::MoveFilter {
                rule_id: "r1".into(),
                rule_json: "{}".into(),
                order: vec!["r1".into(), "r2".into()],
                from: 2,
                position: 1,
            },
        ];
        for change in never {
            let built = proposal("s".into(), change.clone());
            assert_eq!((built.risk, built.can_auto), (AiRisk::Change, false), "{change:?}");
        }
    }
}
