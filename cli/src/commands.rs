//! What each command does with the `Core`. Everything here runs on the main thread (or the
//! listener's callback thread), never inside an async runtime.

use std::{process, sync::Arc, thread};

use kweb_core::{
    ffi::{Core, Shade},
    model::{
        Account, Action, Address, AwayMessage, Calendar, ConnectionStatus, ContactRow, Credential, DraftKind,
        FileEntry, FileKind, Identity, Marked, MaskedAddress, MessageBody, MessageHeader, Occurrence, Quota, Reminder,
        ShareLevel, Unsubscribe,
    },
    notify::Plan,
    push::Listener,
};

use crate::{
    ai,
    args::{
        Away, Command, Files, Filters, Folder, Identity as IdentityCommand, Label, LinkAction, Masked, Share, Shared,
    },
    timefmt,
};

pub fn run(core: &Arc<Core>, command: Command) -> Result<(), String> {
    match command {
        Command::Help => Ok(()), // handled before the core is opened
        Command::AdminEnterprise(what) => crate::enterprise::run(core, what),
        Command::AdminMore(what) => crate::admin_more::run(core, what),
        Command::SignIn { server_url } => sign_in(core, server_url),
        Command::Status => status(core),
        Command::Inbox { count } => inbox(core, count),
        Command::Mailboxes => mailboxes(core),
        Command::Show { id } => show(core, id),
        Command::Search { query } => search(core, query),
        Command::Watch => watch(core),
        Command::Read { id } => act(core, Action::MarkRead { message_id: id }, "marked read"),
        Command::Unread { id } => act(core, Action::MarkUnread { message_id: id }, "marked unread"),
        Command::Archive { id } => act(core, Action::Archive { message_id: id }, "archived"),
        Command::Delete { id } => act(core, Action::Delete { message_id: id }, "moved to Trash"),
        Command::Destroy { id } => act(core, Action::Destroy { message_id: id }, "destroyed"),
        Command::Agenda { days } => agenda(core, days),
        Command::Notices { ack } => notices(core, ack),
        Command::Calendars => calendars(core),
        Command::Identities => identities(core),
        Command::Quota => quota(core),
        Command::PushStatus => crate::push::status(core),
        Command::Features => features(core),
        Command::Masked(what) => masked(core, what),
        Command::Security => security(core),
        Command::Contacts { query } => contacts(core, query),
        Command::Files { space, what } => files(core, space, what),
        Command::Shared(what) => shared(core, what),
        Command::Admin(what) => crate::admin::run(core, what),
        Command::Share(what) => share(core, what),
        Command::Away(what) => away(core, what),
        Command::Filters(what) => filters(core, what),
        Command::Folder(what) => folder(core, what),
        Command::Spam { id, is_spam } => spam(core, id, is_spam),
        Command::Block { id } => block(core, id),
        Command::Unsubscribe { id, yes } => unsubscribe(core, id, yes),
        Command::Labels => labels(core),
        Command::Label(what) => label(core, what),
        Command::Send { to, subject, text } => send(core, to, subject, text),
        Command::SendAt { minutes, to, subject, text } => send_at(core, minutes, to, subject, text),
        Command::SendTimed { undo, to, subject } => send_timed(core, undo, to, subject),
        Command::Scheduled => scheduled(core),
        Command::Unschedule { id } => unschedule(core, id),
        Command::Identity(what) => identity(core, what),
        Command::Ai(what) => ai::run(core, what, std::env::var(ai::KEY_VARIABLE).ok()),
        Command::Crypto(what) => crate::crypto::run(core, what),
        Command::SignOut => sign_out(core),
    }
}

fn sign_in(core: &Core, server_url: String) -> Result<(), String> {
    let url = core.begin_sign_in(server_url).map_err(|e| e.to_string())?;
    println!("Open this address to sign in:\n{url}");
    offer_browser(&url);
    println!("Waiting for the browser (up to 5 minutes)...");
    let account = core.finish_sign_in().map_err(|e| e.to_string())?;
    println!("Signed in.");
    print_account(&account);
    Ok(())
}

/// Opens `url` in the browser, unless $KWEB_NO_BROWSER is set (for a sign-in finished by a script
/// or elsewhere): then, or when it fails, the user opens the printed address.
pub(crate) fn offer_browser(url: &str) {
    if std::env::var_os("KWEB_NO_BROWSER").is_some() {
        println!("(KWEB_NO_BROWSER is set: open the address yourself)");
    } else if let Err(e) = open_browser(url) {
        println!("(could not open the browser: {e}; open the address yourself)");
    }
}

