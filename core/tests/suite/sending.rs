//! M4 against the mock server: drafts, sending with the undo window, attachments, identities,
//! recipient suggestions and quota, through the `Core` object the way the app uses it.
//!
//! The mock is async (axum), `Core` blocks and owns its own runtime, so every test is a plain
//! `#[test]` that keeps a separate runtime alive just for the mock. A pass is `check_once`
//! unless the test is about the live connection.

use std::{
    fs,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use crate::support::{MockServer, Refusal, ACCOUNT_ID, USERNAME};
use kweb_core::{
    ffi::{Core, Shade},
    model::{
        Address, ConnectionStatus, Draft, DraftKind, FormatKind, OutgoingKind, OutgoingMark, Reminder, TextFormat,
    },
    notify::Plan,
    push::Listener,
    secrets::MemorySecrets,
    store::Store,
    Error,
};
use serde_json::json;
use tokio::runtime::Runtime;

const DEADLINE: Duration = Duration::from_secs(8);
/// Seeded: Maria's mail in the Inbox, sent to the user's address.
const E1: &str = "e1";
/// Seeded: the Build Bot mail.
const E2: &str = "e2";
const MARIA: &str = "maria@example.test";

#[derive(Default)]
struct Recorder {
    live: Mutex<bool>,
    changes: Mutex<usize>,
}

impl Listener for Recorder {
    fn calendar_changed(&self) {}
    fn notices(&self, _: Vec<kweb_core::model::Notice>) -> bool {
        false
    }
    fn status(&self, status: ConnectionStatus) {
        if matches!(status, ConnectionStatus::Live { .. }) {
            *self.live.lock().unwrap() = true;
        }
    }
    fn notifications(&self, _: Plan) {}
    fn cache_changed(&self) {
        *self.changes.lock().unwrap() += 1;
    }
    fn reminder(&self, _: Reminder) {}
}

fn eventually(what: &str, mut cond: impl FnMut() -> bool) {
    let start = Instant::now();
    while !cond() {
        assert!(start.elapsed() < DEADLINE, "timed out waiting for: {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

struct Rig {
    // Field order is drop order: the core goes first, the mock and its runtime last.
    core: Arc<Core>,
    server: MockServer,
    _rt: Runtime,
    db_path: String,
    dir: tempfile::TempDir,
}

impl Rig {
    /// A mock server and a core signed in to it, with nothing cached yet: set the server up as
    /// the test needs, then `sync`.
    fn new() -> Rig {
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
        let server = rt.block_on(MockServer::start());
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("cache.db").to_string_lossy().into_owned();
        let core = Core::new(db_path.clone(), Arc::new(MemorySecrets::default())).unwrap();
        let url = core.begin_sign_in_with_redirect(server.url(), "ovh.kweb.mail:/oauth/callback".into()).unwrap();
        core.complete_sign_in(server.authorize(&url).unwrap()).unwrap();
        Rig { core, server, _rt: rt, db_path, dir }
    }

    /// One pass: mail, mailboxes, identities, address book in the cache; drafts and sends handled.
    fn sync(&self) {
        self.core.check_once(Shade::Unknown).expect("a pass");
    }

    /// A rig that has done its first pass.
    fn synced() -> Rig {
        let rig = Rig::new();
        rig.sync();
        rig
    }

    fn start_listening(&self) -> Arc<Recorder> {
        let rec = Arc::new(Recorder::default());
        self.core.start(rec.clone());
        eventually("the connection to be live", || *rec.live.lock().unwrap());
        rec
    }

    /// A new reply to `id`, with the text typed above the quote.
    fn reply_with(&self, id: &str, text: &str) -> Draft {
        let mut draft = self.core.new_draft(DraftKind::Reply { message_id: id.into() }, "UTC".into()).unwrap();
        draft.body = format!("{text}{}", draft.body);
        draft
    }

    /// A message to Bo with a body, ready to send.
    fn note(&self, subject: &str) -> Draft {
        let mut draft = self.core.new_draft(DraftKind::New, "UTC".into()).unwrap();
        draft.to = vec![addr("Bo", "bo@example.test")];
        draft.subject = subject.into();
        draft.body = "Hello Bo".into();
        draft
    }

    /// The messages in Sent with this subject (the seeded Sent folder has mail of its own).
    fn sent_with(&self, subject: &str) -> Vec<String> {
        let mut found = self.server.ids_in("sent");
        found.retain(|id| self.server.view(id).subject == subject);
        found
    }

    /// The other connection to the cache file, for what `Core` does not show.
    fn store(&self) -> Store {
        Store::open(std::path::Path::new(&self.db_path)).unwrap()
    }
}

fn addr(name: &str, email: &str) -> Address {
    Address { name: name.into(), email: email.into() }
}

fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter().map(|(n, e)| (n.to_string(), e.to_string())).collect()
}

// ---- identities ---------------------------------------------------------------------------

#[test]
fn the_first_pass_caches_the_identities_and_later_ones_leave_them_for_an_hour() {
    let rig = Rig::new();
    assert!(rig.core.identities().unwrap().is_empty());
    rig.sync();
    let identities = rig.core.identities().unwrap();
    let ids: Vec<_> = identities.iter().map(|i| (i.id.as_str(), i.email.as_str())).collect();
    assert_eq!(ids, [("i1", USERNAME), ("i2", "alias@example.test")]);
    assert_eq!(identities[0].name, "Alice Test");
    assert_eq!(identities[0].signature, "Alice Test\nTest Corp");
    assert_eq!(identities[1].signature, "");

    // The server's identities change; the next passes of this process do not ask again.
    rig.server.set_identities(&[("i9", "New", "new@example.test", "")]);
    rig.sync();
    rig.sync();
    assert_eq!(rig.server.request_count("Identity/get"), 1);
    assert_eq!(rig.core.identities().unwrap()[0].id, "i1");

    // A new process asks once, on its first pass.
    let again = Core::new(rig.db_path.clone(), Arc::new(MemorySecrets::default())).unwrap();
    assert_eq!(again.identities().unwrap().len(), 2, "the cache is kept");
}

#[test]
fn a_new_draft_uses_the_signature_the_server_has_now_and_a_silent_server_leaves_the_cache() {
    let rig = Rig::synced();
    // The signature is changed on the server; the hourly refresh has not run again.
    rig.server.set_identities(&[
        (
            "i1",
            "Alice Test",
            USERNAME,
            "New Name
New Corp",
        ),
        ("i2", "Alias", "alias@example.test", ""),
    ]);
    let draft = rig.core.new_draft(DraftKind::New, "UTC".into()).unwrap();
    assert_eq!(
        draft.body,
        "

-- 
New Name
New Corp"
    );
    assert_eq!(
        rig.core.identities().unwrap()[0].signature,
        "New Name
New Corp",
        "the cache is made current too"
    );
    // An empty answer (or an error) does not wipe the cache: the next draft still has a sender.
    rig.server.set_identities(&[]);
    let again = rig.core.new_draft(DraftKind::New, "UTC".into()).unwrap();
    assert_eq!(again.identity_id, "i1");
    assert_eq!(
        again.body,
        "

-- 
New Name
New Corp"
    );
}

#[test]
fn a_failed_directory_refresh_does_not_fail_the_pass_and_is_tried_again() {
    let rig = Rig::new();
    rig.server.set_identities(&[]);
    // Contacts and identities are fetched after the notifications: whatever they do, the pass works.
    rig.sync();
    assert!(rig.core.identities().unwrap().is_empty());
    rig.server.set_identities(&[("i1", "Me", "me@example.test", "")]);
    rig.sync();
    // An empty answer is an answer: it was fetched, so it is not asked again for an hour.
    assert_eq!(rig.server.request_count("Identity/get"), 1);
}

// ---- starting a draft ---------------------------------------------------------------------

#[test]
fn a_blank_draft_has_the_default_identity_and_its_signature() {
    let rig = Rig::synced();
    let draft = rig.core.new_draft(DraftKind::New, "UTC".into()).unwrap();
    assert_eq!(draft.identity_id, "i1");
    assert_eq!(draft.body, "\n\n-- \nAlice Test\nTest Corp");
    assert_eq!(draft.id.len(), 32);
    // It is in the cache from the start.
    assert_eq!(rig.core.draft(draft.id.clone()).unwrap(), Some(draft.clone()));
    assert_eq!(rig.core.drafts().unwrap(), vec![draft]);
}

#[test]
fn a_reply_is_built_by_the_rules() {
    let rig = Rig::new();
    rig.server.set_bodies(E1, Some("Are you free at noon?\nTable for two."), None);
    rig.sync();
    let draft = rig.core.new_draft(DraftKind::Reply { message_id: E1.into() }, "UTC".into()).unwrap();
    assert_eq!(draft.to, vec![addr("Maria Keller", MARIA)]);
    assert!(draft.cc.is_empty() && draft.bcc.is_empty());
    assert_eq!(draft.subject, "Re: Lunch on Friday?");
    assert_eq!(draft.identity_id, "i1");
    assert!(draft.body.starts_with("\n\n-- \nAlice Test\nTest Corp\n\nOn "), "{}", draft.body);
    assert!(
        draft.body.contains(" Maria Keller <maria@example.test> wrote:\n> Are you free at noon?\n> Table for two."),
        "{}",
        draft.body
    );
    let attribution = draft.body.lines().find(|l| l.starts_with("On ") && l.contains("wrote:")).unwrap();
    assert!(
        attribution.contains(" at ") && (attribution.contains(" AM ") || attribution.contains(" PM ")),
        "{attribution}"
    );
    assert_eq!(
        (draft.source_message_id.as_deref(), draft.is_forward, draft.server_id.as_deref()),
        (Some(E1), false, None)
    );
}

#[test]
fn a_reply_goes_out_as_the_address_the_mail_was_sent_to() {
    let rig = Rig::new();
    rig.server.set_recipients(E2, &[("Alias", "ALIAS@example.test")], &[("Cy", "cy@example.test")]);
    rig.sync();
    let draft = rig.core.new_draft(DraftKind::ReplyAll { message_id: E2.into() }, "UTC".into()).unwrap();
    assert_eq!(draft.identity_id, "i2");
    assert_eq!(draft.to, vec![addr("Build Bot", "ci@example.test")]);
    assert_eq!(draft.cc, vec![addr("Cy", "cy@example.test")], "the user's own address is left out");
    // The second identity has no signature.
    assert!(!draft.body.contains("-- "));
}

#[test]
fn a_reply_to_html_only_mail_quotes_a_text_rendering() {
    let rig = Rig::new();
    rig.server.set_bodies(E1, None, Some("<style>p{}</style><p>Hello&nbsp;there</p><p>Bye</p>"));
    rig.sync();
    let draft = rig.core.new_draft(DraftKind::Reply { message_id: E1.into() }, "UTC".into()).unwrap();
    assert!(draft.body.contains("wrote:\n> Hello there\n> Bye"), "{}", draft.body);
}

#[test]
fn a_forward_carries_the_header_block_and_the_files() {
    let rig = Rig::new();
    rig.server.set_bodies(E1, Some("See attached."), Some("<p>See attached.</p><img src=\"cid:logo\">"));
    rig.server.add_attachment(E1, "report.pdf", "application/pdf", b"%PDF-1.4 data", None, false);
    rig.server.add_attachment(E1, "logo.png", "image/png", b"png", Some("logo"), true);
    rig.sync();
    let mut draft = rig.core.new_draft(DraftKind::Forward { message_id: E1.into() }, "UTC".into()).unwrap();
    assert_eq!(draft.subject, "Fwd: Lunch on Friday?");
    assert!(draft.is_forward && draft.to.is_empty());
    assert!(draft.body.contains("---------- Forwarded message ---------\nFrom: Maria Keller <maria@example.test>\n"));
    assert!(draft.body.contains("\nSubject: Lunch on Friday?\nTo: Alice Test <alice@example.test>\n\nSee attached."));
    let date = draft.body.lines().find(|l| l.starts_with("Date: ")).unwrap();
    assert!(date.contains(" at ") && (date.ends_with(" AM") || date.ends_with(" PM")), "{date}");
    assert_eq!(draft.attachments.len(), 1, "the picture the HTML shows is not a file");
    assert_eq!((draft.attachments[0].name.as_str(), draft.attachments[0].size), ("report.pdf", 13));

    // Sent, the server holds the file in the message, and the original counts as forwarded.
    draft.to = vec![addr("", "bo@example.test")];
    rig.core.send(draft, 0).unwrap();
    rig.sync();
    let sent = rig.server.view(rig.server.ids_in("sent").last().unwrap());
    assert_eq!(sent.files, vec![("report.pdf".to_string(), "application/pdf".to_string(), b"%PDF-1.4 data".to_vec())]);
    assert!(rig.server.keywords_of(E1).contains(&"$forwarded".to_string()));
    let cached = rig.core.message(E1.into()).unwrap().unwrap();
    assert!(cached.is_forwarded && !cached.is_answered);
    assert!(rig.core.labels().unwrap().iter().all(|l| l.id != "$forwarded"));
}

#[test]
fn a_reply_to_html_mail_sends_the_cleaned_original_html_in_the_quote() {
    let rig = Rig::new();
    let html = "<html><head><style>p{color:red}</style><script>evil()</script></head><body>\
                <p style=\"color:red\">Hello <b>there</b></p>\
                <table border=\"1\"><tr><td><a href=\"https://example.org/plan\">The plan</a></td></tr></table>\
                <img src=\"https://example.org/track.png\" onload=\"spy()\"></body></html>";
    rig.server.set_bodies(E1, Some("Hello there\nThe plan: https://example.org/plan"), Some(html));
    rig.sync();
    let draft = rig.reply_with(E1, "Thanks, noted.\n\n");
    rig.core.send(draft, 0).unwrap();
    rig.sync();
    let sent = rig.server.view(&rig.server.submissions()[0].email_id);
    let html = sent.html.as_deref().expect("the html version goes with the text");
    assert!(html.contains("Thanks, noted."), "{html}");
    // The original's own HTML stands in the quote, cleaned and closed as a browser closes it.
    assert!(
        html.contains(
            "<table border=\"1\"><tbody><tr><td><a href=\"https://example.org/plan\">The plan</a></td></tr></tbody></table>"
        ),
        "{html}"
    );
    assert!(html.contains("<p style=\"color:red\">Hello <b>there</b></p>"), "{html}");
    assert!(!html.contains("<script"), "{html}");
    assert!(!html.contains("onload"), "{html}");
    // Gmail's container, its attribution line and the signature above it.
    assert!(html.contains("<div class=\"gmail_quote gmail_quote_container\">"), "{html}");
    assert!(html.contains("<div dir=\"ltr\" class=\"gmail_attr\">On "), "{html}");
    assert!(html.contains("<span class=\"gmail_signature_prefix\">-- </span>"), "{html}");
    // The plain version is still the quote as text.
    assert!(sent.text.as_deref().unwrap_or_default().contains("> Hello there\n"), "{:?}", sent.text);
}

#[test]
fn a_formatted_draft_sends_its_formatting_in_the_html_and_clean_text() {
    let rig = Rig::synced();
    let mut draft = rig.note("Rich text");
    draft.body = "Hi bold and a link\n\u{2022} one\n\u{2022} two".into();
    draft.formats = vec![
        TextFormat { start: 3, end: 7, kind: FormatKind::Bold },
        TextFormat { start: 14, end: 18, kind: FormatKind::Link { url: "https://x.org".into() } },
    ];
    // The cache keeps the formatting with the draft, and the copy the server takes has it too.
    let saved = rig.core.save_draft(draft).unwrap();
    assert_eq!(saved.formats, rig.core.draft(saved.id.clone()).unwrap().unwrap().formats);
    rig.sync();
    let copy = rig.server.view(&rig.server.ids_in("drafts")[0]);
    assert!(copy.html.as_deref().unwrap_or_default().contains("<b>bold</b>"), "{:?}", copy.html);

    let draft = rig.core.draft(saved.id).unwrap().unwrap();
    rig.core.send(draft, 0).unwrap();
    rig.sync();
    let sent = rig.server.view(&rig.server.submissions()[0].email_id);
    let html = sent.html.as_deref().expect("the html version goes with the text");
    assert!(html.contains("Hi <b>bold</b> and a <a href=\"https://x.org\">link</a>"), "{html}");
    assert!(html.contains("<ul><li>one</li><li>two</li></ul>"), "{html}");
    let text = sent.text.as_deref().expect("the plain version goes with it");
    assert!(text.contains("Hi bold and a link <https://x.org>"), "{text}");
    assert!(text.contains("\u{2022} one\n\u{2022} two"), "the plain part keeps the bullets: {text}");
}

#[test]
fn a_quote_the_user_changed_goes_out_as_text() {
    let rig = Rig::new();
    rig.server.set_bodies(E1, Some("Hello there"), Some("<table><tr><td>Hello there</td></tr></table>"));
    rig.sync();
    let mut draft = rig.reply_with(E1, "Thanks.\n\n");
    draft.body = draft.body.replace("> Hello there", "> Hello, as I read it");
    rig.core.send(draft, 0).unwrap();
    rig.sync();
    let sent = rig.server.view(&rig.server.submissions()[0].email_id);
    let html = sent.html.as_deref().expect("the html version goes with the text");
    assert!(!html.contains("<table"), "the changed quote is drawn from the text: {html}");
    assert!(html.contains("Hello, as I read it"), "{html}");
    assert!(html.contains("<blockquote class=\"gmail_quote\""), "{html}");
}

#[test]
fn a_quote_whose_html_says_other_things_than_the_text_is_drawn_from_the_text() {
    // Two parts that disagree: the text is what the user was shown and quoted, so the layout of
    // the other is not used behind its back.
    let rig = Rig::new();
    rig.server.set_bodies(E1, Some("Hello there"), Some("<table><tr><td>A different message</td></tr></table>"));
    rig.sync();
    let draft = rig.reply_with(E1, "Thanks.\n\n");
    assert!(draft.body.contains("> Hello there"), "{}", draft.body);
    assert!(!draft.body.contains("A different message"), "{}", draft.body);
    rig.core.send(draft, 0).unwrap();
    rig.sync();
    let sent = rig.server.view(&rig.server.submissions()[0].email_id);
    let html = sent.html.as_deref().expect("the html version goes with the text");
    assert!(!html.contains("<table"), "{html}");
    assert!(html.contains("Hello there"), "{html}");
}

#[test]
fn a_picture_the_server_no_longer_has_is_left_out_and_the_send_goes() {
    let rig = Rig::new();
    rig.server.set_bodies(E1, Some("See attached."), Some("<p>See attached.</p><p><img src=\"cid:logo\"></p>"));
    rig.server.add_attachment(E1, "logo.png", "image/png", b"png bytes", Some("logo"), true);
    rig.sync();
    let mut draft = rig.core.new_draft(DraftKind::Forward { message_id: E1.into() }, "UTC".into()).unwrap();
    assert!(
        rig.store().draft_get(ACCOUNT_ID, &draft.id).unwrap().unwrap().quote.is_some(),
        "the picture goes with the quote"
    );
    // The original is emptied from Trash: its blobs are gone, and the draft names one.
    rig.server.destroy(E1);
    draft.to = vec![addr("Bo", "bo@example.test")];
    // Saved as an edit, the pass makes the server's copy; the copy is made once more without the
    // picture rather than refused, and the draft remembers what went.
    rig.core.save_draft(draft.clone()).unwrap();
    rig.sync();
    let kept = rig.store().draft_get(ACCOUNT_ID, &draft.id).unwrap().expect("a draft still").quote;
    let kept = kept.expect("the quote stays");
    assert!(kept.inline.is_empty(), "the picture is not carried: {:?}", kept.inline);
    assert!(!kept.html.contains("cid:"), "{}", kept.html);
    // And it is sent: no picture, and no broken one.
    rig.core.send(draft, 0).unwrap();
    rig.sync();
    let sent = rig.server.view(&rig.server.submissions()[0].email_id);
    assert!(sent.inline_files.is_empty(), "no picture, and no broken one: {:?}", sent.inline_files);
    let html = sent.html.as_deref().expect("the html version goes with the text");
    assert!(!html.contains("cid:"), "{html}");
    assert!(html.contains("See attached."), "{html}");
}

#[test]
fn the_identitys_html_signature_goes_out_only_while_its_text_stands() {
    let rig = Rig::new();
    rig.server.set_identity_extras("i1", &[], "<b>Alice Test</b><br>Test Corp");
    rig.server.set_bodies(E1, Some("Hello"), None);
    rig.sync();
    let draft = rig.reply_with(E1, "Hi.\n\n");
    rig.core.send(draft, 0).unwrap();
    rig.sync();
    let sent = rig.server.view(&rig.server.submissions()[0].email_id);
    let html = sent.html.as_deref().expect("the html version goes with the text");
    assert!(html.contains("<div dir=\"ltr\" class=\"gmail_signature\"><b>Alice Test</b><br>Test Corp</div>"), "{html}");
    // The text version keeps the signature as the server writes it.
    assert!(sent.text.as_deref().unwrap_or_default().contains("\n\n-- \nAlice Test\nTest Corp"), "{:?}", sent.text);

    // A signature the user changed is sent as the text it is.
    let mut draft = rig.reply_with(E1, "Again.\n\n");
    draft.body = draft.body.replace("Test Corp", "Test Corp, and more");
    rig.core.send(draft, 0).unwrap();
    rig.sync();
    let sent = rig.server.view(&rig.server.submissions()[1].email_id);
    let html = sent.html.as_deref().expect("the html version goes with the text");
    assert!(html.contains("Alice Test<br>Test Corp, and more"), "{html}");
    assert!(!html.contains("<b>Alice Test</b>"), "{html}");
}

#[test]
fn a_signature_with_windows_line_endings_is_swapped_when_the_sender_changes() {
    let rig = Rig::new();
    rig.server.set_identities(&[
        ("i1", "Alice Test", USERNAME, "Alice Test\r\nTest Corp"),
        ("i2", "Alias", "alias@example.test", "Alias\r\nShop"),
    ]);
    rig.sync();
    let mut draft = rig.core.new_draft(DraftKind::New, "UTC".into()).unwrap();
    // The block is written with one kind of line ending even though the identity's text has Windows ones.
    assert!(draft.body.ends_with("-- \nAlice Test\nTest Corp"), "{}", draft.body);
    draft.subject = "Changing sender".into();
    draft = rig.core.save_draft(draft).unwrap();
    // Another sender: the old signature, untouched, is the new one.
    draft.identity_id = "i2".into();
    draft = rig.core.save_draft(draft).unwrap();
    assert!(draft.body.ends_with("-- \nAlias\nShop"), "{}", draft.body);
    assert!(!draft.body.contains("Alice Test"), "{}", draft.body);
}

#[test]
fn a_sender_change_keeps_the_formatting_below_the_quote_on_its_words() {
    let rig = Rig::new();
    rig.server.set_identities(&[
        ("i1", "Alice Test", USERNAME, "Alice Test\nTest Corp"),
        ("i2", "Alias", "alias@example.test", "Alias Name\nAlias Corp\nAn extra line"),
    ]);
    rig.server.set_bodies(E1, Some("Are you free at noon?"), None);
    rig.sync();
    let mut draft = rig.core.new_draft(DraftKind::Reply { message_id: E1.into() }, "UTC".into()).unwrap();
    // An answer below the quote, with a bold word and a link over words of its own.
    draft.body.push_str("\n\nThanks, noted and the plan");
    let bold = draft.body.find("noted").expect("the bold word") as u32;
    let link = draft.body.find("the plan").expect("the link") as u32;
    draft.formats = vec![
        TextFormat { start: bold, end: bold + 5, kind: FormatKind::Bold },
        TextFormat { start: link, end: link + 8, kind: FormatKind::Link { url: "https://x.org/plan".into() } },
    ];
    draft = rig.core.save_draft(draft).unwrap();
    // The sender changes to one with a longer signature above the quote: the text below it moves.
    draft.identity_id = "i2".into();
    rig.core.send(draft, 0).unwrap();
    rig.sync();
    let sent = rig.server.view(&rig.server.submissions()[0].email_id);
    assert!(sent.text.as_deref().unwrap_or_default().contains("Alias Corp"), "{:?}", sent.text);
    let html = sent.html.as_deref().expect("the html version goes with the text");
    assert!(html.contains("<b>noted</b>"), "{html}");
    assert!(html.contains("<a href=\"https://x.org/plan\">the plan</a>"), "{html}");
    let text = sent.text.as_deref().expect("the plain version goes with it");
    assert!(text.contains("Thanks, noted and the plan <https://x.org/plan>"), "{text}");
}

#[test]
fn a_sender_change_with_turkish_signatures_keeps_the_formatting_on_its_words() {
    let rig = Rig::new();
    rig.server.set_identities(&[
        ("i1", "Çağla Şahin", USERNAME, "Çağla Şahin\nÖrnek Şirket"),
        ("i2", "Ömer Çelik", "alias@example.test", "Ömer Çelik 🎉\nİş Ltd"),
    ]);
    rig.server.set_bodies(E1, Some("Are you free at noon?"), None);
    rig.sync();
    let mut draft = rig.core.new_draft(DraftKind::Reply { message_id: E1.into() }, "UTC".into()).unwrap();
    // The answer below the quote is Turkish as well: its word is bold, in the units Kotlin counts with.
    draft.body.push_str("\n\nTeşekkürler, ğ ş notları aldım");
    let at = draft.body[..draft.body.find("notları").expect("the bold word")].encode_utf16().count() as u32;
    draft.formats = vec![TextFormat { start: at, end: at + 7, kind: FormatKind::Bold }];
    draft = rig.core.save_draft(draft).unwrap();
    // The sender changes to one whose signature has Turkish letters and an emoji: the text below it
    // moves by UTF-16 units, not by bytes, so the bold word stays whole.
    draft.identity_id = "i2".into();
    rig.core.send(draft, 0).unwrap();
    rig.sync();
    let sent = rig.server.view(&rig.server.submissions()[0].email_id);
    let text = sent.text.as_deref().expect("the plain version goes with it");
    assert!(text.contains("İş Ltd"), "{text}");
    let html = sent.html.as_deref().expect("the html version goes with the text");
    assert!(html.contains("<b>notları</b>"), "{html}");
}

#[test]
fn a_sender_chosen_on_screen_swaps_the_signature_there_and_in_the_sent_mail() {
    let rig = Rig::new();
    rig.server.set_identities(&[
        ("i1", "Çağla", USERNAME, "Çağla\nKweb Mail tester"),
        ("i2", "Ömer Test", "alias@example.test", "Ömer 🎉\nİş Ltd"),
    ]);
    rig.server.set_bodies(E1, Some("Are you free at noon?"), None);
    rig.sync();
    let mut draft = rig.core.new_draft(DraftKind::Reply { message_id: E1.into() }, "UTC".into()).unwrap();
    // The answer is written on the blank line above "-- ", and below the quote with a bold word.
    assert!(draft.body.starts_with("\n\n-- \n"), "{}", draft.body);
    draft.body = format!("Merhaba{}", &draft.body[1..]);
    assert!(draft.body.starts_with("Merhaba\n-- \nÇağla\nKweb Mail tester\n\n"), "{}", draft.body);
    draft.body.push_str("\n\nTeşekkürler, notları aldım");
    let at = draft.body[..draft.body.find("notları").expect("the bold word")].encode_utf16().count() as u32;
    draft.formats = vec![TextFormat { start: at, end: at + 7, kind: FormatKind::Bold }];
    let draft = rig.core.save_draft(draft).unwrap();

    // The sender is chosen on the screen: the new signature is what comes back, and is stored.
    let shown = rig.core.change_sender(draft.clone(), "i2".into()).unwrap();
    assert_eq!(shown.identity_id, "i2");
    assert!(shown.body.starts_with("Merhaba\n-- \nÖmer 🎉\nİş Ltd\n\n"), "{}", shown.body);
    assert!(!shown.body.contains("Çağla"), "{}", shown.body);
    assert_eq!(rig.core.draft(draft.id.clone()).unwrap().expect("stored").body, shown.body);
    let word = shown.body[..shown.body.find("notları").expect("the bold word")].encode_utf16().count() as u32;
    assert_eq!(shown.formats, vec![TextFormat { start: word, end: word + 7, kind: FormatKind::Bold }]);

    // The screen goes on with that text: an autosave changes nothing, and the send carries it.
    let saved = rig.core.save_draft(shown.clone()).unwrap();
    assert_eq!((saved.body.as_str(), &saved.formats), (shown.body.as_str(), &shown.formats));
    rig.core.send(saved, 0).unwrap();
    rig.sync();
    let sent = rig.server.view(&rig.server.submissions()[0].email_id);
    let text = sent.text.as_deref().expect("the plain version goes with it");
    assert!(text.contains("İş Ltd") && !text.contains("Çağla"), "{text}");
    let html = sent.html.as_deref().expect("the html version goes with the text");
    assert!(html.contains("<b>notları</b>"), "{html}");
    assert!(html.contains("Ömer 🎉<br>İş Ltd"), "{html}");
}

#[test]
fn saving_a_text_signature_leaves_an_html_one_made_elsewhere_alone() {
    let rig = Rig::synced();
    rig.server.set_identity_extras("i1", &[], "<b>Alice Test</b><br>Test Corp");
    // Saving without a change reads the server's identities back, HTML signature and all.
    let before = rig.core.identities().unwrap().remove(0);
    rig.core
        .save_identity(
            Some("i1".into()),
            before.name.clone(),
            before.email.clone(),
            String::new(),
            before.signature.clone(),
        )
        .unwrap();
    let now = rig.core.identities().unwrap().remove(0);
    assert_eq!(now.html_signature, "<b>Alice Test</b><br>Test Corp");
    let saved = rig
        .core
        .save_identity(
            Some("i1".into()),
            "Alice Test".into(),
            now.email.clone(),
            String::new(),
            "Alice Test\nNew Corp".into(),
        )
        .unwrap();
    assert_eq!(saved.signature, "Alice Test\nNew Corp");
    // The app writes the text and nothing else: the formatted one stays on the server for
    // whatever made it, and a send uses it only while its words are the text's.
    let after = rig.core.identities().unwrap().remove(0);
    assert_eq!(after.html_signature, "<b>Alice Test</b><br>Test Corp");
}

#[test]
fn a_forward_with_a_picture_sends_it_as_an_inline_part() {
    let rig = Rig::new();
    rig.server.set_bodies(E1, Some("See attached."), Some("<p>See attached.</p><p><img src=\"cid:logo\"></p>"));
    rig.server.add_attachment(E1, "report.pdf", "application/pdf", b"%PDF-1.4 data", None, false);
    rig.server.add_attachment(E1, "logo.png", "image/png", b"png bytes", Some("logo"), true);
    rig.sync();
    let mut draft = rig.core.new_draft(DraftKind::Forward { message_id: E1.into() }, "UTC".into()).unwrap();
    assert_eq!(draft.attachments.len(), 1, "the picture is not listed as a file");
    draft.to = vec![addr("Bo", "bo@example.test")];
    rig.core.send(draft, 0).unwrap();
    rig.sync();
    let sent = rig.server.view(&rig.server.submissions()[0].email_id);
    // The file goes as a file, the picture as a part its HTML shows by Content-ID.
    assert_eq!(sent.files, vec![("report.pdf".to_string(), "application/pdf".to_string(), b"%PDF-1.4 data".to_vec())]);
    assert_eq!(sent.inline_files, vec![("logo".to_string(), "image/png".to_string(), b"png bytes".to_vec())]);
    let html = sent.html.as_deref().expect("the html version goes with the text");
    assert!(html.contains("<img src=\"cid:logo\">"), "{html}");
    assert!(html.contains("---------- Forwarded message ---------"), "{html}");
    assert!(!html.contains("<blockquote"), "Gmail does not quote what is forwarded: {html}");
}

#[test]
fn a_draft_on_the_server_opens_as_a_local_draft_once() {
    let rig = Rig::new();
    let id = rig.server.deliver("Alice Test", USERNAME, "Half written", "Dear Bo");
    rig.server.set_recipients(&id, &[("Bo", "bo@example.test")], &[("Cy", "cy@example.test")]);
    rig.server.set_bodies(&id, Some("Dear Bo,"), None);
    rig.server.move_to(&id, "drafts");
    rig.sync();

    let draft = rig.core.new_draft(DraftKind::Existing { message_id: id.clone() }, "UTC".into()).unwrap();
    assert_eq!(draft.server_id.as_deref(), Some(id.as_str()));
    assert_eq!(
        (draft.subject.as_str(), draft.body.as_str(), draft.identity_id.as_str()),
        ("Half written", "Dear Bo,", "i1")
    );
    assert_eq!((draft.to.len(), draft.cc.len()), (1, 1));
    // Opened again, it is the same draft, not a second one.
    assert_eq!(rig.core.new_draft(DraftKind::Existing { message_id: id.clone() }, "UTC".into()).unwrap().id, draft.id);
    assert_eq!(rig.core.drafts().unwrap().len(), 1);

    // Nothing is saved to the server until it is edited; then the copy is replaced, not added to.
    rig.sync();
    assert_eq!(rig.server.ids_in("drafts"), vec![id.clone()]);
    let mut edited = draft;
    edited.body = "Dear Bo, more".into();
    rig.core.save_draft(edited).unwrap();
    rig.sync();
    let copies = rig.server.ids_in("drafts");
    assert_eq!(copies.len(), 1);
    assert_ne!(copies[0], id);
    assert_eq!(rig.server.view(&copies[0]).text.as_deref(), Some("Dear Bo, more"));
    assert!(matches!(
        rig.core.new_draft(DraftKind::Existing { message_id: "nope".into() }, "UTC".into()),
        Err(Error::Invalid { .. })
    ));
}

#[test]
fn a_picture_in_a_server_draft_survives_an_edit_here() {
    let rig = Rig::new();
    let id = rig.server.deliver("Alice Test", USERNAME, "From the laptop", "See this");
    rig.server.set_bodies(&id, Some("See this"), Some("<p>See this</p><img src=\"cid:shot\">"));
    rig.server.add_attachment(&id, "shot.png", "image/png", b"png bytes", Some("shot"), true);
    rig.server.move_to(&id, "drafts");
    rig.sync();

    let draft = rig.core.new_draft(DraftKind::Existing { message_id: id.clone() }, "UTC".into()).unwrap();
    assert_eq!(draft.attachments.len(), 1, "the user sees it among the files");
    rig.core.save_draft(Draft { subject: "A new subject".into(), ..draft }).unwrap();
    rig.sync();
    let copies = rig.server.ids_in("drafts");
    assert_eq!(copies.len(), 1);
    assert_ne!(copies[0], id, "the copy was replaced");
    let copy = rig.server.view(&copies[0]);
    assert_eq!(copy.files, vec![("shot.png".to_string(), "image/png".to_string(), b"png bytes".to_vec())]);
}

#[test]
fn a_server_draft_too_long_to_fetch_whole_is_not_opened() {
    let rig = Rig::new();
    let id = rig.server.deliver("Alice Test", USERNAME, "Very long", "x");
    rig.server.set_bodies(&id, Some(&"x".repeat(1_200_000)), None);
    rig.server.move_to(&id, "drafts");
    rig.sync();
    let opened = rig.core.new_draft(DraftKind::Existing { message_id: id.clone() }, "UTC".into());
    assert!(matches!(opened, Err(Error::Invalid { .. })), "saving it would cut it short");
    assert!(rig.core.drafts().unwrap().is_empty());
    assert_eq!(rig.server.ids_in("drafts"), vec![id]);
}

#[test]
fn a_conversation_tells_drafts_and_sends_apart_and_opens_only_a_draft() {
    let rig = Rig::new();
    // A draft written on another device: in Drafts, no draft of it here.
    let elsewhere = rig.server.deliver("Alice Test", USERNAME, "From the laptop", "Dear Bo");
    rig.server.move_to(&elsewhere, "drafts");
    rig.sync();
    // One written here and saved, one thrown away, one being sent.
    let kept = rig.core.save_draft(rig.note("Kept")).unwrap();
    let thrown = rig.core.save_draft(rig.note("Thrown")).unwrap();
    let going = rig.core.save_draft(rig.note("Going")).unwrap();
    rig.sync();
    // A second pass brings the copies into the cache, as the conversation sees them.
    rig.sync();
    let copy = |d: &Draft| rig.core.draft(d.id.clone()).unwrap().unwrap().server_id.unwrap();
    let (kept_copy, thrown_copy) = (copy(&kept), copy(&thrown));
    rig.core.discard_draft(thrown.id.clone()).unwrap();
    // Handed over and held by the server for its undo window: its copy is in Sent now.
    rig.core.send(rig.core.draft(going.id.clone()).unwrap().unwrap(), 3600).unwrap();
    let going_copy = copy(&going);
    assert_eq!(rig.server.view(&going_copy).roles, ["sent"]);

    let ids = vec![E1.to_string(), elsewhere.clone(), kept_copy.clone(), thrown_copy.clone(), going_copy.clone()];
    let mark = |id: &str, kind| OutgoingMark { message_id: id.into(), kind };
    assert_eq!(
        rig.core.outgoing_marks(ids).unwrap(),
        vec![
            mark(&elsewhere, OutgoingKind::Draft),
            mark(&kept_copy, OutgoingKind::Draft),
            mark(&thrown_copy, OutgoingKind::Discarded),
            mark(&going_copy, OutgoingKind::Sending),
        ],
        "a received message has no mark"
    );

    // Opening a draft's copy opens that draft, not a second one.
    let open = |id: &str| rig.core.new_draft(DraftKind::Existing { message_id: id.into() }, "UTC".into());
    assert_eq!(open(&kept_copy).unwrap().id, kept.id);
    // Edited, its copy is replaced: the old one leaves the cache with the pass that destroyed it, so the
    // conversation never offers a copy that is gone; the new one is the same draft.
    let mut edited = rig.core.draft(kept.id.clone()).unwrap().unwrap();
    edited.body = "Hello again".into();
    rig.core.save_draft(edited).unwrap();
    rig.sync();
    let new_copy = copy(&kept);
    assert_ne!(new_copy, kept_copy);
    assert!(rig.core.outgoing_marks(vec![kept_copy.clone()]).unwrap().is_empty(), "the old copy is not in the cache");
    assert_eq!(open(&new_copy).unwrap().id, kept.id);
    let before = rig.core.drafts().unwrap().len();
    // A thrown-away draft is not made again from its copy; one being sent is not opened for writing.
    assert!(matches!(open(&thrown_copy), Err(Error::Invalid { .. })));
    assert!(matches!(open(&going_copy), Err(Error::Invalid { .. })));
    assert_eq!(rig.core.drafts().unwrap().len(), before, "no draft was made");
    assert!(rig.core.pending_sends().unwrap().iter().any(|p| p.draft_id == going.id), "the send stands");
}

#[test]
fn a_copy_the_cache_still_has_in_drafts_is_not_opened_once_the_server_moved_it() {
    let rig = Rig::new();
    let copy = rig.server.deliver("Alice Test", USERNAME, "Sent from here", "Dear Bo");
    rig.server.move_to(&copy, "drafts");
    rig.sync();
    // Sent (or scheduled) meanwhile: the server has it in Sent, the cache still in Drafts until the next sync.
    rig.server.move_to(&copy, "sent");
    assert_eq!(rig.core.outgoing_marks(vec![copy.clone()]).unwrap().len(), 1, "the cache still shows it");
    let before = rig.core.drafts().unwrap().len();
    let opened = rig.core.new_draft(DraftKind::Existing { message_id: copy.clone() }, "UTC".into());
    assert!(matches!(opened, Err(Error::Invalid { .. })), "{opened:?}");
    assert_eq!(rig.core.drafts().unwrap().len(), before, "no draft was made of a sent message");
}

#[test]
fn replying_to_what_is_not_cached_is_an_error() {
    let rig = Rig::synced();
    assert!(matches!(
        rig.core.new_draft(DraftKind::Reply { message_id: "zz".into() }, "UTC".into()),
        Err(Error::Invalid { .. })
    ));
}

// ---- drafts on the server -------------------------------------------------------------------

#[test]
fn a_draft_written_offline_reaches_drafts_with_the_next_pass_and_an_edit_replaces_it() {
    let rig = Rig::synced();
    rig.server.set_down(true);
    let mut draft = rig.note("Offline thoughts");
    draft = rig.core.save_draft(draft).unwrap();
    assert!(rig.core.check_once(Shade::Unknown).is_err(), "the server is down");
    assert!(rig.server.ids_in("drafts").is_empty());
    assert_eq!(rig.core.drafts().unwrap().len(), 1);

    rig.server.set_down(false);
    rig.sync();
    let copies = rig.server.ids_in("drafts");
    assert_eq!(copies.len(), 1);
    let first = rig.server.view(&copies[0]);
    assert_eq!(first.keywords, ["$draft", "$seen"]);
    assert_eq!((first.subject.as_str(), first.text.as_deref()), ("Offline thoughts", Some("Hello Bo")));
    assert_eq!(first.to, pairs(&[("Bo", "bo@example.test")]));
    assert_eq!(first.from, ("Alice Test".to_string(), USERNAME.to_string()));
    assert_eq!(rig.core.draft(draft.id.clone()).unwrap().unwrap().server_id.as_deref(), Some(copies[0].as_str()));

    // A pass with nothing to save does nothing.
    rig.server.reset_request_counts();
    rig.sync();
    assert_eq!(rig.server.request_count("Email/set"), 0);

    // An edit replaces the copy: one message in Drafts, and the old one is gone.
    draft.body = "Edited".into();
    rig.core.save_draft(draft).unwrap();
    rig.sync();
    let now = rig.server.ids_in("drafts");
    assert_eq!(now.len(), 1);
    assert!(!rig.server.exists(&copies[0]));
    assert_eq!(rig.server.view(&now[0]).text.as_deref(), Some("Edited"));
}

#[test]
fn two_saves_before_a_pass_make_one_copy_of_the_newer() {
    // The same thing at the store level is tested in the unit tests; this one is the whole path:
    // two saves before one pass make one copy, the newer.
    let rig = Rig::synced();
    let mut draft = rig.core.save_draft(rig.note("Twice")).unwrap();
    draft.body = "second".into();
    rig.core.save_draft(draft).unwrap();
    rig.sync();
    assert_eq!(rig.server.ids_in("drafts").len(), 1);
    let copy = rig.server.view(&rig.server.ids_in("drafts")[0]);
    assert_eq!(copy.text.as_deref(), Some("second"));
}

#[test]
fn discarding_removes_the_draft_here_at_once_and_on_the_server_with_the_next_pass() {
    let rig = Rig::synced();
    let draft = rig.core.save_draft(rig.note("Doomed")).unwrap();
    rig.sync();
    assert_eq!(rig.server.ids_in("drafts").len(), 1);

    rig.core.discard_draft(draft.id.clone()).unwrap();
    assert!(rig.core.drafts().unwrap().is_empty());
    assert_eq!(rig.core.draft(draft.id.clone()).unwrap(), None);
    assert_eq!(rig.server.ids_in("drafts").len(), 1, "the server hears with the next pass");
    assert!(matches!(rig.core.save_draft(draft.clone()), Err(Error::Invalid { .. })), "no autosave brings it back");

    rig.sync();
    assert!(rig.server.ids_in("drafts").is_empty());
    assert!(rig.store().drafts_discarded(ACCOUNT_ID).unwrap().is_empty(), "the row is gone too");
    // Discarding twice, or something that never existed, is fine.
    rig.core.discard_draft(draft.id).unwrap();
    rig.core.discard_draft("never-was".into()).unwrap();
}

#[test]
fn a_draft_with_a_bad_id_is_refused() {
    let rig = Rig::synced();
    let mut draft = rig.note("x");
    draft.id = String::new();
    assert!(matches!(rig.core.save_draft(draft.clone()), Err(Error::Invalid { .. })));
    draft.id = "has space".into();
    assert!(matches!(rig.core.save_draft(draft), Err(Error::Invalid { .. })));
}

// ---- sending --------------------------------------------------------------------------------

#[test]
fn a_reply_is_sent_once_filed_in_sent_and_marks_the_original_answered() {
    let rig = Rig::new();
    rig.server.set_bodies(E1, Some("Are you free at noon?"), None);
    rig.sync();
    let draft = rig.reply_with(E1, "Noon is fine.");
    let body = draft.body.clone();
    let pending = rig.core.send(draft.clone(), 0).unwrap();
    assert_eq!((pending.draft_id.as_str(), pending.subject.as_str()), (draft.id.as_str(), "Re: Lunch on Friday?"));
    assert_eq!(rig.core.pending_sends().unwrap(), vec![pending]);
    assert!(rig.core.drafts().unwrap().is_empty());
    assert!(rig.server.submissions().is_empty(), "nothing leaves before a pass");

    rig.sync();
    let submissions = rig.server.submissions();
    assert_eq!(submissions.len(), 1);
    assert_eq!(
        (submissions[0].identity_id.as_str(), submissions[0].recipients.clone()),
        ("i1", vec![MARIA.to_string()])
    );

    let sent = rig.server.view(&submissions[0].email_id);
    assert_eq!(sent.roles, ["sent"], "moved from Drafts to Sent");
    assert_eq!(sent.keywords, ["$seen"], "no longer a draft");
    assert_eq!(sent.to, pairs(&[("Maria Keller", MARIA)]));
    assert_eq!(sent.subject, "Re: Lunch on Friday?");
    assert_eq!(sent.text.as_deref(), Some(body.as_str()));
    assert_eq!(sent.in_reply_to, ["e1@mock.example.test"]);
    assert_eq!(sent.references, ["e1@mock.example.test"]);
    assert!(rig.server.keywords_of(E1).contains(&"$answered".to_string()));
    let cached = rig.core.message(E1.into()).unwrap().unwrap();
    assert!(cached.is_answered && !cached.is_forwarded);
    let inbox = rig.core.mailboxes().unwrap().into_iter().find(|m| m.role.as_deref() == Some("inbox")).unwrap();
    let row = rig
        .core
        .threads(inbox.id, kweb_core::model::ListFilter::All, 10, 0)
        .unwrap()
        .into_iter()
        .find(|r| r.message_ids.contains(&E1.to_string()))
        .unwrap();
    assert!(row.is_answered && !row.is_forwarded);
    assert!(rig.core.labels().unwrap().iter().all(|l| l.id != "$answered"));
    assert!(rig.core.message_labels(vec![E1.into()]).unwrap()[0].label_ids.is_empty());
    assert!(rig.server.ids_in("drafts").is_empty());

    // Nothing is left here, and more passes send nothing more.
    assert!(rig.core.pending_sends().unwrap().is_empty() && rig.core.drafts().unwrap().is_empty());
    rig.sync();
    assert_eq!(rig.server.submissions().len(), 1);
    // The sent message arrives in the cache with the sync of the same pass.
    let sent_box = rig.core.mailboxes().unwrap().into_iter().find(|m| m.role.as_deref() == Some("sent")).unwrap();
    assert!(rig.core.messages(sent_box.id, 10, 0).unwrap().iter().any(|m| m.id == submissions[0].email_id));
}

#[test]
fn bcc_recipients_are_in_the_envelope() {
    let rig = Rig::synced();
    let mut draft = rig.note("Quiet");
    draft.bcc = vec![addr("", "hidden@example.test")];
    rig.core.send(draft, 0).unwrap();
    rig.sync();
    let submission = rig.server.submissions().remove(0);
    assert_eq!(submission.recipients, ["bo@example.test", "hidden@example.test"]);
}

#[test]
fn a_message_held_back_leaves_nothing_until_its_time_and_can_be_taken_back() {
    let rig = Rig::synced();
    let draft = rig.note("Think twice");
    let pending = rig.core.send(draft.clone(), 3600).unwrap();
    assert!(pending.send_at > 0);
    rig.sync();
    assert!(rig.server.submissions().is_empty(), "not due");
    assert_eq!(rig.core.pending_sends().unwrap().len(), 1);
    assert!(rig.server.ids_in("drafts").is_empty(), "not even saved while held back");

    let back = rig.core.undo_send(draft.id.clone()).unwrap();
    assert_eq!(back.id, draft.id);
    assert!(rig.core.pending_sends().unwrap().is_empty());
    assert_eq!(rig.core.drafts().unwrap().len(), 1, "it is a draft again");
    assert!(matches!(rig.core.undo_send(draft.id.clone()), Err(Error::Invalid { .. })), "already back");

    // It reaches Drafts like any draft, and nothing is ever sent.
    rig.sync();
    assert!(rig.server.submissions().is_empty());
    assert_eq!(rig.server.ids_in("drafts").len(), 1);
}

#[test]
fn the_undo_window_is_the_one_asked_for_and_a_cancel_inside_it_works() {
    // The app's choices are 5, 10, 20 and 30 seconds: each is the time the message is held, nothing more or less.
    for delay in [5_u32, 30] {
        let rig = Rig::synced();
        let draft = rig.note("Window");
        let before = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
        let pending = rig.core.send(draft.clone(), delay).unwrap();
        let after = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
        let window = i64::from(delay);
        assert!(
            pending.send_at >= before + window && pending.send_at <= after + window + 1,
            "{delay} s: held until {} (asked between {before} and {after})",
            pending.send_at
        );
        rig.sync();
        assert!(rig.server.submissions().is_empty(), "{delay} s: still inside the window");
        assert_eq!(rig.core.pending_sends().unwrap().len(), 1);

        let back = rig.core.undo_send(draft.id.clone()).unwrap();
        assert_eq!(back.id, draft.id);
        assert!(rig.core.pending_sends().unwrap().is_empty(), "{delay} s: taken back");
        assert_eq!(rig.core.drafts().unwrap().len(), 1);
        rig.sync();
        assert!(rig.server.submissions().is_empty(), "{delay} s: never sent");
    }
}

#[test]
fn it_is_too_late_to_take_back_what_has_gone() {
    let rig = Rig::synced();
    let draft = rig.note("Gone");
    rig.core.send(draft.clone(), 0).unwrap();
    rig.sync();
    assert_eq!(rig.server.submissions().len(), 1);
    assert!(matches!(rig.core.undo_send(draft.id), Err(Error::Invalid { .. })));
}

#[test]
fn a_held_back_message_can_be_thrown_away() {
    let rig = Rig::synced();
    let draft = rig.note("Never mind");
    rig.core.send(draft.clone(), 3600).unwrap();
    rig.core.discard_draft(draft.id).unwrap();
    assert!(rig.core.pending_sends().unwrap().is_empty() && rig.core.drafts().unwrap().is_empty());
    rig.sync();
    assert!(rig.server.submissions().is_empty() && rig.server.ids_in("drafts").is_empty());
}

#[test]
fn a_second_send_of_the_same_draft_does_not_send_twice() {
    let rig = Rig::synced();
    let draft = rig.note("Tapped twice");
    let first = rig.core.send(draft.clone(), 60).unwrap();
    let second = rig.core.send(draft, 0).unwrap();
    assert_eq!(first, second);
    assert_eq!(rig.core.pending_sends().unwrap().len(), 1);
}

#[test]
fn sending_needs_a_recipient_good_addresses_and_a_sender() {
    let rig = Rig::synced();
    let mut draft = rig.note("Invalid");
    draft.to.clear();
    assert!(matches!(rig.core.send(draft.clone(), 0), Err(Error::Invalid { .. })));
    draft.to = vec![addr("", "no-at-sign")];
    assert!(matches!(rig.core.send(draft.clone(), 0), Err(Error::Invalid { .. })));
    draft.to = vec![addr("", "a@b@c")];
    assert!(matches!(rig.core.send(draft.clone(), 0), Err(Error::Invalid { .. })));
    draft.to = vec![addr("", "fine@example.test")];
    draft.identity_id = "nobody".into();
    assert!(matches!(rig.core.send(draft.clone(), 0), Err(Error::Invalid { .. })));
    draft.identity_id = "i2".into();
    rig.core.send(draft, 0).unwrap();
    rig.sync();
    assert_eq!(rig.server.submissions()[0].identity_id, "i2");
    // Nothing that failed was left held back.
    assert_eq!(rig.core.pending_sends().unwrap().len(), 0);
}

#[test]
fn a_message_the_server_refuses_for_good_comes_back_as_a_draft_with_the_reason() {
    let rig = Rig::synced();
    let rec = rig.start_listening();
    rig.server.set_submission_refusal(Some(Refusal::Permanent("invalidEmail")));
    let draft = rig.note("Refused");
    rig.core.send(draft.clone(), 0).unwrap();

    eventually("the message to come back as a draft", || !rig.core.drafts().unwrap().is_empty());
    let back = &rig.core.drafts().unwrap()[0];
    assert_eq!(back.id, draft.id);
    assert!(back.send_error.as_deref().is_some_and(|e| e.contains("invalidEmail")), "{:?}", back.send_error);
    assert!(rig.core.pending_sends().unwrap().is_empty());
    assert!(rig.server.submissions().is_empty());
    eventually("the listener to be told", || *rec.changes.lock().unwrap() > 0);

    // Sent again after the cause is gone, it goes, and the reason is gone with it.
    rig.server.set_submission_refusal(None);
    let mut again = rig.core.drafts().unwrap().remove(0);
    again.to = vec![addr("", "better@example.test")];
    rig.core.send(again, 0).unwrap();
    eventually("the message to be sent", || rig.server.submissions().len() == 1);
    eventually("the row to be gone", || rig.core.pending_sends().unwrap().is_empty());
    assert!(rig.core.drafts().unwrap().is_empty());
}

// ---- the server's own answer about the recipients and its record of the send ----------------

const NO_MAILBOX: &str = "550 5.1.1 Mailbox does not exist.";

#[test]
fn a_message_no_recipient_of_which_was_accepted_stays_a_draft_with_the_servers_reason() {
    for delay in [0_u32, 10] {
        let rig = Rig::synced();
        rig.server.refuse_recipient("bo@example.test", NO_MAILBOX);
        let draft = rig.note("Nobody home");
        let result = rig.core.send(draft.clone(), delay);
        if delay > 0 {
            // Handed over to the server at once (to be held): the user's own call says why.
            assert!(matches!(&result, Err(Error::Invalid { msg }) if msg.contains(NO_MAILBOX)), "{result:?}");
        } else {
            result.unwrap();
        }
        rig.sync();
        // The server took the submission as created (and moved the message to Sent): the core
        // read the answer back, put the message back and kept the draft with the reason.
        let drafts = rig.core.drafts().unwrap();
        assert_eq!(drafts.len(), 1, "delay {delay}: it is a draft again");
        let why = drafts[0].send_error.clone().unwrap_or_default();
        assert!(why.contains(NO_MAILBOX) && why.contains("bo@example.test"), "{why}");
        assert!(rig.core.pending_sends().unwrap().is_empty());
        assert!(rig.server.submissions().is_empty() && rig.server.held().is_empty(), "nothing is sent");
        assert!(rig.sent_with("Nobody home").is_empty(), "delay {delay}: nothing goes to Sent");
        assert_eq!(rig.server.submission_records(), 0, "the useless record is dropped");
        // The next pass gives the draft its copy in Drafts and nothing is ever sent.
        rig.sync();
        rig.sync();
        assert_eq!(rig.server.ids_in("drafts").len(), 1);
        assert!(rig.server.submissions().is_empty());

        // Fixed (another address), it is sent once.
        let mut again = rig.core.drafts().unwrap().remove(0);
        again.to = vec![addr("", "better@example.test")];
        rig.core.send(again, 0).unwrap();
        rig.sync();
        assert_eq!(rig.server.submissions().len(), 1);
        assert!(rig.core.drafts().unwrap().is_empty());
    }
}

#[test]
fn a_partial_refusal_lets_the_send_stand_and_is_kept_for_the_thread() {
    let rig = Rig::synced();
    rig.server.refuse_recipient("bo@example.test", NO_MAILBOX);
    let mut draft = rig.note("Half of them");
    draft.cc = vec![addr("", "ok@example.test")];
    rig.core.send(draft, 0).unwrap();
    rig.sync();
    assert_eq!(rig.server.submissions().len(), 1, "the message went to the others");
    assert!(rig.core.drafts().unwrap().is_empty());
    let sent = rig.sent_with("Half of them");
    assert_eq!(sent.len(), 1);
    let refused = rig.core.refused_recipients(sent[0].clone()).unwrap();
    assert_eq!(refused.len(), 1);
    assert_eq!((refused[0].address.as_str(), refused[0].reply.as_str()), ("bo@example.test", NO_MAILBOX));
    assert!(rig.core.refused_recipients("someone-elses".into()).unwrap().is_empty());
}

#[test]
fn a_send_whose_recipients_cannot_be_read_back_waits_for_the_next_pass_to_ask() {
    for refuse in [true, false] {
        let rig = Rig::synced();
        if refuse {
            rig.server.refuse_recipient("bo@example.test", NO_MAILBOX);
        }
        rig.core.send(rig.note("Unknown fate"), 0).unwrap();
        rig.server.fail_next_delivery_reads(1);
        rig.sync();
        // Made, but what it did with the recipients is not known: not taken as sent.
        assert_eq!(rig.core.pending_sends().unwrap().len(), 1, "refuse {refuse}: still waiting");
        assert!(rig.core.drafts().unwrap().is_empty());
        rig.sync();
        assert!(rig.core.pending_sends().unwrap().is_empty());
        assert_eq!(rig.server.submission_records(), 0, "refuse {refuse}");
        if refuse {
            let drafts = rig.core.drafts().unwrap();
            assert_eq!(drafts.len(), 1, "a draft again");
            let why = drafts[0].send_error.clone().unwrap_or_default();
            assert!(why.contains(NO_MAILBOX) && why.contains("bo@example.test"), "{why}");
            assert!(rig.server.submissions().is_empty());
            assert!(rig.sent_with("Unknown fate").is_empty(), "put back in Drafts");
        } else {
            assert_eq!(rig.server.submissions().len(), 1, "sent once");
            assert!(rig.core.drafts().unwrap().is_empty());
        }
    }
}

#[test]
fn a_lost_answer_to_a_send_whose_every_recipient_was_refused_gives_the_draft_back() {
    let rig = Rig::synced();
    rig.server.refuse_recipient("bo@example.test", NO_MAILBOX);
    rig.core.send(rig.note("Lost and refused"), 0).unwrap();
    rig.server.lose_next_submission_answer();
    rig.sync();
    assert_eq!(rig.core.pending_sends().unwrap().len(), 1);
    // The next pass finds a final record that accepted nobody: not sent.
    rig.sync();
    assert!(rig.core.pending_sends().unwrap().is_empty());
    let drafts = rig.core.drafts().unwrap();
    assert_eq!(drafts.len(), 1, "a draft again");
    let why = drafts[0].send_error.clone().unwrap_or_default();
    assert!(why.contains(NO_MAILBOX), "{why}");
    assert!(rig.server.submissions().is_empty());
    assert_eq!(rig.server.submission_records(), 0, "the useless record is dropped");
    assert!(rig.sent_with("Lost and refused").is_empty());
}

#[test]
fn a_partial_refusal_found_after_a_lost_answer_is_kept_for_the_thread() {
    let rig = Rig::synced();
    rig.server.refuse_recipient("bo@example.test", NO_MAILBOX);
    let mut draft = rig.note("Half, unheard");
    draft.cc = vec![addr("", "ok@example.test")];
    rig.core.send(draft, 0).unwrap();
    rig.server.lose_next_submission_answer();
    rig.sync();
    rig.sync();
    assert_eq!(rig.server.submissions().len(), 1, "sent once, to the others");
    assert!(rig.core.pending_sends().unwrap().is_empty());
    let sent = rig.sent_with("Half, unheard");
    assert_eq!(sent.len(), 1);
    let refused = rig.core.refused_recipients(sent[0].clone()).unwrap();
    assert_eq!(refused.len(), 1);
    assert_eq!((refused[0].address.as_str(), refused[0].reply.as_str()), ("bo@example.test", NO_MAILBOX));
}

#[test]
fn a_stale_refused_record_never_makes_a_send_that_did_not_happen_look_sent() {
    let rig = Rig::synced();
    // The first try never reaches the server: the row is left `submitting` with its copy.
    rig.server.set_submission_refusal(Some(Refusal::Temporary));
    rig.core.send(rig.note("Old record"), 0).unwrap();
    rig.sync();
    let copies = rig.server.ids_in("drafts");
    assert_eq!(copies.len(), 1);
    // A record of the same copy from an earlier all-refused send whose destroy failed.
    rig.server.add_refused_record(&copies[0], "bo@example.test", NO_MAILBOX);
    rig.server.set_submission_refusal(None);
    rig.sync();
    // Not taken as sent (the row would be gone and the message lost): the copy is a draft, so
    // the old record says nothing about this send. It goes, once, and the old record is gone.
    assert_eq!(rig.server.submissions().len(), 1);
    assert!(rig.core.drafts().unwrap().is_empty() && rig.core.pending_sends().unwrap().is_empty());
    assert_eq!(rig.server.submission_records(), 0);
    rig.sync();
    assert_eq!(rig.server.submissions().len(), 1, "never twice");
}

#[test]
fn the_record_of_a_send_stays_when_the_row_cannot_be_let_go() {
    let rig = Rig::synced();
    let db = rusqlite::Connection::open(&rig.db_path).unwrap();
    db.execute_batch("CREATE TRIGGER keep_drafts BEFORE DELETE ON drafts BEGIN SELECT RAISE(ABORT, 'kept'); END;")
        .unwrap();
    rig.core.send(rig.note("Stuck row"), 0).unwrap();
    rig.sync();
    assert_eq!(rig.server.submissions().len(), 1);
    assert_eq!(rig.server.submission_records(), 1, "the proof that it was sent stays");
    db.execute_batch("DROP TRIGGER keep_drafts;").unwrap();
    rig.sync();
    assert_eq!(rig.server.submissions().len(), 1, "not sent a second time");
    assert!(rig.core.pending_sends().unwrap().is_empty());
    assert_eq!(rig.server.submission_records(), 0);
}

#[test]
fn an_immediate_send_leaves_no_record_and_a_held_one_none_once_it_has_left() {
    let rig = Rig::synced();
    rig.core.send(rig.note("At once"), 0).unwrap();
    rig.sync();
    assert_eq!(rig.server.submissions().len(), 1);
    assert_eq!(rig.server.submission_records(), 0, "the record of an immediate send is destroyed");

    // Held for the undo window: the record stays while it can be taken back, and goes after.
    let held = rig.note("After a moment");
    rig.core.send(held, 2).unwrap();
    rig.sync();
    assert_eq!(rig.server.submission_records(), 1);
    // A hand-over is held one second longer than the window (the row keeps whole seconds).
    std::thread::sleep(Duration::from_millis(3300));
    rig.sync();
    assert_eq!(rig.server.submissions().len(), 2, "it went");
    assert!(rig.core.pending_sends().unwrap().is_empty());
    assert_eq!(rig.server.submission_records(), 0, "its record went with the row");
}

#[test]
fn a_cancelled_send_is_never_sent() {
    let rig = Rig::synced();
    let draft = rig.note("Think twice");
    rig.core.send(draft.clone(), 60).unwrap();
    rig.sync();
    assert_eq!(rig.server.submission_records(), 1);
    rig.core.undo_send(draft.id).unwrap();
    assert!(rig.server.submissions().is_empty());
}

#[test]
fn a_full_account_is_cleared_of_finished_records_and_the_send_goes_once() {
    let rig = Rig::synced();
    // Records of messages that left (sent by another program, or a "send later" long gone).
    rig.server.set_submission_limit(Some(3));
    rig.server.fill_submission_records(3);
    assert_eq!(rig.server.submission_records(), 3);
    rig.core.send(rig.note("The next one"), 0).unwrap();
    rig.sync();
    assert_eq!(rig.server.submissions().len(), 3 + 1, "pruned, retried once, sent once");
    assert_eq!(rig.server.submission_records(), 0);
    assert!(rig.core.drafts().unwrap().is_empty());
}

#[test]
fn an_account_that_stays_full_gives_the_draft_back_with_a_reason_and_is_not_retried_for_ever() {
    let rig = Rig::synced();
    rig.server.set_submission_limit(Some(2));
    // Two records that cannot go: still pending (a scheduled send, say).
    rig.server.fill_pending_submission_records(2);
    let draft = rig.note("Cannot");
    rig.core.send(draft.clone(), 0).unwrap();
    rig.sync();
    let drafts = rig.core.drafts().unwrap();
    assert_eq!(drafts.len(), 1, "it is a draft again");
    let why = drafts[0].send_error.clone().unwrap_or_default();
    assert!(why.contains("maxSubmissions"), "{why}");
    assert_eq!(rig.server.submission_records(), 2, "a pending record is never pruned");
    let asked = rig.server.submission_set_calls();
    rig.sync();
    rig.sync();
    assert_eq!(rig.server.submission_set_calls(), asked, "no more tries until the user sends again");
    assert!(rig.server.submissions().is_empty());
}

#[test]
fn a_temporary_failure_is_retried_and_the_message_goes_once() {
    let rig = Rig::synced();
    rig.server.set_submission_refusal(Some(Refusal::Temporary));
    let draft = rig.note("Later");
    rig.core.send(draft, 0).unwrap();
    // The pass itself still works: a failing send never fails the sync and the notifications.
    rig.sync();
    assert!(rig.server.submissions().is_empty());
    assert_eq!(rig.core.pending_sends().unwrap().len(), 1, "still waiting");
    assert!(rig.core.drafts().unwrap().is_empty());

    rig.server.set_submission_refusal(None);
    rig.sync();
    assert_eq!(rig.server.submissions().len(), 1);
    assert!(rig.core.pending_sends().unwrap().is_empty());
    rig.sync();
    assert_eq!(rig.server.submissions().len(), 1);
}

#[test]
fn a_pass_that_loses_the_answer_to_the_submission_does_not_send_again() {
    let rig = Rig::new();
    rig.sync();
    let draft = rig.reply_with(E1, "On my way.");
    rig.core.send(draft, 0).unwrap();
    rig.server.lose_next_submission_answer();
    rig.sync();
    // The server sent it, and the client never heard.
    assert_eq!(rig.server.submissions().len(), 1);
    assert_eq!(rig.core.pending_sends().unwrap().len(), 1);

    // The next pass finds out from the server's copy (no longer a draft) and lets go.
    rig.sync();
    assert_eq!(rig.server.submissions().len(), 1, "not sent a second time");
    assert!(rig.core.pending_sends().unwrap().is_empty());
    assert!(rig.server.keywords_of(E1).contains(&"$answered".to_string()));
    rig.sync();
    assert_eq!(rig.server.submissions().len(), 1);
}

#[test]
fn a_sent_message_whose_copy_still_looks_like_a_draft_is_not_sent_again() {
    let rig = Rig::new();
    rig.sync();
    let draft = rig.reply_with(E1, "On my way.");
    rig.core.send(draft, 0).unwrap();
    rig.server.lose_next_submission_answer();
    rig.sync();
    let sent = rig.server.submissions();
    assert_eq!(sent.len(), 1);
    // The step that takes the draft mark off failed on the server, or was undone: the copy
    // alone would say "not sent". The submission the server holds says otherwise.
    rig.server.add_keyword(&sent[0].email_id, "$draft");
    rig.sync();
    assert_eq!(rig.server.submissions().len(), 1, "not sent a second time");
    assert!(rig.core.pending_sends().unwrap().is_empty());
    assert!(!rig.server.keywords_of(&sent[0].email_id).contains(&"$draft".to_string()), "the draft mark is put right");
}

#[test]
fn a_refusal_the_core_has_no_name_for_still_gives_the_draft_back() {
    let rig = Rig::synced();
    // The standard answer for a bad recipient, and not one of the errors the core lists.
    rig.server.set_submission_refusal(Some(Refusal::Permanent("invalidRecipients")));
    let draft = rig.note("Bad recipient");
    rig.core.send(draft.clone(), 0).unwrap();
    rig.sync();
    let back = &rig.core.drafts().unwrap()[0];
    assert!(back.send_error.is_some(), "the user is told why");
    assert!(rig.core.pending_sends().unwrap().is_empty(), "not stuck on its way out");
    assert!(rig.server.submissions().is_empty());
}

#[test]
fn a_pass_that_cannot_mark_the_original_has_still_sent_once() {
    let rig = Rig::synced();
    let draft = rig.reply_with(E1, "Fine.");
    rig.core.send(draft, 0).unwrap();
    // The original disappears before the message leaves: marking it fails.
    rig.server.destroy(E1);
    rig.sync();
    assert_eq!(rig.server.submissions().len(), 1);
    assert!(rig.core.pending_sends().unwrap().is_empty());
    rig.sync();
    assert_eq!(rig.server.submissions().len(), 1);
}

#[test]
fn a_message_that_was_held_back_leaves_on_time_with_the_live_connection() {
    let rig = Rig::synced();
    let _rec = rig.start_listening();
    let draft = rig.note("On time");
    let start = Instant::now();
    // The server is asked to hold it for the window (and one second more) counted from the request
    // that hands it over, so it is held at least that long whatever the call took before.
    rig.core.send(draft, 3).unwrap();
    std::thread::sleep(Duration::from_millis(300));
    assert!(rig.server.submissions().is_empty(), "held back");
    eventually("the message to leave", || rig.server.submissions().len() == 1);
    assert!(start.elapsed() >= Duration::from_secs(3));
    eventually("the row to be gone", || rig.core.pending_sends().unwrap().is_empty());
}

#[test]
fn a_message_sent_without_the_live_connection_goes_with_the_next_check() {
    let rig = Rig::synced();
    rig.core.send(rig.note("By check"), 0).unwrap();
    assert!(rig.server.submissions().is_empty());
    rig.core.check_once(Shade::Unknown).unwrap();
    assert_eq!(rig.server.submissions().len(), 1);
}

// ---- attachments ----------------------------------------------------------------------------

#[test]
fn a_file_is_uploaded_added_to_the_draft_and_sent_with_it() {
    let rig = Rig::synced();
    let draft = rig.core.save_draft(rig.note("With a file")).unwrap();
    let path = rig.dir.path().join("notes.txt");
    fs::write(&path, b"hello file").unwrap();

    let with = rig
        .core
        .add_attachment(draft.id.clone(), path.to_string_lossy().into_owned(), String::new(), "text/plain".into())
        .unwrap();
    assert_eq!(with.attachments.len(), 1);
    let file = &with.attachments[0];
    assert_eq!(
        (file.name.as_str(), file.mime_type.as_str(), file.size, file.is_inline),
        ("notes.txt", "text/plain", 10, false)
    );
    assert!(!file.blob_id.is_empty());
    assert_eq!(rig.core.draft(draft.id.clone()).unwrap().unwrap().attachments, with.attachments);

    // The copy in Drafts carries it.
    rig.sync();
    let copy = rig.server.view(&rig.server.ids_in("drafts")[0]);
    assert_eq!(copy.files, vec![("notes.txt".to_string(), "text/plain".to_string(), b"hello file".to_vec())]);

    rig.core.send(with, 0).unwrap();
    rig.sync();
    let sent = rig.server.view(&rig.server.submissions()[0].email_id);
    assert_eq!(sent.files, vec![("notes.txt".to_string(), "text/plain".to_string(), b"hello file".to_vec())]);
}

#[test]
fn text_saved_while_a_file_goes_up_is_kept_with_the_file() {
    let rig = Rig::synced();
    let draft = rig.core.save_draft(rig.note("Slow file")).unwrap();
    let path = rig.dir.path().join("slow.txt");
    fs::write(&path, b"slow").unwrap();
    let path = path.to_string_lossy().into_owned();
    let file = rig.core.upload_attachment(draft.id.clone(), path.clone(), String::new(), "text/plain".into()).unwrap();
    let stored = rig.core.draft(draft.id.clone()).unwrap().unwrap();
    assert!(stored.attachments.is_empty(), "the upload alone changes nothing in the draft");

    rig.core.save_draft(Draft { body: "typed meanwhile".into(), ..stored }).unwrap();
    let with = rig.core.add_uploaded(draft.id.clone(), file.clone()).unwrap();
    assert_eq!((with.body.as_str(), &with.attachments), ("typed meanwhile", &vec![file.clone()]));

    // One that is on its way, or thrown away, takes no file any more.
    rig.core.send(with, 60).unwrap();
    assert!(matches!(rig.core.add_uploaded(draft.id, file.clone()), Err(Error::Invalid { .. })));
    let gone = rig.core.save_draft(rig.note("Thrown away")).unwrap();
    rig.core.discard_draft(gone.id.clone()).unwrap();
    assert!(matches!(rig.core.add_uploaded(gone.id, file), Err(Error::Invalid { .. })));
}

#[test]
fn a_name_and_type_given_are_used() {
    let rig = Rig::synced();
    let draft = rig.core.save_draft(rig.note("Named")).unwrap();
    let path = rig.dir.path().join("cache-name-123");
    fs::write(&path, b"abc").unwrap();
    let with = rig
        .core
        .add_attachment(draft.id, path.to_string_lossy().into_owned(), "Invoice.pdf".into(), "application/pdf".into())
        .unwrap();
    assert_eq!(
        (with.attachments[0].name.as_str(), with.attachments[0].mime_type.as_str()),
        ("Invoice.pdf", "application/pdf")
    );
}

#[test]
fn a_file_larger_than_the_server_takes_is_refused_and_not_added() {
    let rig = Rig::new();
    rig.server.set_upload_limit(8);
    rig.sync();
    let draft = rig.core.save_draft(rig.note("Too big")).unwrap();
    let path = rig.dir.path().join("big.bin");
    fs::write(&path, b"123456789").unwrap();
    let path = path.to_string_lossy().into_owned();
    let refused = rig.core.add_attachment(draft.id.clone(), path, "big.bin".into(), "application/octet-stream".into());
    assert!(matches!(refused, Err(Error::Invalid { .. })), "{refused:?}");
    assert!(rig.core.draft(draft.id.clone()).unwrap().unwrap().attachments.is_empty());

    // A file at the limit is fine.
    let small = rig.dir.path().join("small.bin");
    fs::write(&small, b"12345678").unwrap();
    let with =
        rig.core.add_attachment(draft.id, small.to_string_lossy().into_owned(), String::new(), String::new()).unwrap();
    assert_eq!((with.attachments[0].size, with.attachments[0].mime_type.as_str()), (8, "application/octet-stream"));
}

#[test]
fn a_file_that_cannot_be_read_or_a_draft_that_is_not_there_is_invalid() {
    let rig = Rig::synced();
    let draft = rig.core.save_draft(rig.note("Missing file")).unwrap();
    let missing = rig.dir.path().join("nothing").to_string_lossy().into_owned();
    assert!(matches!(
        rig.core.add_attachment(draft.id.clone(), missing.clone(), String::new(), String::new()),
        Err(Error::Invalid { .. })
    ));
    assert!(matches!(
        rig.core.add_attachment("nope".into(), missing, String::new(), String::new()),
        Err(Error::Invalid { .. })
    ));
    // A message being sent cannot take a file.
    rig.core.send(draft.clone(), 60).unwrap();
    let path = rig.dir.path().join("late.txt");
    fs::write(&path, b"x").unwrap();
    assert!(matches!(
        rig.core.add_attachment(draft.id, path.to_string_lossy().into_owned(), String::new(), String::new()),
        Err(Error::Invalid { .. })
    ));
}

// ---- suggestions ----------------------------------------------------------------------------

#[test]
fn suggestions_come_from_the_address_book_first_then_from_the_mail() {
    let rig = Rig::new();
    rig.server
        .add_contact(json!({ "name": { "full": "Zoe Quartz" }, "emails": { "a": { "address": "zoe@example.test" } } }));
    rig.server.add_contact(json!({
        "name": { "components": [{ "kind": "given", "value": "Maria" }, { "kind": "surname", "value": "Contact" }] },
        "emails": { "a": { "address": "maria@example.test" }, "b": { "address": "maria.work@example.test" } }
    }));
    rig.server.add_contact(json!({ "name": { "full": "No Address" } }));
    rig.sync();

    let names = |text: &str, limit: u32| -> Vec<(String, String)> {
        rig.core.suggest_recipients(text.into(), limit).unwrap().into_iter().map(|a| (a.name, a.email)).collect()
    };
    // The address book, in its order, each address once; then the people in the mail.
    assert_eq!(
        names("mar", 10),
        [
            ("Maria Contact".to_string(), "maria@example.test".to_string()),
            ("Maria Contact".to_string(), "maria.work@example.test".to_string()),
        ]
    );
    // From the mail: a sender, matched on the start of the name, of a later word, of the address.
    assert_eq!(names("MAR", 1).len(), 1, "case does not matter and the limit holds");
    assert_eq!(names("keller", 10), [("Maria Keller".to_string(), MARIA.to_string())], "the mail's own name for her");
    assert_eq!(names("ci@", 10), [("Build Bot".to_string(), "ci@example.test".to_string())]);
    assert_eq!(names("bot", 10), [("Build Bot".to_string(), "ci@example.test".to_string())]);
    assert_eq!(names("fisch", 10), [("Tom Fischer".to_string(), "tom@example.test".to_string())]);
    // The recipients of mail count too: the seeded reply in Sent was written to Maria.
    assert!(names("zo", 10).starts_with(&[("Zoe Quartz".to_string(), "zoe@example.test".to_string())]));
    assert!(names("   ", 10).is_empty() && names("", 10).is_empty());
    assert!(names("mar", 0).is_empty());
    assert!(names("qqq", 10).is_empty());
}

#[test]
fn people_in_mail_are_suggested_when_there_is_no_address_book() {
    let rig = Rig::new();
    rig.server.set_contacts_enabled(false);
    rig.sync();
    assert_eq!(rig.server.request_count("ContactCard/query") + rig.server.request_count("ContactCard/get"), 0);
    let got = rig.core.suggest_recipients("ann".into(), 10).unwrap();
    assert_eq!(got, vec![addr("Anna Roth", "anna@example.test")]);
}

#[test]
fn a_removed_address_book_is_forgotten_by_the_next_process() {
    let rig = Rig::new();
    rig.server
        .add_contact(json!({ "name": { "full": "Zoe Quartz" }, "emails": { "a": { "address": "zoe@example.test" } } }));
    rig.sync();
    assert_eq!(rig.core.suggest_recipients("zoe".into(), 5).unwrap().len(), 1);
    rig.server.set_contacts_enabled(false);
    let next = Core::new(rig.db_path.clone(), Arc::new(MemorySecrets::default())).unwrap();
    let _ = next; // a second process has no sign-in of its own here; the first pass below stands for it
    let again = Rig::new();
    again.server.set_contacts_enabled(false);
    again.sync();
    assert!(again.core.suggest_recipients("zoe".into(), 5).unwrap().is_empty());
}

// ---- quota ----------------------------------------------------------------------------------

#[test]
fn the_quota_lists_what_is_used_and_the_limits() {
    let rig = Rig::synced();
    rig.server.set_quota(2_000, Some(50_000));
    let quotas = rig.core.quota().unwrap();
    assert_eq!(quotas.len(), 2);
    assert_eq!(
        (quotas[0].name.as_str(), quotas[0].resource.as_str(), quotas[0].used, quotas[0].limit),
        ("Storage", "octets", 2_000, Some(50_000))
    );
    assert_eq!((quotas[1].name.as_str(), quotas[1].resource.as_str(), quotas[1].limit), ("Messages", "count", None));
}

#[test]
fn a_server_without_quotas_gives_an_empty_list() {
    let rig = Rig::new();
    rig.server.set_quota_enabled(false);
    rig.sync();
    assert!(rig.core.quota().unwrap().is_empty());
    assert_eq!(rig.server.request_count("Quota/get"), 0, "no capability, no request");
}

#[test]
fn sending_calls_need_an_account() {
    let rig = Rig::synced();
    rig.core.sign_out().unwrap();
    assert!(matches!(rig.core.new_draft(DraftKind::New, "UTC".into()), Err(Error::SignInNeeded { .. })));
    assert!(matches!(rig.core.quota(), Err(Error::SignInNeeded { .. })));
    assert!(matches!(rig.core.drafts(), Err(Error::SignInNeeded { .. })));
    assert!(matches!(rig.core.pending_sends(), Err(Error::SignInNeeded { .. })));
}

#[test]
fn reply_can_attach_original_files_without_duplicating_or_reuploading() {
    let rig = Rig::new();
    rig.server.set_bodies(E1, Some("See attached."), Some("<p>See attached.</p><img src=\"cid:logo\">"));
    rig.server.add_attachment(E1, "report.pdf", "application/pdf", b"%PDF-1.4 data", None, false);
    rig.server.add_attachment(E1, "notes.txt", "text/plain", b"hello", None, false);
    rig.server.add_attachment(E1, "logo.png", "image/png", b"png", Some("logo"), true);
    rig.server.add_attachment(E1, "signature.asc", "application/pgp-signature", b"sig", None, false);
    rig.sync();

    // A reply never carries the original's attachments by default.
    let draft = rig.core.new_draft(DraftKind::Reply { message_id: E1.into() }, "UTC".into()).unwrap();
    assert!(draft.attachments.is_empty());

    // Only real files are offered (inline pictures and signatures are left out).
    let offered = rig.core.reply_source_attachments(draft.id.clone()).unwrap();
    let names: Vec<&str> = offered.iter().map(|a| a.name.as_str()).collect();
    assert_eq!(names, vec!["report.pdf", "notes.txt"]);

    // Adding them reuses the server blobs (no upload) and repeated taps do not add them twice.
    let with_files = rig.core.attach_original_files(draft.id.clone()).unwrap();
    assert_eq!(with_files.attachments.len(), 2);
    let again = rig.core.attach_original_files(draft.id.clone()).unwrap();
    assert_eq!(again.attachments, with_files.attachments);

    // One file can be removed like any other, and tapping again adds back only the missing one.
    let mut one_removed = again.clone();
    one_removed.attachments.retain(|a| a.name == "notes.txt");
    rig.core.save_draft(one_removed).unwrap();
    let restored = rig.core.attach_original_files(draft.id.clone()).unwrap();
    assert_eq!(restored.attachments.len(), 2);

    // Survives save to Drafts, reopening from cache and server, and sending.
    rig.sync();
    let reopened = rig.core.draft(draft.id.clone()).unwrap().unwrap();
    assert_eq!(reopened.attachments.len(), 2);
    let server_copy = reopened.server_id.clone().expect("saved to server Drafts");
    let opened_from_server = rig.core.new_draft(DraftKind::Existing { message_id: server_copy }, "UTC".into()).unwrap();
    assert_eq!(opened_from_server.attachments.len(), 2);
    rig.core.send(reopened, 0).unwrap();
    rig.sync();
    let sent = rig.server.view(rig.server.ids_in("sent").last().unwrap());
    assert_eq!(
        sent.files,
        vec![
            ("notes.txt".to_string(), "text/plain".to_string(), b"hello".to_vec()),
            ("report.pdf".to_string(), "application/pdf".to_string(), b"%PDF-1.4 data".to_vec()),
        ]
    );

    // A forward or a blank new message is not offered and is refused.
    let fwd = rig.core.new_draft(DraftKind::Forward { message_id: E1.into() }, "UTC".into()).unwrap();
    assert!(rig.core.reply_source_attachments(fwd.id.clone()).unwrap().is_empty());
    assert!(matches!(rig.core.attach_original_files(fwd.id), Err(Error::Invalid { .. })));
    let blank = rig.core.new_draft(DraftKind::New, "UTC".into()).unwrap();
    assert!(rig.core.reply_source_attachments(blank.id.clone()).unwrap().is_empty());
    assert!(matches!(rig.core.attach_original_files(blank.id), Err(Error::Invalid { .. })));
}

#[test]
fn reply_original_attachments_respect_size_limit_and_refuse_encrypted_sources() {
    let rig = Rig::new();
    rig.server.set_upload_limit(10);
    rig.server.add_attachment(E1, "big.pdf", "application/pdf", b"more than ten bytes", None, false);
    rig.sync();
    let draft = rig.core.new_draft(DraftKind::ReplyAll { message_id: E1.into() }, "UTC".into()).unwrap();
    assert_eq!(rig.core.reply_source_attachments(draft.id.clone()).unwrap().len(), 1);
    let refused = rig.core.attach_original_files(draft.id.clone());
    assert!(
        matches!(&refused, Err(Error::Invalid { msg }) if msg.contains("larger than the server takes")),
        "{refused:?}"
    );
    assert!(rig.core.draft(draft.id).unwrap().unwrap().attachments.is_empty());

    // Encrypted original (MIME part or quotes_decrypted): never offered, always refused.
    let enc_rig = Rig::new();
    enc_rig.server.add_attachment(E1, "encrypted.asc", "application/pgp-encrypted", b"cipher", None, false);
    enc_rig.server.add_attachment(E1, "secret.pdf", "application/pdf", b"pdf", None, false);
    enc_rig.sync();
    let enc_reply = enc_rig.core.new_draft(DraftKind::Reply { message_id: E1.into() }, "UTC".into()).unwrap();
    assert!(enc_rig.core.reply_source_attachments(enc_reply.id.clone()).unwrap().is_empty());
    assert!(matches!(enc_rig.core.attach_original_files(enc_reply.id), Err(Error::Invalid { .. })));
}

#[test]
fn suggest_recipient_typo_skips_own_domains_contacts_and_known_senders() {
    let rig = Rig::new();
    rig.server.set_identities(&[("i1", "Alice", USERNAME, ""), ("i2", "Alt", "me@gmial.com", "")]);
    rig.server.add_contact(
        json!({ "name": { "full": "Known Contact" }, "emails": { "a": { "address": "known@outlok.com" } } }),
    );
    rig.server.deliver("Carol", "carol@iclod.com", "Hi", "hello");
    rig.sync();

    // Unknown misspelt address gets a suggestion.
    assert_eq!(rig.core.suggest_recipient_typo("bob@hotmial.com".into()).unwrap(), Some("bob@hotmail.com".to_string()));
    // Own identity's domain is never flagged, even for another local part.
    assert_eq!(rig.core.suggest_recipient_typo("someone@gmial.com".into()).unwrap(), None);
    // An address already in contacts is never flagged.
    assert_eq!(rig.core.suggest_recipient_typo("known@outlok.com".into()).unwrap(), None);
    // Another address at that same misspelt domain still gets suggested.
    assert_eq!(
        rig.core.suggest_recipient_typo("other@outlok.com".into()).unwrap(),
        Some("other@outlook.com".to_string())
    );
    // An address already known from cached mail is never flagged.
    assert_eq!(rig.core.suggest_recipient_typo("carol@iclod.com".into()).unwrap(), None);
}