/// Hands the URL to the system's opener as a single argument, never through a shell: the
/// authorize URL contains `&`, which `cmd` would take as a command separator.
fn open_browser(url: &str) -> Result<(), String> {
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err("not an http(s) address".into());
    }
    let mut command = if cfg!(windows) {
        let mut c = process::Command::new("rundll32");
        c.args(["url.dll,FileProtocolHandler", url]);
        c
    } else if cfg!(target_os = "macos") {
        let mut c = process::Command::new("open");
        c.arg(url);
        c
    } else {
        let mut c = process::Command::new("xdg-open");
        c.arg(url);
        c
    };
    command
        .stdin(process::Stdio::null())
        .stdout(process::Stdio::null())
        .stderr(process::Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

fn status(core: &Core) -> Result<(), String> {
    match core.account() {
        Some(account) => {
            println!("Signed in.");
            print_account(&account);
        }
        None => println!("Not signed in. Run: kweb sign-in <server-url>"),
    }
    Ok(())
}

fn print_account(account: &Account) {
    println!("  user:      {}", account.username);
    println!("  server:    {}", account.server_url);
    println!("  account:   {}", account.id);
    println!("  signed in: {} UTC", timefmt::utc(account.signed_in_at));
}

fn inbox(core: &Core, count: u32) -> Result<(), String> {
    core.check_once(Shade::Unknown).map_err(|e| e.to_string())?;
    let boxes = core.mailboxes().map_err(|e| e.to_string())?;
    let inbox = boxes.iter().find(|m| m.role.as_deref() == Some("inbox")).ok_or("the server has no Inbox")?;
    let messages = core.messages(inbox.id.clone(), count, 0).map_err(|e| e.to_string())?;
    if messages.is_empty() {
        println!("The Inbox is empty.");
    }
    for message in &messages {
        println!("{}", message_line(message));
    }
    Ok(())
}

/// `* 2026-01-02 09:30  Sender  Subject  [id]`; the star marks unread mail. The id is there
/// so it can be pasted into `kweb read` and friends.
fn message_line(m: &MessageHeader) -> String {
    let sender = if m.from_name.is_empty() { &m.from_email } else { &m.from_name };
    let marker = if m.is_unread { '*' } else { ' ' };
    format!(
        "{marker} {}  {}  {}  [{}]",
        timefmt::utc(m.received_at),
        one_line(sender),
        one_line(&m.subject),
        one_line(&m.id)
    )
}

fn mailboxes(core: &Core) -> Result<(), String> {
    core.check_once(Shade::Unknown).map_err(|e| e.to_string())?;
    let boxes = core.mailboxes().map_err(|e| e.to_string())?;
    println!("{:<10} {:<24} {:>6} {:>7} {:<6} id", "role", "name", "total", "unread", "notify");
    for m in boxes {
        let role = m.role.as_deref().unwrap_or("-");
        let notify = if m.notify { "yes" } else { "-" };
        println!("{:<10} {:<24} {:>6} {:>7} {:<6} {}", role, m.name, m.total_emails, m.unread_emails, notify, m.id);
    }
    Ok(())
}

/// Folder commands work from the cache and the server: a pass first, so the cache is current
/// and the refusals (a name that is taken, a role folder) are judged on what the server has.
fn folder(core: &Core, what: Folder) -> Result<(), String> {
    let failed = |e: kweb_core::Error| e.to_string();
    core.check_once(Shade::Unknown).map_err(failed)?;
    match what {
        Folder::Add { name, parent } => {
            let made = core.create_mailbox(name, parent).map_err(failed)?;
            println!("Made the folder {} [{}].", one_line(&made.name), made.id);
        }
        Folder::Rename { id, name } => {
            core.rename_mailbox(id.clone(), name).map_err(failed)?;
            println!("{id}: renamed.");
        }
        Folder::Move { id, parent } => {
            core.move_mailbox(id.clone(), parent).map_err(failed)?;
            println!("{id}: moved.");
        }
        Folder::Rm { id, with_mail } => {
            core.delete_mailbox(id.clone(), with_mail).map_err(failed)?;
            println!("{id}: deleted{}.", if with_mail { " (its mail went to the Trash)" } else { "" });
        }
        Folder::Notify { id, on } => {
            core.set_mailbox_notify(id.clone(), on).map_err(failed)?;
            println!("{id}: notifications {}.", if on { "on" } else { "off" });
        }
    }
    Ok(())
}

fn spam(core: &Core, id: String, is_spam: bool) -> Result<(), String> {
    core.report_spam(vec![id.clone()], is_spam).map_err(|e| e.to_string())?;
    core.check_once(Shade::Unknown).map_err(|e| {
        format!("{id} is changed locally but not sent yet (the next kweb command or watch will send it): {e}")
    })?;
    println!(
        "{id}: {}.",
        if is_spam { "reported as spam, moved to Junk" } else { "reported as not spam, moved to the Inbox" }
    );
    Ok(())
}

fn block(core: &Core, id: String) -> Result<(), String> {
    let filters = core.block_sender(id.clone()).map_err(|e| e.to_string())?;
    core.check_once(Shade::Unknown).map_err(|e| {
        format!("{id} is changed locally but not sent yet (the next kweb command or watch will send it): {e}")
    })?;
    println!("{id}: sender blocked, message moved to the Trash.");
    println!("{}", filters_text(&filters));
    Ok(())
}

/// How many matches `kweb search` lists.
const SEARCH_LIMIT: u32 = 20;

fn show(core: &Core, id: String) -> Result<(), String> {
    // The header is only for the subject and the arrival time; the body is fetched if needed.
    let header = core.message(id.clone()).map_err(|e| e.to_string())?;
    let body = core.message_body(id).map_err(|e| e.to_string())?;
    print!("{}", message_text(header.as_ref(), &body));
    Ok(())
}

fn search(core: &Core, query: String) -> Result<(), String> {
    let result = core.search(query.clone(), None, SEARCH_LIMIT).map_err(|e| e.to_string())?;
    if result.from_cache {
        println!("(the server could not be reached: only cached mail was searched, by sender, subject and preview)");
    }
    if result.messages.is_empty() {
        println!("No matches.");
    }
    // Where the words are found, under each hit. The marks are brackets. Without the server
    // there are none.
    let ids: Vec<String> = result.messages.iter().map(|m| m.id.clone()).collect();
    let snippets = core.search_snippets(query, ids).map_err(|e| e.to_string())?;
    for message in &result.messages {
        println!("{}", message_line(message));
        let preview = snippets.iter().find(|s| s.message_id == message.id).and_then(|s| s.preview.as_ref());
        if let Some(preview) = preview {
            println!("      {}", bracketed(preview));
        }
    }
    Ok(())
}

/// The text with each marked stretch between `[` and `]`. The marks count UTF-16 units. Control
/// characters are left out: the text comes from a stranger's mail.
fn bracketed(marked: &Marked) -> String {
    let units: Vec<u16> = marked.text.encode_utf16().collect();
    let mut out = String::new();
    let mut at = 0;
    for mark in &marked.marks {
        let (start, end) = ((mark.start as usize).min(units.len()), (mark.end as usize).min(units.len()));
        if start < at || end <= start {
            continue;
        }
        out.push_str(&String::from_utf16_lossy(&units[at..start]));
        out.push('[');
        out.push_str(&String::from_utf16_lossy(&units[start..end]));
        out.push(']');
        at = end;
    }
    out.push_str(&String::from_utf16_lossy(&units[at..]));
    one_line(&out)
}

/// What `kweb unsubscribe` says a list offers, and what it would do.
fn unsubscribe_text(info: &Unsubscribe) -> String {
    let yes = |b: bool| if b { "yes" } else { "no" };
    let mut out = format!("One-click request: {}\nBy mail: {}\n", yes(info.one_click), yes(info.by_mail));
    match &info.web_url {
        Some(url) => out.push_str(&format!("Web page: {}\n", one_line(url))),
        None => out.push_str("Web page: -\n"),
    }
    out.push_str(match (info.one_click, info.by_mail, &info.web_url) {
        (true, _, _) => {
            "It would send the list's server one request that asks to be removed (nothing of yours goes along)."
        }
        (false, true, _) => "It would send a message to the list's address, from the address the mail came to.",
        (false, false, _) => "It cannot do this itself: open the web page and leave the list there.",
    });
    out
}

fn unsubscribe(core: &Core, id: String, yes: bool) -> Result<(), String> {
    let failed = |e: kweb_core::Error| e.to_string();
    let Some(info) = core.unsubscribe_info(id.clone()).map_err(failed)? else {
        println!("{id}: the message gives no way to leave a list.");
        return Ok(());
    };
    println!("{}", unsubscribe_text(&info));
    if !yes {
        if info.one_click || info.by_mail {
            println!("Add --yes to do it.");
        }
        return Ok(());
    }
    // A fresh cache does not know yet which addresses the user can send as: one check brings them.
    if info.by_mail && core.identities().map_err(failed)?.is_empty() {
        core.check_once(Shade::Unknown).map_err(failed)?;
    }
    core.unsubscribe(id.clone()).map_err(failed)?;
    // A message to the list goes with this pass.
    core.check_once(Shade::Unknown)
        .map_err(|e| format!("{id}: queued, not sent yet (the next kweb command or watch will send it): {e}"))?;
    println!("{id}: done.");
    Ok(())
}

fn labels(core: &Core) -> Result<(), String> {
    core.check_once(Shade::Unknown).map_err(|e| e.to_string())?;
    let all = core.labels().map_err(|e| e.to_string())?;
    if all.is_empty() {
        println!("No labels.");
    }
    for l in all {
        println!("{}  [{}]", one_line(&l.name), one_line(&l.id));
    }
    Ok(())
}

/// Like the folder commands, a pass first, so the cache is current.
fn label(core: &Core, what: Label) -> Result<(), String> {
    let failed = |e: kweb_core::Error| e.to_string();
    core.check_once(Shade::Unknown).map_err(failed)?;
    match what {
        Label::Add { name } => {
            let made = core.create_label(name).map_err(failed)?;
            println!("Made the label {} [{}].", one_line(&made.name), one_line(&made.id));
        }
        Label::Rm { id } => {
            core.delete_label(id.clone()).map_err(failed)?;
            println!("{id}: removed from the list (mail that has it keeps the keyword).");
        }
        Label::Set { message_id, label_id, on } => {
            core.set_label(vec![message_id.clone()], label_id.clone(), on).map_err(failed)?;
            core.check_once(Shade::Unknown).map_err(|e| {
                format!("{message_id} is changed locally but not sent yet (the next kweb command or watch will send it): {e}")
            })?;
            println!("{message_id}: label {label_id} {}.", if on { "put on" } else { "taken off" });
        }
        Label::Show { label_id } => {
            let result = core.label_messages(label_id, SEARCH_LIMIT).map_err(failed)?;
            if result.from_cache {
                println!("(the server could not be reached: only cached mail is shown)");
            }
            if result.messages.is_empty() {
                println!("No mail has this label.");
            }
            for message in &result.messages {
                println!("{}", message_line(message));
            }
        }
    }
    Ok(())
}

/// What `kweb show` prints. Mail is written by strangers, so control characters (a terminal
/// escape sequence) are left out of everything taken from it.
fn message_text(header: Option<&MessageHeader>, body: &MessageBody) -> String {
    let mut out = String::new();
    let mut line = |label: &str, value: String| {
        if !value.is_empty() {
            out.push_str(&format!("{label:<9}{}\n", one_line(&value)));
        }
    };
    if let Some(h) = header {
        let from = Address { name: h.from_name.clone(), email: h.from_email.clone() };
        line("From:", addresses(&[from]));
    }
    line("To:", addresses(&body.to));
    line("Cc:", addresses(&body.cc));
    let sent = body.sent_at.or(header.map(|h| h.received_at));
    line("Date:", sent.map(|t| format!("{} UTC", timefmt::utc(t))).unwrap_or_default());
    line("Subject:", header.map(|h| h.subject.clone()).unwrap_or_default());
    out.push('\n');
    match (&body.text, &body.html) {
        (Some(text), _) => {
            out.push_str(&printable(text));
            out.push('\n');
        }
        (None, Some(_)) => out.push_str("(This message has only an HTML version, which kweb does not show.)\n"),
        (None, None) => out.push_str("(This message has no text.)\n"),
    }
    if body.is_truncated {
        out.push_str("(The text is longer than kweb fetches: the end is missing.)\n");
    }
    let files: Vec<_> = body.attachments.iter().filter(|a| !a.is_inline).collect();
    if !files.is_empty() {
        out.push_str("\nAttachments:\n");
        for a in files {
            let name = if a.name.is_empty() { "(no name)" } else { &a.name };
            out.push_str(&format!("  {}  {}  {}\n", one_line(name), size_text(a.size), one_line(&a.mime_type)));
        }
    }
    out
}

/// `Name <address>`, or just the address.
fn addresses(list: &[Address]) -> String {
    let one = |a: &Address| if a.name.is_empty() { a.email.clone() } else { format!("{} <{}>", a.name, a.email) };
    list.iter().map(one).collect::<Vec<_>>().join(", ")
}

/// For a value that must stay on its line (a name, a subject): no control characters at all,
/// so mail cannot add lines of its own or steer the terminal.
fn one_line(text: &str) -> String {
    text.chars().filter(|c| !c.is_control() && !matches!(c, '\u{2028}' | '\u{2029}')).collect()
}

/// For the text of a mail: keeps new lines and tabs, drops other control characters.
pub(crate) fn printable(text: &str) -> String {
    text.chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\t')).collect()
}

/// `512 B`, `1.5 KB`, `3.2 MB`.
fn size_text(bytes: u64) -> String {
    match bytes {
        0..1024 => format!("{bytes} B"),
        1024..1_048_576 => format!("{:.1} KB", bytes as f64 / 1024.0),
        _ => format!("{:.1} MB", bytes as f64 / 1_048_576.0),
    }
}

fn watch(core: &Core) -> Result<(), String> {
    let account = core.account().ok_or("not signed in. Run: kweb sign-in <server-url>")?;
    println!("Watching {} (Ctrl+C to stop).", account.username);
    core.start(Arc::new(Printer));
    // The core works on its own threads; Ctrl+C ends the process.
    loop {
        thread::park();
    }
}

/// Runs the action against the cache, then one pass so it reaches the server before we exit.
fn act(core: &Core, action: Action, done: &str) -> Result<(), String> {
    let id = match &action {
        Action::MarkRead { message_id }
        | Action::MarkUnread { message_id }
        | Action::Archive { message_id }
        | Action::Delete { message_id }
        | Action::Destroy { message_id }
        | Action::Flag { message_id }
        | Action::Unflag { message_id }
        | Action::Move { message_id, .. } => message_id.clone(),
    };
    core.submit(action).map_err(|e| e.to_string())?;
    core.check_once(Shade::Unknown).map_err(|e| {
        format!("{id} is changed locally but not sent yet (the next kweb command or watch will send it): {e}")
    })?;
    println!("{id}: {done}.");
    Ok(())
}

fn calendars(core: &Core) -> Result<(), String> {
    let list = core.calendars().map_err(|e| e.to_string())?;
    if list.is_empty() {
        println!("No calendars.");
    }
    for c in &list {
        println!("{}", calendar_line(c));
    }
    Ok(())
}

/// `Personal  default  shown  writable  #3a7bd5  [id]`
fn calendar_line(c: &Calendar) -> String {
    let flags = [
        if c.is_default { "default" } else { "-" },
        if c.is_visible { "shown" } else { "hidden" },
        if c.may_write { "writable" } else { "read-only" },
    ];
    let color = c.color.as_deref().map_or_else(|| "-".to_string(), one_line);
    format!("{}  {}  {}  [{}]", one_line(&c.name), flags.join("  "), color, one_line(&c.id))
}

fn notices(core: &Core, ack: bool) -> Result<(), String> {
    let list = core.server_notices().map_err(|e| e.to_string())?;
    if list.is_empty() {
        println!("The server holds no notices.");
    }
    for n in &list {
        println!("{}  {}", one_line(&n.id), describe_notice(n));
    }
    if ack && !list.is_empty() {
        core.acknowledge_notices(list.iter().map(|n| n.id.clone()).collect()).map_err(|e| e.to_string())?;
        println!("Acknowledged {}.", list.len());
    }
    Ok(())
}

fn describe_notice(n: &kweb_core::model::Notice) -> String {
    use kweb_core::model::{NoticeKind as K, NoticeThing as T};
    let thing = match n.thing {
        T::Event => "an event",
        T::Mailbox => "a mailbox",
        T::Calendar => "a calendar",
        T::AddressBook => "an address book",
        T::Other => "something",
    };
    // A name and a title written by another person: one line, no control characters.
    let when = n.local_start.as_deref().map(|s| format!(" ({})", one_line(s))).unwrap_or_default();
    let (who, title) = (one_line(&n.who), one_line(&n.title));
    let n = kweb_core::model::Notice { who, title, ..n.clone() };
    match n.kind {
        K::EventInvited => format!("{} invited you to \"{}\"{when}", n.who, n.title),
        K::EventAdded => format!("{} added \"{}\"{when} to your calendar", n.who, n.title),
        K::EventChanged => format!("{} changed \"{}\"{when}", n.who, n.title),
        K::EventCancelled => format!("{} cancelled \"{}\"{when}", n.who, n.title),
        K::ShareNew => format!("{} shared {thing} with you", n.who),
        K::ShareChanged => format!("{} changed what you can do in {thing}", n.who),
        K::ShareEnded => format!("{} stopped sharing {thing} with you", n.who),
    }
}

#[cfg(test)]
mod notice_tests {
    use super::*;
    use kweb_core::model::{Notice, NoticeKind, NoticeThing};

    #[test]
    fn a_notice_is_printed_on_one_line() {
        let n = Notice {
            id: "ce:1".into(),
            kind: NoticeKind::EventAdded,
            thing: NoticeThing::Event,
            who: "Ann\nFake: line\x1b[2J".into(),
            title: "Lunch\r\nstatus: ok".into(),
            local_start: Some("2026-11-26T10:00:00\n".into()),
            time_zone: None,
            all_day: false,
            at: 0,
        };
        let text = describe_notice(&n);
        assert!(!text.chars().any(|c| c.is_control()), "{text:?}");
        assert!(text.starts_with("AnnFake: line[2J added \"Lunchstatus: ok\""), "{text:?}");
    }
}

fn agenda(core: &Core, days: u32) -> Result<(), String> {
    let zone = timefmt::zone_from_env(std::env::var("TZ").ok().as_deref());
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(|e| e.to_string())?;
    let (from, to) = timefmt::span(now.as_secs() as i64, days, zone);
    let agenda = core.agenda(from, to, zone.name().to_string()).map_err(|e| e.to_string())?;
    if agenda.from_cache {
        println!("(offline: this is what the cache holds, and may be incomplete)");
    }
    if agenda.entries.is_empty() {
        println!("Nothing in the next {days} days.");
    }
    let mut last_day = String::new();
    for entry in &agenda.entries {
        let day = timefmt::day(entry.starts_at, zone);
        if day != last_day {
            println!("{day}");
            last_day = day;
        }
        println!("  {}", agenda_line(entry, zone));
    }
    Ok(())
}

/// `09:00-10:30  Title  @ Place  [id]`; an all-day entry says `all day`, a task `[ ]` or `[x]`
/// and its due time. A repeating entry's id carries the occurrence after a `#`.
fn agenda_line(o: &Occurrence, zone: chrono_tz::Tz) -> String {
    let when = if o.all_day {
        "all day".to_string()
    } else if o.is_task {
        format!("{} due", timefmt::clock(o.starts_at, zone))
    } else if o.ends_at > o.starts_at {
        format!("{}-{}", timefmt::clock(o.starts_at, zone), timefmt::clock(o.ends_at, zone))
    } else {
        timefmt::clock(o.starts_at, zone)
    };
    let task = match (o.is_task, o.is_done) {
        (false, _) => "",
        (true, false) => "[ ] ",
        (true, true) => "[x] ",
    };
    let place = if o.location.is_empty() { String::new() } else { format!("  @ {}", one_line(&o.location)) };
    let id = match &o.recurrence_id {
        Some(r) => format!("{}#{}", one_line(&o.event_id), one_line(r)),
        None => one_line(&o.event_id),
    };
    format!("{when}  {task}{}{place}  [{id}]", one_line(&o.title))
}

fn identities(core: &Core) -> Result<(), String> {
    core.check_once(Shade::Unknown).map_err(|e| e.to_string())?;
    let list = core.identities().map_err(|e| e.to_string())?;
    if list.is_empty() {
        println!("The server lists no identities.");
    }
    for identity in &list {
        println!("{}", identity_line(identity));
    }
    Ok(())
}

/// `[id] Name <address>`, with a note when there is a signature.
fn identity_line(i: &Identity) -> String {
    let who = addresses(&[Address { name: i.name.clone(), email: i.email.clone() }]);
    let sig = if i.signature.is_empty() { "" } else { "  (has a signature)" };
    format!("[{}] {}{sig}", one_line(&i.id), one_line(&who))
}

fn send_at(core: &Core, minutes: u32, to: String, subject: String, text: String) -> Result<(), String> {
    if core.identities().map_err(|e| e.to_string())?.is_empty() {
        core.check_once(Shade::Unknown).map_err(|e| e.to_string())?;
    }
    let mut draft = core.new_draft(DraftKind::New, "UTC".into()).map_err(|e| e.to_string())?;
    draft.to = vec![Address { name: String::new(), email: to.trim().to_string() }];
    draft.subject = subject;
    draft.body = format!("{text}{}", draft.body);
    let id = draft.id.clone();
    let at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
        .saturating_add(i64::from(minutes) * 60);
    match core.schedule_send(draft, at) {
        Ok(held) => {
            println!("{}: held by the server until {} UTC.", held.id, timefmt::utc(held.send_at));
            Ok(())
        }
        Err(e) => Err(format!("{e} (the draft {id} is kept)")),
    }
}

fn scheduled(core: &Core) -> Result<(), String> {
    let list = core.scheduled_sends().map_err(|e| e.to_string())?;
    if list.is_empty() {
        println!("The server holds nothing back.");
    }
    for held in &list {
        println!(
            "[{}] {} UTC  {}  to {}",
            one_line(&held.id),
            timefmt::utc(held.send_at),
            one_line(&held.subject),
            one_line(&held.to.join(", "))
        );
    }
    Ok(())
}

fn unschedule(core: &Core, id: String) -> Result<(), String> {
    let draft = core.cancel_scheduled(id).map_err(|e| e.to_string())?;
    println!("Taken back: draft {} ({}).", draft.id, one_line(&draft.subject));
    Ok(())
}

fn identity(core: &Core, what: IdentityCommand) -> Result<(), String> {
    match what {
        IdentityCommand::List => {
            for i in core.identity_details().map_err(|e| e.to_string())? {
                let who = addresses(&[Address { name: i.name.clone(), email: i.email.clone() }]);
                println!(
                    "[{}] {}{}{}",
                    one_line(&i.id),
                    one_line(&who),
                    if i.is_default { "  (default)" } else { "" },
                    if i.may_delete { "" } else { "  (cannot be deleted)" }
                );
                println!(
                    "    reply-to: {}",
                    if i.reply_to.is_empty() { "-".to_string() } else { one_line(&i.reply_to) }
                );
                println!(
                    "    signature: {}",
                    if i.signature.is_empty() { "-".to_string() } else { one_line(&i.signature) }
                );
            }
            Ok(())
        }
        IdentityCommand::Set { id, name, signature, reply_to } => {
            let current = core
                .identity_details()
                .map_err(|e| e.to_string())?
                .into_iter()
                .find(|i| i.id == id)
                .ok_or_else(|| format!("there is no sender '{id}'"))?;
            let saved = core
                .save_identity(
                    Some(id),
                    name,
                    current.email.clone(),
                    reply_to.unwrap_or(current.reply_to),
                    signature.unwrap_or(current.signature),
                )
                .map_err(|e| e.to_string())?;
            println!("Saved [{}] {}.", one_line(&saved.id), one_line(&saved.name));
            Ok(())
        }
        IdentityCommand::Default { id } => {
            core.set_default_identity(id.clone()).map_err(|e| e.to_string())?;
            println!("[{id}] is the sender new messages start with.");
            Ok(())
        }
    }
}

fn quota(core: &Core) -> Result<(), String> {
    let list = core.quota().map_err(|e| e.to_string())?;
    if list.is_empty() {
        println!("The server reports no quota.");
    }
    for q in &list {
        println!("{}", quota_line(q));
    }
    Ok(())
}

/// `Storage: 1.5 KB of 9.8 KB`, `Messages: 7`, with "no limit" when the server sets none.
fn quota_line(q: &Quota) -> String {
    let amount = |n: u64| if q.resource == "octets" { size_text(n) } else { n.to_string() };
    match q.limit {
        Some(limit) => format!("{}: {} of {}", one_line(&q.name), amount(q.used), amount(limit)),
        None => format!("{}: {} (no limit)", one_line(&q.name), amount(q.used)),
    }
}

fn contacts(core: &Core, query: String) -> Result<(), String> {
    let list = core.contacts(query).map_err(|e| e.to_string())?;
    if list.from_cache {
        println!("(offline: this is what the cache holds, and may be out of date)");
    }
    if list.rows.is_empty() {
        println!("No contacts.");
    }
    for row in &list.rows {
        println!("{}", contact_line(row));
    }
    Ok(())
}

/// `Name  <address>  Organization  [id]`; what a contact does not have is left out.
fn contact_line(r: &ContactRow) -> String {
    let address = if r.email.is_empty() { String::new() } else { format!("  <{}>", one_line(&r.email)) };
    let organization = if r.organization.is_empty() || r.organization == r.name {
        String::new()
    } else {
        format!("  {}", one_line(&r.organization))
    };
    format!("{}{address}{organization}  [{}]", one_line(&r.name), one_line(&r.id))
}

/// How many messages `kweb shared mail <account> <mailbox-id>` lists.
const SHARED_MAIL_LIMIT: u32 = 20;

fn share(core: &Core, what: Share) -> Result<(), String> {
    let fail = |e: kweb_core::Error| e.to_string();
    let show = |shares: &[kweb_core::model::Share]| {
        if shares.is_empty() {
            println!("Not shared with anybody.");
        }
        for s in shares {
            let level = match s.level {
                ShareLevel::Read => "read",
                ShareLevel::Write => "write",
            };
            println!(
                "{}  {}  {}  [{}]",
                level,
                one_line(&s.person.name),
                one_line(&s.person.email),
                one_line(&s.person.id)
            );
        }
    };
    match what {
        Share::List { kind, id } => show(&core.shares(kind, id).map_err(fail)?),
        Share::Set { kind, id, person, level } => show(&core.set_share(kind, id, person, level).map_err(fail)?),
        Share::People { text } => {
            let people = core.share_people(text).map_err(fail)?;
            if people.is_empty() {
                println!("Nobody found.");
            }
            for p in &people {
                println!("{}  {}  [{}]", one_line(&p.name), one_line(&p.email), one_line(&p.id));
            }
        }
    }
    Ok(())
}

fn shared(core: &Core, what: Shared) -> Result<(), String> {
    let fail = |e: kweb_core::Error| e.to_string();
    match what {
        Shared::Accounts => {
            let accounts = core.shared_accounts().map_err(fail)?;
            if accounts.is_empty() {
                println!("Nobody shares mail, calendars or contacts with you.");
            }
            for a in &accounts {
                let kinds: Vec<&str> =
                    [(a.has_mail, "mail"), (a.has_calendars, "calendars"), (a.has_contacts, "contacts")]
                        .iter()
                        .filter(|(has, _)| *has)
                        .map(|(_, name)| *name)
                        .collect();
                println!("{}  {}  [{}]", one_line(&a.name), kinds.join(", "), one_line(&a.account_id));
            }
        }
        Shared::Mail { account, mailbox: None } => {
            let folders = core.shared_mailboxes(account).map_err(fail)?;
            if folders.is_empty() {
                println!("No folders are shared.");
            }
            for f in &folders {
                let mut may = Vec::new();
                if f.may_mark {
                    may.push("mark");
                }
                if f.may_add {
                    may.push("add");
                }
                if f.may_remove {
                    may.push("remove");
                }
                let rights = if may.is_empty() { "read only".to_string() } else { may.join(", ") };
                println!("{:<24} {:>6} {:>7}  {}  [{}]", one_line(&f.name), f.total, f.unread, rights, one_line(&f.id));
            }
        }
        Shared::Mail { account, mailbox: Some(mailbox) } => {
            let page = core.shared_messages(account, mailbox, 0, SHARED_MAIL_LIMIT).map_err(fail)?;
            if page.messages.is_empty() {
                println!("The folder is empty.");
            }
            for message in &page.messages {
                println!("{}", message_line(message));
            }
            if page.total as usize > page.messages.len() {
                println!("({} of {} shown)", page.messages.len(), page.total);
            }
        }
        Shared::Show { account, id } => {
            let message = core.shared_message(account, id).map_err(fail)?;
            print!("{}", message_text(Some(&message.header), &message.body));
        }
        Shared::Agenda { account, days } => {
            let zone = timefmt::zone_from_env(std::env::var("TZ").ok().as_deref());
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(|e| e.to_string())?;
            let (from, to) = timefmt::span(now.as_secs() as i64, days, zone);
            let agenda = core.shared_agenda(account, from, to, zone.name().to_string()).map_err(fail)?;
            if agenda.entries.is_empty() {
                println!("Nothing in the next {days} days.");
            }
            let mut last_day = String::new();
            for entry in &agenda.entries {
                let day = timefmt::day(entry.starts_at, zone);
                if day != last_day {
                    println!("{day}");
                    last_day = day;
                }
                println!("  {}", agenda_line(entry, zone));
            }
        }
        Shared::Contacts { account, query } => {
            let rows = core.shared_contacts(account, query).map_err(fail)?;
            if rows.is_empty() {
                println!("No contacts.");
            }
            for row in &rows {
                println!("{}", contact_line(row));
            }
        }
    }
    Ok(())
}

fn files(core: &Core, space: Option<String>, what: Files) -> Result<(), String> {
    let fail = |e: kweb_core::Error| e.to_string();
    match what {
        Files::Spaces => {
            for s in core.file_spaces().map_err(fail)? {
                let name = if s.account_id.is_none() { "your own".to_string() } else { one_line(&s.name) };
                let id = s.account_id.as_deref().map_or(String::new(), |id| format!("  --space {}", one_line(id)));
                println!("{name}{id}  (upload up to {})", size_text(s.max_upload));
            }
        }
        Files::List { folder } => {
            let listing = core.files(space, folder).map_err(fail)?;
            let path: Vec<String> = listing.path.iter().map(|f| one_line(&f.name)).collect();
            println!("/{}{}", path.join("/"), if listing.may_add { "" } else { "  (read only)" });
            if listing.entries.is_empty() {
                println!("Empty.");
            }
            for entry in &listing.entries {
                println!("{}", file_line(entry));
            }
        }
        Files::Put { path, folder, replace } => {
            let name = std::path::Path::new(&path)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .ok_or("that path has no file name")?;
            let entry = core.file_upload(space, folder, name, String::new(), path, replace).map_err(fail)?;
            println!("uploaded: {}", file_line(&entry));
        }
        Files::Get { id, path } => {
            let entry = find_file(core, &space, &id)?;
            let blob = entry.blob_id.ok_or("that is not a file")?;
            core.file_download(space, blob, path.clone()).map_err(fail)?;
            println!("saved {} to {path}", size_text(entry.size));
        }
        Files::Mkdir { name, folder } => {
            let entry = core.file_create_folder(space, folder, name).map_err(fail)?;
            println!("made: {}", file_line(&entry));
        }
        Files::Rm { id } => {
            core.file_delete(space, id).map_err(fail)?;
            println!("deleted");
        }
        Files::Link { id, what } => {
            if space.is_some() {
                return Err("public links can only be made for your own files".into());
            }
            let Some(limits) = core.public_link_limits().map_err(fail)? else {
                return Err("this server has no public links".into());
            };
            let entry = find_file(core, &space, &id)?;
            // The link is a secret: printed only here, on the user's own request.
            match what {
                LinkAction::List => {
                    let links = core.public_links(entry).map_err(fail)?;
                    if links.is_empty() {
                        println!("no public links");
                    }
                    for link in links {
                        println!("{}  expires {}  [{}]", link.url, timefmt::utc(link.expires), one_line(&link.id));
                    }
                }
                LinkAction::New { days } => {
                    let expires_in = days.map_or(limits.default_expires_in, |d| d * 86_400);
                    let link = core.public_link_create(entry, expires_in).map_err(fail)?;
                    println!("{}  expires {}  [{}]", link.url, timefmt::utc(link.expires), one_line(&link.id));
                }
                LinkAction::Revoke { link } => {
                    core.public_link_revoke(entry, link).map_err(fail)?;
                    println!("revoked");
                }
            }
        }
    }
    Ok(())
}

/// `name/  [id]` for a folder, `name  size  [id]` for a file. The server has no "get one by
/// id" for the app's use, so a file is looked for folder by folder from the top.
fn file_line(e: &FileEntry) -> String {
    let name = one_line(&e.name);
    match e.kind {
        FileKind::Folder => format!("{name}/  [{}]", one_line(&e.id)),
        FileKind::File => format!("{name}  {}  [{}]", size_text(e.size), one_line(&e.id)),
        FileKind::Other => format!("{name}  (link)  [{}]", one_line(&e.id)),
    }
}

fn find_file(core: &Core, space: &Option<String>, id: &str) -> Result<FileEntry, String> {
    let mut todo: Vec<Option<String>> = vec![None];
    while let Some(folder) = todo.pop() {
        let listing = core.files(space.clone(), folder).map_err(|e| e.to_string())?;
        for entry in listing.entries {
            if entry.id == id {
                return Ok(entry);
            }
            if entry.kind == FileKind::Folder {
                todo.push(Some(entry.id));
            }
        }
    }
    Err(format!("no file with the id {id}"))
}

fn features(core: &Core) -> Result<(), String> {
    let f = core.account_features().map_err(|e| e.to_string())?;
    let yes = |on: bool| if on { "yes" } else { "no" };
    println!("edition: {}", if f.edition.is_empty() { "not stated" } else { &f.edition });
    println!("masked addresses: {}", yes(f.masked_email));
    println!("account security settings: {}", yes(f.security));
    if f.needs_sign_in {
        println!("The server offers more than this sign-in was allowed: sign in again to use it.");
    }
    Ok(())
}

fn masked_line(a: &MaskedAddress) -> String {
    let note = if a.description.is_empty() { String::new() } else { format!("  {}", one_line(&a.description)) };
    let site = if a.for_domain.is_empty() { String::new() } else { format!("  for {}", one_line(&a.for_domain)) };
    let made = a.created_at.map(|t| format!("  made {}", timefmt::utc(t))).unwrap_or_default();
    format!("{}  {}  {}{note}{site}{made}", a.id, if a.enabled { "on " } else { "off" }, a.email)
}

fn masked(core: &Core, what: Masked) -> Result<(), String> {
    let failed = |e: kweb_core::Error| e.to_string();
    match what {
        Masked::List => {
            let list = core.masked_addresses().map_err(failed)?;
            for a in &list.addresses {
                println!("{}", masked_line(a));
            }
            match list.limit {
                Some(limit) => println!("{} of {limit} masked addresses", list.addresses.len()),
                None => println!("{} masked addresses", list.addresses.len()),
            }
        }
        Masked::New { note, site, prefix } => {
            println!("{}", masked_line(&core.create_masked_address(note, site, prefix).map_err(failed)?))
        }
        Masked::Switch { id, on } => {
            core.update_masked_address(id, on, None).map_err(failed)?;
            println!("{}", if on { "switched on" } else { "switched off" });
        }
        Masked::Rm { id } => {
            core.delete_masked_address(id).map_err(failed)?;
            println!("deleted");
        }
    }
    Ok(())
}

/// Never a secret: the server does not list them, and the names of what exists are all there is.
fn security(core: &Core) -> Result<(), String> {
    let s = core.account_security().map_err(|e| e.to_string())?;
    println!(
        "two-step codes: {}",
        if !s.access.password {
            "not allowed for this account"
        } else if s.two_step {
            "on"
        } else {
            "off"
        }
    );
    let when = |t: Option<i64>| t.map(|t| format!(" ({})", timefmt::utc(t))).unwrap_or_default();
    let section = |title: &str, allowed: bool, lines: Vec<String>| {
        if !allowed {
            println!("{title}: not allowed for this account");
            return;
        }
        println!("{title}: {}", lines.len());
        for line in lines {
            println!("  {line}");
        }
    };
    let credential = |c: &Credential| {
        let expires = c.expires_at.map(|t| format!(", expires {}", timefmt::utc(t))).unwrap_or_default();
        format!("{}  {}{expires}", c.id, one_line(&c.description))
    };
    section("app passwords", s.access.app_passwords, s.app_passwords.iter().map(credential).collect());
    section("API keys", s.access.api_keys, s.api_keys.iter().map(credential).collect());
    section(
        "passkeys",
        s.access.passkeys,
        s.passkeys.iter().map(|p| format!("{}  {}{}", p.id, one_line(&p.name), when(p.created_at))).collect(),
    );
    section(
        "connected apps",
        s.access.connected_apps,
        s.connected_apps
            .iter()
            .map(|a| {
                let own = if a.is_this_app { "  (this app)" } else { "" };
                format!("{}  {}  [{}]{own}", a.id, one_line(&a.name), a.scopes.join(", "))
            })
            .collect(),
    );
    Ok(())
}

/// Shows the away message, or switches it on (from now on, with the given text; the subject
/// stays as it is) or off (everything else stays as it is).
fn away(core: &Core, what: Away) -> Result<(), String> {
    let current = core.away_message().map_err(|e| e.to_string())?;
    let message = match what {
        Away::Show => {
            println!("{}", away_text(&current));
            return Ok(());
        }
        Away::On { text } => AwayMessage { is_enabled: true, from: None, until: None, text, ..current },
        Away::Off => AwayMessage { is_enabled: false, ..current },
    };
    core.set_away_message_keeping_filters(message).map_err(|e| e.to_string())?;
    let now = core.away_message().map_err(|e| e.to_string())?;
    println!("{}", away_text(&now));
    Ok(())
}

/// Shows the filters, prints their script, switches them on or off, or adds a rule from a
/// message. A rule added here is saved without switching the filters on.
fn filters(core: &Core, what: Filters) -> Result<(), String> {
    let failed = |e: kweb_core::Error| e.to_string();
    match what {
        Filters::Show => println!("{}", filters_text(&core.filters().map_err(failed)?)),
        Filters::Text => {
            let f = core.filters().map_err(failed)?;
            match f.text.is_empty() {
                true => println!("(no filter script on the server yet)"),
                false => print!("{}", printable(&f.text)),
            }
        }
        Filters::On => {
            let before = core.filters().map_err(failed)?;
            if before.away_is_on {
                println!("Switching on turns the away message off.");
            }
            if let Some(name) = &before.other_active {
                println!("Switching on turns the other active script off: {}", one_line(name));
            }
            println!("{}", filters_text(&core.set_filters_active(true).map_err(failed)?));
        }
        Filters::Off => println!("{}", filters_text(&core.set_filters_active(false).map_err(failed)?)),
        Filters::Rules => println!("{:#?}", core.filters_state().map_err(failed)?),
        Filters::RulesSave(path) => {
            let json = std::fs::read_to_string(&path).map_err(|e| format!("{path}: {e}"))?;
            core.filters_state().map_err(failed)?;
            println!("{:#?}", core.filters_save(json).map_err(failed)?);
        }
        Filters::RulesRaw(path) => {
            let text = std::fs::read_to_string(&path).map_err(|e| format!("{path}: {e}"))?;
            core.filters_state().map_err(failed)?;
            println!("{:#?}", core.filters_raw_save(text).map_err(failed)?);
        }
        Filters::RulesEnabled(on) => {
            core.filters_state().map_err(failed)?;
            println!("{:#?}", core.filters_set_enabled(on).map_err(failed)?);
        }
        Filters::RulesMigrate => {
            core.filters_state().map_err(failed)?;
            println!("{:#?}", core.filters_migrate_old().map_err(failed)?);
        }
        Filters::RulesReset => {
            core.filters_state().map_err(failed)?;
            println!("{:#?}", core.filters_reset_to_visual().map_err(failed)?);
        }
        Filters::AddFrom { message_id, folder_id } => {
            let current = core.filters().map_err(failed)?;
            if current.is_edited {
                return Err("the filter script was changed by hand; this tool does not overwrite it".into());
            }
            let mut rule = core.filter_from_message(message_id).map_err(failed)?;
            rule.move_to = Some(folder_id);
            let mut rules = current.rules;
            rules.push(rule);
            let saved = core.save_filters(rules, false, false).map_err(failed)?;
            println!("{}", filters_text(&saved));
        }
    }
    Ok(())
}

/// The state of the filters, then the rules one to a line.
fn filters_text(f: &kweb_core::model::Filters) -> String {
    let state = match (f.is_active, f.is_edited) {
        (true, true) => "Filters: on (the script was edited by hand)",
        (true, false) => "Filters: on",
        (false, true) => "Filters: off (the script was edited by hand)",
        (false, false) => "Filters: off",
    };
    let mut out = state.to_string();
    if f.is_stale {
        out.push_str(
            "
  stale: a folder was renamed; saving the rules again brings the script up to date",
        );
    }
    if f.away_is_on {
        out.push_str(
            "
  the away message is on: the server runs it in place of the filters",
        );
    }
    if let Some(name) = &f.other_active {
        out.push_str(&format!(
            "
  another script is the one the server runs: {}",
            one_line(name)
        ));
    }
    for (i, r) in f.rules.iter().enumerate() {
        let mut actions = Vec::new();
        if let Some(folder) = &r.move_to {
            actions.push(format!("move to {folder}{}", if r.folder_missing { " (gone)" } else { "" }));
        }
        if r.delete {
            actions.push("delete".to_string());
        }
        if r.mark_read {
            actions.push("mark read".to_string());
        }
        if r.star {
            actions.push("star".to_string());
        }
        if r.stop {
            actions.push("stop".to_string());
        }
        let how = if r.match_all { "all of" } else { "any of" };
        out.push_str(&format!(
            "\n  {}. {}{}: {how} {} condition{}: {}",
            i + 1,
            one_line(&r.name),
            if r.enabled { "" } else { " (off)" },
            r.conditions.len(),
            if r.conditions.len() == 1 { "" } else { "s" },
            actions.join(", ")
        ));
    }
    out
}

/// What the away message says, a line for the state and then the subject and text.
fn away_text(m: &AwayMessage) -> String {
    let state = if m.is_enabled { "Away message: on" } else { "Away message: off" };
    let when = match (m.from, m.until) {
        (None, None) => String::new(),
        (from, until) => {
            let at = |t: Option<i64>| t.map_or("-".to_string(), |t| format!("{} UTC", timefmt::utc(t)));
            format!(" (from {} until {})", at(from), at(until))
        }
    };
    let mut out = format!("{state}{when}");
    if !m.subject.is_empty() {
        out.push_str(&format!("\n  subject: {}", one_line(&m.subject)));
    }
    if !m.text.is_empty() {
        out.push_str(&format!("\n\n{}", printable(&m.text)));
    }
    out
}

/// Writes a plain message, sends it without the undo delay and runs one pass. Says whether
/// the server took it, still has it, or sent it back.
fn send(core: &Core, to: String, subject: String, text: String) -> Result<(), String> {
    // A fresh cache does not know yet which addresses the user can send as: one check brings them.
    if core.identities().map_err(|e| e.to_string())?.is_empty() {
        core.check_once(Shade::Unknown).map_err(|e| e.to_string())?;
    }
    let mut draft = core.new_draft(DraftKind::New, "UTC".into()).map_err(|e| e.to_string())?;
    draft.to = vec![Address { name: String::new(), email: to.trim().to_string() }];
    draft.subject = subject;
    // Above the signature the identity brings.
    draft.body = format!("{text}{}", draft.body);
    let id = draft.id.clone();
    if let Err(e) = core.send(draft, 0) {
        // Nothing was queued: do not leave the draft behind.
        let _ = core.discard_draft(id);
        return Err(e.to_string());
    }
    core.check_once(Shade::Unknown)
        .map_err(|e| format!("{id} is queued but not sent yet (the next pass will send it): {e}"))?;
    if let Some(back) = core.drafts().map_err(|e| e.to_string())?.into_iter().find(|d| d.id == id) {
        return Err(format!(
            "the server refused it: {}",
            one_line(back.send_error.as_deref().unwrap_or("no reason given"))
        ));
    }
    if core.pending_sends().map_err(|e| e.to_string())?.iter().any(|p| p.draft_id == id) {
        println!("{id}: queued; the server did not take it yet.");
    } else {
        println!("{id}: sent.");
    }
    Ok(())
}

/// Sends as the app does (`Core::send` with the Undo time: the server holds the message) and says when each step was
/// over, in milliseconds from the start: the user's call (copy and submission), the core letting the row go, the copy
/// in Sent, and, for the user's own address, the message in the Inbox.
fn send_timed(core: &Core, undo: u32, to: String, subject: String) -> Result<(), String> {
    use std::time::{Duration, Instant};
    if core.identities().map_err(|e| e.to_string())?.is_empty() {
        core.check_once(Shade::Unknown).map_err(|e| e.to_string())?;
    }
    let own = core.identities().map_err(|e| e.to_string())?.iter().any(|i| i.email.eq_ignore_ascii_case(to.trim()));
    // One word the search finds again, and only in this message.
    let tag = format!(
        "kwebt{}",
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis())
    );
    let mut draft = core.new_draft(DraftKind::New, "UTC".into()).map_err(|e| e.to_string())?;
    draft.to = vec![Address { name: String::new(), email: to.trim().to_string() }];
    draft.subject = format!("{subject} {tag}");
    draft.body = format!("Timing {tag}{}", draft.body);
    let id = draft.id.clone();
    let start = Instant::now();
    let ms = |at: Instant| at.duration_since(start).as_millis();
    let pending = match core.send(draft, undo) {
        Ok(p) => p,
        Err(e) => {
            let _ = core.discard_draft(id);
            return Err(e.to_string());
        }
    };
    println!(
        "{:>6} ms  send call returned (copy and submission; it leaves at {})",
        ms(Instant::now()),
        pending.send_at
    );
    let mailboxes = core.mailboxes().map_err(|e| e.to_string())?;
    let role = |r: &str| mailboxes.iter().find(|m| m.role.as_deref() == Some(r)).map(|m| m.id.clone());
    let (sent, inbox) = (role("sent"), role("inbox"));
    let deadline = start + Duration::from_secs(u64::from(undo) + 90);
    let (mut let_go, mut in_sent, mut in_inbox) = (None, None, if own { None } else { Some(0) });
    while Instant::now() < deadline && (let_go.is_none() || in_sent.is_none() || in_inbox.is_none()) {
        thread::sleep(Duration::from_millis(250));
        if let_go.is_none() && !core.pending_sends().map_err(|e| e.to_string())?.iter().any(|p| p.draft_id == id) {
            let_go = Some(ms(Instant::now()));
            println!("{:>6} ms  the core let the row go (sent)", let_go.unwrap_or_default());
        }
        let found = |folder: &Option<String>| -> bool {
            core.search(tag.clone(), folder.clone(), 5)
                .map(|r| !r.from_cache && !r.messages.is_empty())
                .unwrap_or(false)
        };
        if in_sent.is_none() && found(&sent) {
            in_sent = Some(ms(Instant::now()));
            println!("{:>6} ms  the copy is in Sent", in_sent.unwrap_or_default());
        }
        if in_inbox.is_none() && found(&inbox) {
            in_inbox = Some(ms(Instant::now()));
            println!("{:>6} ms  it arrived in the Inbox", in_inbox.unwrap_or_default());
        }
    }
    if let_go.is_none() || in_sent.is_none() || in_inbox.is_none() {
        return Err(format!("not finished after {} s", deadline.duration_since(start).as_secs()));
    }
    Ok(())
}

fn sign_out(core: &Core) -> Result<(), String> {
    let was_signed_in = core.account().is_some();
    core.sign_out().map_err(|e| e.to_string())?;
    println!("{}", if was_signed_in { "Signed out. The cache is wiped." } else { "Was not signed in." });
    Ok(())
}

/// Prints what the live connection reports. Callbacks must return quickly: println does.
struct Printer;

impl Listener for Printer {
    fn calendar_changed(&self) {}
    fn notices(&self, notices: Vec<kweb_core::model::Notice>) -> bool {
        for n in &notices {
            println!("notice: {}", describe_notice(n));
        }
        true
    }
    fn status(&self, status: ConnectionStatus) {
        println!("status: {}", describe_status(&status));
    }

    fn notifications(&self, plan: Plan) {
        for n in &plan.post {
            let quiet = if n.silent { " (silent)" } else { "" };
            println!("+ {}: {}{quiet}  [{}]", n.from, n.subject, n.message_id);
        }
        for c in &plan.cancel {
            println!("- {}", c.message_id);
        }
    }

    fn cache_changed(&self) {
        println!("cache changed");
    }

    fn reminder(&self, reminder: Reminder) {
        let kind = if reminder.is_task { "task" } else { "event" };
        let title = if reminder.title.is_empty() { "(no details)" } else { &reminder.title };
        let when = reminder.local_start.as_deref().unwrap_or("time unknown");
        println!("reminder: {kind} \"{title}\" at {when} [{}]", reminder.event_id);
    }
}

fn describe_status(status: &ConnectionStatus) -> String {
    match status {
        ConnectionStatus::SignedOut => "signed out".into(),
        ConnectionStatus::Connecting => "connecting".into(),
        ConnectionStatus::Live { last_event_at } => format!("live (last event {} UTC)", timefmt::utc(*last_event_at)),
        ConnectionStatus::Offline { reason } => format!("offline: {reason}"),
        ConnectionStatus::SignInNeeded => "sign-in needed: run kweb sign-in <server-url>".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(from_name: &str, unread: bool) -> MessageHeader {
        MessageHeader {
            id: "e7".into(),
            thread_id: "t7".into(),
            mailbox_ids: vec!["mb1".into()],
            from_name: from_name.into(),
            from_email: "a@example.test".into(),
            to: Vec::new(),
            subject: "Hello".into(),
            preview: String::new(),
            received_at: 0,
            is_unread: unread,
            is_flagged: false,
            has_attachment: false,
            size: 1,
            is_answered: false,
            is_forwarded: false,
        }
    }

    #[test]
    fn a_line_shows_marker_time_sender_and_subject() {
        let line = message_line(&header("Ann", true));
        assert_eq!(line, "* 1970-01-01 00:00  Ann  Hello  [e7]");
        assert!(message_line(&header("Ann", false)).starts_with("  1970"));
    }

    fn occurrence() -> Occurrence {
        Occurrence {
            event_id: "ev1".into(),
            recurrence_id: None,
            calendar_id: "cal1".into(),
            title: "Standup".into(),
            location: String::new(),
            starts_at: 1_767_427_200, // 2026-01-03 08:00 UTC
            ends_at: 1_767_429_000,
            all_day: false,
            is_task: false,
            is_done: false,
            is_recurring: false,
            my_status: None,
        }
    }

    #[test]
    fn an_agenda_line_shows_the_time_range_in_the_zone() {
        let o = occurrence();
        assert_eq!(agenda_line(&o, chrono_tz::Tz::UTC), "08:00-08:30  Standup  [ev1]");
        assert_eq!(agenda_line(&o, chrono_tz::Tz::Europe__Berlin), "09:00-09:30  Standup  [ev1]");
    }

    #[test]
    fn an_agenda_line_for_special_entries() {
        let zone = chrono_tz::Tz::UTC;
        let all_day = Occurrence { all_day: true, ..occurrence() };
        assert_eq!(agenda_line(&all_day, zone), "all day  Standup  [ev1]");
        let task = Occurrence { is_task: true, ends_at: 1_767_427_200, location: "Desk".into(), ..occurrence() };
        assert_eq!(agenda_line(&task, zone), "08:00 due  [ ] Standup  @ Desk  [ev1]");
        let done = Occurrence { is_done: true, ..task };
        assert!(agenda_line(&done, zone).contains("[x] Standup"));
        let point = Occurrence { ends_at: 1_767_427_200, ..occurrence() };
        assert_eq!(agenda_line(&point, zone), "08:00  Standup  [ev1]");
        let nth = Occurrence { recurrence_id: Some("2026-01-03T08:00:00".into()), ..occurrence() };
        assert!(agenda_line(&nth, zone).ends_with("[ev1#2026-01-03T08:00:00]"));
    }

    #[test]
    fn an_agenda_line_cannot_carry_control_characters() {
        let o = Occurrence { title: "a\u{1b}[31mb\nc".into(), ..occurrence() };
        assert!(!agenda_line(&o, chrono_tz::Tz::UTC).contains(['\u{1b}', '\n']));
    }

    #[test]
    fn a_calendar_line_shows_its_flags() {
        let c = Calendar {
            id: "cal1".into(),
            name: "Personal".into(),
            color: Some("#3a7bd5".into()),
            is_default: true,
            is_visible: true,
            may_write: true,
        };
        assert_eq!(calendar_line(&c), "Personal  default  shown  writable  #3a7bd5  [cal1]");
        let other = Calendar { is_default: false, is_visible: false, may_write: false, color: None, ..c };
        assert_eq!(calendar_line(&other), "Personal  -  hidden  read-only  -  [cal1]");
    }

    fn body() -> MessageBody {
        MessageBody {
            message_id: "e7".into(),
            blob_id: "b".into(),
            to: vec![Address { name: "Bo".into(), email: "bo@example.test".into() }],
            cc: vec![Address { name: String::new(), email: "cy@example.test".into() }],
            bcc: Vec::new(),
            reply_to: Vec::new(),
            sent_at: Some(0),
            html: None,
            text: Some("Hello\nthere".into()),
            attachments: Vec::new(),
            is_truncated: false,
        }
    }

    fn attachment(name: &str, size: u64, is_inline: bool) -> kweb_core::model::Attachment {
        kweb_core::model::Attachment {
            blob_id: "x".into(),
            name: name.into(),
            mime_type: "application/pdf".into(),
            size,
            content_id: None,
            is_inline,
        }
    }

    #[test]
    fn show_prints_headers_then_the_text() {
        let text = message_text(Some(&header("Ann", true)), &body());
        assert_eq!(
            text,
            "From:    Ann <a@example.test>\nTo:      Bo <bo@example.test>\nCc:      cy@example.test\n\
             Date:    1970-01-01 00:00 UTC\nSubject: Hello\n\nHello\nthere\n"
        );
    }

    #[test]
    fn show_says_when_there_is_only_html_or_nothing() {
        let mut b = body();
        b.text = None;
        b.html = Some("<p>x</p>".into());
        assert!(message_text(None, &b).contains("only an HTML version"));
        b.html = None;
        assert!(message_text(None, &b).contains("no text"));
        // Without the header there is no From or Subject line, and the sent time still shows.
        assert!(!message_text(None, &b).contains("From:") && message_text(None, &b).contains("Date:"));
    }

    #[test]
    fn show_lists_files_but_not_inline_pictures_and_says_when_the_text_is_cut() {
        let mut b = body();
        b.attachments =
            vec![attachment("report.pdf", 1536, false), attachment("", 12, false), attachment("logo.png", 9, true)];
        b.is_truncated = true;
        let text = message_text(None, &b);
        assert!(text.contains("Attachments:\n  report.pdf  1.5 KB  application/pdf\n  (no name)  12 B  "));
        assert!(!text.contains("logo.png"));
        assert!(text.contains("the end is missing"));
    }

    #[test]
    fn terminal_escapes_in_mail_are_not_printed() {
        let mut b = body();
        b.text = Some("a\u{1b}[31mred\tb\r".into());
        let text = message_text(Some(&header("An\u{7}n", true)), &b);
        assert!(!text.contains('\u{1b}') && !text.contains('\u{7}') && !text.contains('\r'));
        assert!(text.contains("a[31mred\tb"));
    }

    #[test]
    fn sizes_are_short() {
        assert_eq!(size_text(0), "0 B");
        assert_eq!(size_text(1023), "1023 B");
        assert_eq!(size_text(1024), "1.0 KB");
        assert_eq!(size_text(5 * 1_048_576), "5.0 MB");
    }

    #[test]
    fn the_address_stands_in_for_a_missing_name() {
        assert!(message_line(&header("", false)).contains("a@example.test"));
    }

    #[test]
    fn identity_lines_show_the_address_and_a_signature_note() {
        let mut i = Identity {
            id: "i1".into(),
            name: "Alice".into(),
            email: "a@example.test".into(),
            signature: String::new(),
            html_signature: String::new(),
        };
        assert_eq!(identity_line(&i), "[i1] Alice <a@example.test>");
        i.signature = "Alice".into();
        i.name.clear();
        assert_eq!(identity_line(&i), "[i1] a@example.test  (has a signature)");
    }

    #[test]
    fn quota_lines_use_bytes_for_octets_and_plain_counts_otherwise() {
        let q = |resource: &str, used, limit| Quota { name: "Q".into(), resource: resource.into(), used, limit };
        assert_eq!(quota_line(&q("octets", 1536, Some(10_240))), "Q: 1.5 KB of 10.0 KB");
        assert_eq!(quota_line(&q("octets", 5, None)), "Q: 5 B (no limit)");
        assert_eq!(quota_line(&q("count", 7, None)), "Q: 7 (no limit)");
        assert_eq!(quota_line(&q("count", 7, Some(100))), "Q: 7 of 100");
    }

    #[test]
    fn contact_lines_leave_out_what_a_contact_does_not_have() {
        let row = |name: &str, email: &str, organization: &str| ContactRow {
            id: "c1".into(),
            name: name.into(),
            email: email.into(),
            organization: organization.into(),
        };
        assert_eq!(contact_line(&row("Ann Lee", "ann@x.test", "Acme")), "Ann Lee  <ann@x.test>  Acme  [c1]");
        assert_eq!(contact_line(&row("Ann Lee", "", "")), "Ann Lee  [c1]");
        // A company is named by its organization: it is not said twice.
        assert_eq!(contact_line(&row("Kweb", "info@kweb.test", "Kweb")), "Kweb  <info@kweb.test>  [c1]");
        assert_eq!(contact_line(&row("A\u{1b}[31mB", "", "")), "A[31mB  [c1]");
    }

    #[test]
    fn the_away_message_is_shown_with_its_dates_subject_and_text() {
        let m = AwayMessage {
            is_enabled: true,
            from: Some(1_796_083_200),
            until: None,
            subject: "Away".into(),
            text: "Back soon.\nAnn".into(),
        };
        assert_eq!(
            away_text(&m),
            "Away message: on (from 2026-12-01 00:00 UTC until -)\n  subject: Away\n\nBack soon.\nAnn"
        );
        let off =
            AwayMessage { is_enabled: false, from: None, until: None, subject: String::new(), text: String::new() };
        assert_eq!(away_text(&off), "Away message: off");
    }

    #[test]
    fn marks_are_shown_as_brackets_and_counted_in_utf16_units() {
        let m = |text: &str, marks: &[(u32, u32)]| Marked {
            text: text.into(),
            marks: marks.iter().map(|(start, end)| kweb_core::model::MarkRange { start: *start, end: *end }).collect(),
        };
        assert_eq!(bracketed(&m("The quarterly invoice", &[(4, 13), (14, 21)])), "The [quarterly] [invoice]");
        // The emoji is two units.
        assert_eq!(bracketed(&m("\u{1f600} fish", &[(3, 7)])), "\u{1f600} [fish]");
        assert_eq!(bracketed(&m("plain", &[])), "plain");
        // A range outside the text, or backwards, is left out; control characters too.
        assert_eq!(bracketed(&m("ab\u{1b}c", &[(9, 12), (1, 1), (0, 1)])), "[a]bc");
        assert_eq!(bracketed(&m("", &[])), "");
    }

    #[test]
    fn what_a_list_offers_is_told_in_plain_words() {
        let info = |one_click, by_mail, web: Option<&str>| Unsubscribe {
            one_click,
            by_mail,
            web_url: web.map(str::to_string),
        };
        let all = unsubscribe_text(&info(true, true, Some("https://lists.example.org/u")));
        assert!(all.contains("One-click request: yes\nBy mail: yes\nWeb page: https://lists.example.org/u\n"));
        assert!(all.ends_with("(nothing of yours goes along)."));
        assert!(unsubscribe_text(&info(false, true, None)).ends_with("from the address the mail came to."));
        assert!(unsubscribe_text(&info(false, false, Some("https://x.org/"))).contains("open the web page"));
    }

    #[test]
    fn urls_that_are_not_http_are_not_opened() {
        assert!(open_browser("file:///etc/passwd").is_err());
    }
}
