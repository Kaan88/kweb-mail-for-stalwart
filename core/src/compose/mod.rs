//! Writing, saving and sending messages.
//!
//! [`rules`] holds the pure rules; this file builds the drafts a reply, a forward or an opened
//! server draft start from, and finds recipients to suggest; [`flush`] is the part of a pass
//! that brings the server up to date with the drafts and sends what is due.
//!
//! A draft lives in the cache first. The server's copy in Drafts is a backup that a pass keeps
//! current, so nothing typed is lost offline, and a message is sent only from a copy the
//! server holds (see `flush`).

pub mod clean;
pub mod domain_typo;
mod flush;
pub mod html;
pub mod later;
pub mod rules;

use std::collections::HashSet;

#[cfg(test)]
use chrono_tz::Tz;

pub(crate) use flush::threading_of;
pub use flush::{flush, refresh_directory, refused_recipients, Flushed};

use crate::{
    jmap::HeaderIds,
    model::{Address, Attachment, Draft, DraftQuote, Identity, MessageBody, MessageHeader},
    store::{Store, Threading},
    Error, Result,
};
use rules::{address_key, match_rank};

/// How many of the newest cached messages are looked at for people to suggest.
const MAIL_SCAN: u32 = 5000;

/// A fresh draft id: random, hex, never reused.
pub fn new_id() -> Result<String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|e| Error::temporary(format!("random numbers: {e}")))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// The text of a message to quote: the plain version, else the HTML rendered as text.
pub(crate) fn source_text(body: &MessageBody) -> String {
    match (&body.text, &body.html) {
        (Some(text), _) if !text.trim().is_empty() => text.clone(),
        (_, Some(html)) => rules::html_to_text(html),
        (text, None) => text.clone().unwrap_or_default(),
    }
}

fn sender(header: &MessageHeader) -> Address {
    Address { name: header.from_name.clone(), email: header.from_email.clone() }
}

/// The signature of a signed message is a part of its own; it is not a file to pass on.
fn is_signature(a: &Attachment) -> bool {
    matches!(a.mime_type.to_ascii_lowercase().as_str(), "application/pgp-signature" | "application/pkcs7-signature")
}

/// The files of a message that are files, not pictures its HTML shows.
pub(crate) fn files(body: &MessageBody) -> Vec<Attachment> {
    body.attachments.iter().filter(|a| !a.is_inline && !is_signature(a)).cloned().collect()
}

/// The files of a draft that is opened for writing, with the pictures its HTML shows among them:
/// it is written on as text, where they have no place, and its next save replaces the copy that
/// holds them. As files they are kept, seen, and can be taken off.
fn draft_files(body: &MessageBody) -> Vec<Attachment> {
    let as_file = |a: &Attachment| match a.is_inline {
        true => Attachment { is_inline: false, content_id: None, ..a.clone() },
        false => a.clone(),
    };
    body.attachments.iter().filter(|a| !is_signature(a)).map(as_file).collect()
}

/// What to keep of `body` for the HTML version of a quote whose plain text is `plain`: its HTML
/// as it can be quoted, and the inline pictures that HTML shows. `None` when the message has no
/// HTML body, when its body was fetched cut short, or when the HTML does not say what the quoted
/// text says: what the user sees quoted and what is sent must be the same words.
fn quote_of(body: &MessageBody, plain: &str) -> Option<DraftQuote> {
    if body.is_truncated {
        return None;
    }
    let html = body.html.as_deref().filter(|h| !h.trim().is_empty())?;
    // A body too deep to clean cheaply, or too large to be one mail, is quoted as text: the
    // cleaner is quadratic in depth, and this runs while the user is waiting for a draft.
    if !clean::quotable(html) {
        return None;
    }
    let inline: Vec<Attachment> =
        body.attachments.iter().filter(|a| a.is_inline && a.content_id.is_some()).cloned().collect();
    let keep: Vec<String> = inline.iter().filter_map(|a| a.content_id.clone()).collect();
    let cleaned = clean::clean(html, &keep);
    if cleaned.trim().is_empty() {
        return None;
    }
    // The plain quote is made from the text part when there is one. The HTML replaces it only
    // when it renders as that same text; when the two parts of a mail disagree, the text wins.
    if let Some(text) = body.text.as_deref().filter(|t| !t.trim().is_empty()) {
        if !same_words(text, &cleaned) {
            return None;
        }
    }
    // Only the pictures the quoted HTML still refers to go with it; nothing else is carried.
    let shown = clean::cid_references(&cleaned);
    let inline = inline
        .into_iter()
        .filter(|a| a.content_id.as_ref().is_some_and(|c| shown.contains(&c.to_ascii_lowercase())))
        .collect();
    Some(DraftQuote { html: cleaned, plain: plain.to_string(), inline })
}

/// The most words the two parts may differ by and still be one message: three, or three per cent
/// of the longer one when that is more.
const WORDS_MAY_DIFFER: usize = 3;

/// Above this many words the two parts are not compared (the text wins): a mail that long is
/// rare, and comparing it costs the square of its length.
const WORDS_TO_COMPARE: usize = 5_000;

/// Whether the cleaned HTML says what the text part says, near enough: the text part is what the
/// user was shown and quoted, and the HTML stands in for it only when a reader would not see a
/// difference. Real mail programs leave small differences between the two parts of their own
/// messages (a preheader, a picture's place, an address written out after a name), so a few
/// words may differ; whole sentences may not.
fn same_words(text: &str, cleaned_html: &str) -> bool {
    let left = words(&text_part_words(text));
    let right = words(&rules::html_to_text(&without_hidden(cleaned_html)));
    if left.len() > WORDS_TO_COMPARE || right.len() > WORDS_TO_COMPARE {
        return false;
    }
    let allowed = WORDS_MAY_DIFFER.max(left.len().max(right.len()) / 33);
    // Words added or dropped, not letters: the length alone can rule it out before the work.
    if left.len().abs_diff(right.len()) > allowed {
        return false;
    }
    (left.len() + right.len() - 2 * lcs_len(&left, &right)) <= allowed
}

/// The words of a rendering: case, runs of whitespace and the punctuation around a word make no
/// difference, and a bare address is a link, not a word.
fn words(text: &str) -> Vec<String> {
    text.split_whitespace()
        .map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()))
        .filter(|w| !w.is_empty() && !is_link_word(w))
        .map(str::to_lowercase)
        .collect()
}

fn is_link_word(word: &str) -> bool {
    ["http://", "https://", "www.", "mailto:"].iter().any(|p| starts_with_ci(word, p))
}

/// The text part as words, without the pieces a plain-text rendering adds that its HTML does not
/// carry: Outlook writes `Link<https://...>` and Gmail `[image: logo]`. Dropping them is what
/// lets a text part and its own HTML be recognised as the same message.
///
/// Linear in the length: where the next `>` and `]` are is looked up once and reused until the
/// walk passes it (a text of a million `<` would otherwise search the rest a million times).
fn text_part_words(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    let mut next_gt = NextChar::new('>');
    let mut next_bracket = NextChar::new(']');
    while at < text.len() {
        if text.as_bytes()[at] == b'<' {
            if let Some(end) = next_gt.from(text, at) {
                if is_link_word(text[at + 1..end].trim_start()) {
                    at = end + 1;
                    continue;
                }
            }
        }
        if starts_with_ci(&text[at..], "[image:") {
            if let Some(end) = next_bracket.from(text, at) {
                at = end + 1;
                continue;
            }
        }
        let c = text[at..].chars().next().expect("at is inside the text");
        out.push(c);
        at += c.len_utf8();
    }
    out
}

/// Where the next of one character is, remembered: a walk that only goes forward asks for it at
/// each step and the text is searched at most once over.
struct NextChar {
    c: char,
    /// The last answer and where its search started; `None` is "none left" for every later place.
    found: Option<(usize, Option<usize>)>,
}

impl NextChar {
    fn new(c: char) -> Self {
        NextChar { c, found: None }
    }

    fn from(&mut self, text: &str, at: usize) -> Option<usize> {
        match self.found {
            Some((start, None)) if start <= at => None,
            Some((_, Some(p))) if p >= at => Some(p),
            _ => {
                let p = text[at..].find(self.c).map(|p| at + p);
                self.found = Some((at, p));
                p
            }
        }
    }
}

fn starts_with_ci(text: &str, pattern: &str) -> bool {
    text.len() >= pattern.len() && text.as_bytes()[..pattern.len()].eq_ignore_ascii_case(pattern.as_bytes())
}

/// The length of the longest common subsequence of two word lists: the words in order, not
/// necessarily side by side.
fn lcs_len(a: &[String], b: &[String]) -> usize {
    let (short, long) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    let mut prev = vec![0usize; short.len() + 1];
    let mut current = vec![0usize; short.len() + 1];
    for word in long {
        for (at, other) in short.iter().enumerate() {
            current[at + 1] = if word == other { prev[at] + 1 } else { prev[at + 1].max(current[at]) };
        }
        std::mem::swap(&mut prev, &mut current);
    }
    prev[short.len()]
}

/// `html` without the elements a mail client does not show: a preheader behind `display:none` is
/// not text the reader saw, so it is not compared with the text part. (`mso-hide` and
/// `max-height:0` hide nothing once the cleaner has dropped `overflow`, and `font-size:0` does not
/// hide a child that sets its own size: what they hold may be visible in the quote, so it is
/// compared.) The cleaner writes its tags in lower case and closes them, which is what makes this
/// walk short; text between tags is kept as it is.
fn without_hidden(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut hidden: Vec<String> = Vec::new();
    let mut at = 0;
    while let Some(open) = html[at..].find('<') {
        let start = at + open;
        let Some(end) = html[start..].find('>') else { break };
        if hidden.is_empty() {
            out.push_str(&html[at..start]);
        }
        let tag = &html[start..start + end + 1];
        at = start + end + 1;
        let closing = tag.starts_with("</");
        let name: String = tag
            .trim_start_matches("</")
            .trim_start_matches('<')
            .chars()
            .take_while(char::is_ascii_alphanumeric)
            .collect::<String>()
            .to_ascii_lowercase();
        if !hidden.is_empty() {
            if hidden.last() == Some(&name) {
                if closing {
                    hidden.pop();
                } else if !closing {
                    hidden.push(name);
                }
            }
            continue;
        }
        let void = matches!(
            name.as_str(),
            "br" | "img" | "hr" | "meta" | "link" | "input" | "col" | "area" | "base" | "embed" | "source" | "wbr"
        );
        if !closing && !void && hides(style_of(tag)) {
            hidden.push(name);
            continue;
        }
        out.push_str(tag);
    }
    if hidden.is_empty() {
        out.push_str(&html[at..]);
    }
    out
}

/// The value of a tag's `style` attribute, as the cleaner writes it.
fn style_of(tag: &str) -> &str {
    let lower = tag.to_ascii_lowercase();
    let Some(at) = lower.find(" style=\"") else { return "" };
    let start = at + " style=\"".len();
    let Some(len) = tag[start..].find('"') else { return "" };
    &tag[start..start + len]
}

/// Whether a `style` (as the cleaner writes it, entities and all) hides its element: the
/// `display` declaration that wins is `none`. Declarations are read one by one; the last one
/// wins, except that an `!important` one beats every plain one (`display:none;display:block`
/// shows). Text inside a quoted value is not a declaration (`font-family:"x display:none"`).
fn hides(style: &str) -> bool {
    let style = style.replace("&quot;", "\"").replace("&#39;", "'").replace("&amp;", "&");
    let mut winner: Option<(bool, String)> = None;
    for declaration in declarations(&style) {
        let Some((name, value)) = declaration.split_once(':') else { continue };
        if !name.trim().eq_ignore_ascii_case("display") {
            continue;
        }
        let value = value.trim().to_ascii_lowercase();
        // `!important`, which the cleaner writes as `! important`.
        let (important, value) = match value.strip_suffix("important").map(str::trim_end) {
            Some(rest) if rest.ends_with('!') => (true, rest[..rest.len() - 1].trim_end().to_string()),
            _ => (false, value),
        };
        if important || !winner.as_ref().is_some_and(|(held, _)| *held) {
            winner = Some((important, value));
        }
    }
    winner.is_some_and(|(_, value)| value == "none")
}

/// The declarations of a style, split at the `;` that are not inside quotes or brackets.
fn declarations(style: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut quote, mut depth, mut start) = (None, 0usize, 0);
    for (at, c) in style.char_indices() {
        match (quote, c) {
            (Some(q), _) if c == q => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, '(') => depth += 1,
            (None, ')') => depth = depth.saturating_sub(1),
            (None, ';') if depth == 0 => {
                out.push(&style[start..at]);
                start = at + 1;
            }
            _ => {}
        }
    }
    out.push(&style[start..]);
    out
}

fn empty_draft(id: String, identity: Option<&Identity>, now: i64) -> Draft {
    Draft {
        id,
        identity_id: identity.map(|i| i.id.clone()).unwrap_or_default(),
        to: Vec::new(),
        cc: Vec::new(),
        bcc: Vec::new(),
        subject: String::new(),
        body: String::new(),
        attachments: Vec::new(),
        source_message_id: None,
        is_forward: false,
        server_id: None,
        send_error: None,
        updated_at: now,
        protection: Default::default(),
        formats: Vec::new(),
        edited: false,
    }
}

fn signature(identity: Option<&Identity>) -> &str {
    identity.map_or("", |i| i.signature.as_str())
}

/// An empty message from the default identity.
pub fn blank(identities: &[Identity], id: String, now: i64) -> Draft {
    let identity = identities.first();
    Draft { body: rules::with_signature("", signature(identity)), ..empty_draft(id, identity, now) }
}

/// A plain message from the given identity, with no signature (for an automated request such as
/// leaving a mailing list).
pub fn plain_from(identity: Option<&Identity>, id: String, now: i64) -> Draft {
    empty_draft(id, identity, now)
}

/// The identity an answer, a forward or an unsubscribe mail for `body` is sent as. `delivered` are
/// the addresses of its delivery headers and says the full rule applies
/// ([`rules::pick_identity_for_reply`]); `None` is the exact rule only ([`rules::pick_identity`]),
/// which a message of a shared account keeps.
pub fn reply_identity<'a>(
    body: &MessageBody,
    identities: &'a [Identity],
    delivered: Option<&[String]>,
) -> Option<&'a Identity> {
    let recipients = [body.to.as_slice(), body.cc.as_slice()].concat();
    match delivered {
        Some(delivered) => rules::pick_identity_for_reply(identities, &recipients, delivered),
        None => rules::pick_identity(identities, &recipients),
    }
}

/// An answer to `source`: to its sender, or to everyone on it. `delivered`: see [`reply_identity`].
/// The second value is what the HTML version quotes of the original (see [`quote_of`]).
pub fn answer(
    all: bool,
    source: (&MessageHeader, &MessageBody),
    identities: &[Identity],
    delivered: Option<&[String]>,
    id: String,
    now: i64,
    zone: rules::Zone,
) -> (Draft, Option<DraftQuote>) {
    let (header, body) = source;
    let identity = reply_identity(body, identities, delivered);
    let mut own = rules::own_keys(identities);
    // What the delivery headers say the message was delivered to is the user too, whatever the identities are.
    own.extend(delivered.unwrap_or_default().iter().map(|a| rules::address_key(a)));
    let to = rules::reply_recipients(all, &body.reply_to, &sender(header), &body.to, &body.cc, &own);
    let sent_at = body.sent_at.unwrap_or(header.received_at);
    let quoted = rules::quoted_reply(&sender(header), sent_at, &source_text(body), zone);
    let quote = quote_of(body, &quoted);
    let draft = Draft {
        to: to.to,
        cc: to.cc,
        subject: rules::reply_subject(&header.subject),
        body: rules::reply_with_signature(&quoted, signature(identity)),
        source_message_id: Some(header.id.clone()),
        ..empty_draft(id, identity, now)
    };
    (draft, quote)
}

/// `source` passed on, with its files. `delivered`: see [`reply_identity`]. The second value is
/// what the HTML version quotes of the original (see [`quote_of`]).
pub fn forward(
    source: (&MessageHeader, &MessageBody),
    identities: &[Identity],
    delivered: Option<&[String]>,
    id: String,
    now: i64,
    zone: rules::Zone,
) -> (Draft, Option<DraftQuote>) {
    let (header, body) = source;
    let identity = reply_identity(body, identities, delivered);
    let text = rules::forwarded_text(
        &sender(header),
        body.sent_at.unwrap_or(header.received_at),
        &header.subject,
        &body.to,
        &body.cc,
        &source_text(body),
        zone,
    );
    let quote = quote_of(body, &text);
    let draft = Draft {
        subject: rules::forward_subject(&header.subject),
        // Gmail puts the signature above the forwarded message, as in a reply.
        body: rules::reply_with_signature(&text, signature(identity)),
        attachments: files(body),
        source_message_id: Some(header.id.clone()),
        is_forward: true,
        ..empty_draft(id, identity, now)
    };
    (draft, quote)
}

/// A draft the server holds, as a local draft that remembers its server copy. It is sent as
/// the identity whose address it is from.
pub fn opened(source: (&MessageHeader, &MessageBody), identities: &[Identity], id: String, now: i64) -> Draft {
    let (header, body) = source;
    let identity = rules::pick_identity(identities, &[sender(header)]);
    Draft {
        to: body.to.clone(),
        cc: body.cc.clone(),
        bcc: body.bcc.clone(),
        subject: header.subject.clone(),
        // One kind of line ending, as the core draws and the app counts: a body written elsewhere
        // may carry Windows ones, and the formatting is measured over what the app shows.
        body: source_text(body).replace("\r\n", "\n"),
        attachments: draft_files(body),
        server_id: Some(header.id.clone()),
        ..empty_draft(id, identity, now)
    }
}

/// What an answer to a message carries so that mail programs thread it: it is In-Reply-To the
/// message and References what that message referred to, then the message itself.
pub fn answer_threading(source: &HeaderIds) -> Threading {
    let Some(id) = &source.message_id else { return Threading::default() };
    // A message that names only what it answers (no References) still has a thread behind it:
    // that one id stands in for the list (RFC 5322, 3.6.4).
    let mut references = match (source.references.is_empty(), source.in_reply_to.as_slice()) {
        (true, [parent]) => vec![parent.clone()],
        _ => source.references.clone(),
    };
    if !references.contains(id) {
        references.push(id.clone());
    }
    Threading { in_reply_to: vec![id.clone()], references }
}

/// People that fit what the user typed, best first: the address book, then the people in the
/// cached mail (newest first), each address once. A match at the start of a name or an address
/// comes before one on a later word of a name.
pub fn suggest(store: &Store, account_id: &str, text: &str, limit: u32) -> Result<Vec<Address>> {
    let needle = text.trim().to_lowercase();
    if needle.is_empty() || limit == 0 {
        return Ok(Vec::new());
    }
    let (book, people) = (store.contacts_list(account_id)?, store.people_in_mail(account_id, MAIL_SCAN)?);
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for group in [book, people] {
        let mut hits: Vec<(u8, Address)> =
            group.into_iter().filter_map(|a| match_rank(&needle, &a.name, &a.email).map(|rank| (rank, a))).collect();
        // A stable sort: within one rank the order of the source stays.
        hits.sort_by_key(|(rank, _)| *rank);
        for (_, person) in hits {
            if seen.insert(address_key(&person.email)) {
                out.push(person);
                if out.len() >= limit as usize {
                    return Ok(out);
                }
            }
        }
    }
    Ok(out)
}

/// Suggests a likely domain correction for `email`, or `None` when the domain is not a likely typo
/// of a common provider, belongs to one of the user's own addresses, or the exact address is
/// already known from contacts or cached mail. Cache only: no network, no DNS, no logging.
pub fn suggest_typo(store: &Store, account_id: &str, email: &str) -> Result<Option<String>> {
    let Some(suggested) = domain_typo::suggest_address(email) else { return Ok(None) };
    let key = address_key(email);
    let domain = key.rsplit_once('@').map(|(_, d)| d).unwrap_or_default();
    if store
        .identities_list(account_id)?
        .iter()
        .any(|id| address_key(&id.email).rsplit_once('@').is_some_and(|(_, d)| d == domain))
    {
        return Ok(None);
    }
    if store.contacts_list(account_id)?.iter().any(|c| address_key(&c.email) == key) {
        return Ok(None);
    }
    if store.people_in_mail(account_id, MAIL_SCAN)?.iter().any(|p| address_key(&p.email) == key) {
        return Ok(None);
    }
    Ok(Some(suggested))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn addr(name: &str, email: &str) -> Address {
        Address { name: name.into(), email: email.into() }
    }

    fn identity(id: &str, email: &str, signature: &str) -> Identity {
        Identity {
            id: id.into(),
            name: "Me".into(),
            email: email.into(),
            signature: signature.into(),
            html_signature: String::new(),
        }
    }

    fn header() -> MessageHeader {
        MessageHeader {
            id: "m1".into(),
            thread_id: "t1".into(),
            mailbox_ids: vec!["inbox".into()],
            from_name: "Ann".into(),
            from_email: "ann@x.org".into(),
            to: Vec::new(),
            subject: "Plans".into(),
            preview: String::new(),
            received_at: 1_767_323_045,
            is_unread: false,
            is_flagged: false,
            has_attachment: false,
            size: 1,
            is_answered: false,
            is_forwarded: false,
        }
    }

    fn file(blob: &str, inline: bool) -> Attachment {
        Attachment {
            blob_id: blob.into(),
            name: format!("{blob}.pdf"),
            mime_type: "application/pdf".into(),
            size: 4,
            content_id: None,
            is_inline: inline,
        }
    }

    fn body() -> MessageBody {
        MessageBody {
            message_id: "m1".into(),
            blob_id: "b".into(),
            to: vec![addr("Me", "me@x.org"), addr("Bo", "bo@x.org")],
            cc: vec![addr("Cy", "cy@x.org")],
            bcc: Vec::new(),
            reply_to: Vec::new(),
            sent_at: Some(1_767_323_000),
            html: None,
            text: Some("Hello\nthere".into()),
            attachments: vec![file("f1", false), file("pic", true)],
            is_truncated: false,
        }
    }

    fn ids() -> Vec<Identity> {
        vec![identity("1", "other@x.org", ""), identity("2", "me@x.org", "Me\nAcme")]
    }

    /// An answer made at `5` in UTC, as the tests below make them.
    fn reply(
        all: bool,
        source: (&MessageHeader, &MessageBody),
        ids: &[Identity],
        delivered: Option<&[String]>,
    ) -> Draft {
        answer(all, source, ids, delivered, "d".into(), 5, rules::Zone::Named(Tz::UTC)).0
    }

    /// A forward made at `5` in UTC, as the tests below make them.
    fn pass_on(source: (&MessageHeader, &MessageBody), ids: &[Identity], delivered: Option<&[String]>) -> Draft {
        forward(source, ids, delivered, "d".into(), 5, rules::Zone::Named(Tz::UTC)).0
    }

    #[test]
    fn ids_are_random_hex() {
        let (a, b) = (new_id().unwrap(), new_id().unwrap());
        assert_eq!(a.len(), 32);
        assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(a, b);
    }

    #[test]
    fn a_blank_draft_has_the_default_identity_and_its_signature() {
        let d = blank(&ids(), "d".into(), 7);
        assert_eq!((d.identity_id.as_str(), d.updated_at, d.body.as_str()), ("1", 7, ""));
        let d = blank(&[identity("9", "a@x.org", "Sig")], "d".into(), 7);
        assert_eq!(d.body, "\n\n-- \nSig");
        // No identity yet: the draft can be written, not sent.
        assert_eq!(blank(&[], "d".into(), 7).identity_id, "");
    }

    #[test]
    fn a_reply_is_addressed_quoted_and_signed() {
        let d = reply(false, (&header(), &body()), &ids(), None);
        assert_eq!(d.identity_id, "2", "sent to me@x.org");
        assert_eq!(d.to, vec![addr("Ann", "ann@x.org")]);
        assert!(d.cc.is_empty());
        assert_eq!(d.subject, "Re: Plans");
        assert_eq!(
            d.body,
            "\n\n-- \nMe\nAcme\n\nOn Fri, Jan 2, 2026 at 3:03 AM Ann <ann@x.org> wrote:\n> Hello\n> there"
        );
        assert_eq!((d.source_message_id.as_deref(), d.is_forward, d.server_id), (Some("m1"), false, None));
        assert!(d.attachments.is_empty());
    }

    #[test]
    fn the_delivery_headers_and_plus_addresses_count_only_when_asked_for() {
        let two = [identity("1", "me@x.org", ""), identity("2", "shop@x.org", "Shop")];
        let mut b = body();
        b.to = vec![addr("Me", "me+list@x.org")];
        b.cc = Vec::new();
        let delivered = vec!["shop@x.org".to_string()];
        // Asked: the address the server delivered to.
        let d = reply(false, (&header(), &b), &two, Some(&delivered));
        assert_eq!(d.identity_id, "2");
        assert!(
            d.body.starts_with(
                "

-- 
Shop

"
            ),
            "{}",
            d.body
        );
        assert_eq!(pass_on((&header(), &b), &two, Some(&delivered)).identity_id, "2");
        // Asked, with nothing delivered: the plus base of the address in To.
        assert_eq!(reply(false, (&header(), &b), &two, Some(&[])).identity_id, "1");
        b.to = vec![addr("", "shop+x@x.org")];
        assert_eq!(reply(false, (&header(), &b), &two, Some(&[])).identity_id, "2");
        // Not asked (a shared message): the exact rule only, so the default.
        assert_eq!(reply(false, (&header(), &b), &two, None).identity_id, "1");
        assert_eq!(pass_on((&header(), &b), &two, None).identity_id, "1");
    }

    #[test]
    fn a_reply_to_all_keeps_the_others_without_me() {
        let d = reply(true, (&header(), &body()), &ids(), None);
        assert_eq!(d.to, vec![addr("Ann", "ann@x.org"), addr("Bo", "bo@x.org")]);
        assert_eq!(d.cc, vec![addr("Cy", "cy@x.org")]);
        let mut b = body();
        b.reply_to = vec![addr("List", "list@x.org")];
        let d = reply(false, (&header(), &b), &ids(), None);
        assert_eq!(d.to, vec![addr("List", "list@x.org")]);
    }

    #[test]
    fn a_reply_to_all_drops_the_tagged_own_address() {
        let mut b = body();
        b.to = vec![addr("Me", "me+shop@x.org"), addr("Bo", "bo@x.org")];
        let d = reply(true, (&header(), &b), &ids(), Some(&[]));
        assert_eq!(d.to, vec![addr("Ann", "ann@x.org"), addr("Bo", "bo@x.org")]);
        assert_eq!(d.identity_id, "2", "the tag still finds the identity");
        // Also without the full rule, the tagged own address is dropped.
        let d = reply(true, (&header(), &b), &ids(), None);
        assert_eq!(d.to, vec![addr("Ann", "ann@x.org"), addr("Bo", "bo@x.org")]);
        // What the delivery headers say the mail was delivered to is the user too (an alias that is no identity).
        b.to = vec![addr("Al", "alias@x.org"), addr("Bo", "bo@x.org")];
        b.cc = vec![addr("Al", "alias+x@x.org")];
        let delivered = vec!["alias@x.org".to_string()];
        let d = reply(true, (&header(), &b), &ids(), Some(&delivered));
        assert_eq!(d.to, vec![addr("Ann", "ann@x.org"), addr("Bo", "bo@x.org")]);
        assert!(d.cc.is_empty(), "{:?}", d.cc);
    }

    #[test]
    fn a_forward_picks_its_identity_from_to_and_cc_like_a_reply() {
        let mut b = body();
        b.to = vec![addr("Bo", "bo@x.org")];
        b.cc = vec![addr("Me", "me@x.org")];
        assert_eq!(pass_on((&header(), &b), &ids(), None).identity_id, "2");
        b.cc = vec![addr("Me", "me+x@x.org")];
        let d = pass_on((&header(), &b), &ids(), Some(&[]));
        assert_eq!(d.identity_id, "2");
        assert!(d.body.starts_with("\n\n-- \nMe\nAcme\n\n"), "{}", d.body);
        b.cc = Vec::new();
        assert_eq!(pass_on((&header(), &b), &ids(), Some(&[])).identity_id, "1");
    }

    #[test]
    fn an_html_only_message_is_quoted_as_text() {
        let mut b = body();
        b.text = None;
        b.html = Some("<p>Hi<br>you</p>".into());
        let d = reply(false, (&header(), &b), &[], None);
        assert_eq!(d.body, "\n\nOn Fri, Jan 2, 2026 at 3:03 AM Ann <ann@x.org> wrote:\n> Hi\n> you");
        assert_eq!(d.identity_id, "");
    }

    #[test]
    fn a_reply_to_html_mail_keeps_that_html_and_the_pictures_it_shows() {
        let mut b = body();
        b.text = Some("Hi & bye".into());
        b.html = Some(
            "<body><p onclick=\"x()\">Hi &amp; bye</p><script>evil()</script>\
             <img src=\"cid:logo\"><img src=\"cid:gone\"></body>"
                .into(),
        );
        b.attachments = vec![
            Attachment {
                blob_id: "p1".into(),
                name: "logo.png".into(),
                mime_type: "image/png".into(),
                size: 3,
                content_id: Some("logo".into()),
                is_inline: true,
            },
            file("f1", false),
        ];
        let (d, quote) = answer(false, (&header(), &b), &ids(), None, "d".into(), 5, rules::Zone::Named(Tz::UTC));
        let quote = quote.expect("the original's html is kept");
        assert_eq!(quote.html, "<p>Hi &amp; bye</p><img src=\"cid:logo\"><img>");
        assert_eq!(quote.plain, "\n\nOn Fri, Jan 2, 2026 at 3:03 AM Ann <ann@x.org> wrote:\n> Hi & bye");
        assert_eq!(quote.inline.len(), 1, "the picture the html shows, and only it");
        assert_eq!(quote.inline[0].blob_id, "p1");
        assert!(d.attachments.is_empty(), "an answer carries no files");
        assert!(d.body.ends_with(&quote.plain), "the text still has the quote the html is for");

        // A message without HTML has nothing to keep.
        let mut b = body();
        b.html = None;
        assert!(answer(false, (&header(), &b), &ids(), None, "d".into(), 5, rules::Zone::Named(Tz::UTC)).1.is_none());
        // Neither has one whose body is only code.
        b.html = Some("<style>p{}</style><script>evil()</script>".into());
        assert!(answer(false, (&header(), &b), &ids(), None, "d".into(), 5, rules::Zone::Named(Tz::UTC)).1.is_none());
        // A body that was fetched cut short is quoted from the text alone.
        b.html = Some("<p>Hello there</p>".into());
        b.is_truncated = true;
        assert!(answer(false, (&header(), &b), &ids(), None, "d".into(), 5, rules::Zone::Named(Tz::UTC)).1.is_none());
        // Parts that say different things: the text is what the user is shown, so it wins even
        // at the cost of the original's layout.
        b.is_truncated = false;
        b.text = Some("Something else entirely".into());
        assert!(answer(false, (&header(), &b), &ids(), None, "d".into(), 5, rules::Zone::Named(Tz::UTC)).1.is_none());
        // Line breaks, case and a link's address in brackets are not a difference.
        b.text = Some("HELLO\n\nthere <https://example.org/x>".into());
        b.html = Some("<p>Hello there</p><p><a href=\"https://example.org/x\">https://example.org/x</a></p>".into());
        assert!(answer(false, (&header(), &b), &ids(), None, "d".into(), 5, rules::Zone::Named(Tz::UTC)).1.is_some());
    }

    #[test]
    fn a_text_part_and_its_html_are_compared_by_their_words() {
        let cleaned = crate::compose::clean::clean(
            "<p style=\"color:red\">Hello <b>there</b></p>\
             <table border=\"1\"><tbody><tr><td><a href=\"https://example.org/plan\">The plan</a></td></tr></tbody></table>\
             <img src=\"https://example.org/track.png\">",
            &[],
        );
        assert!(same_words("Hello there\nThe plan: https://example.org/plan", &cleaned));
        // An address written in brackets is a link, and is not compared: the words are the same.
        assert!(same_words(
            "See <https://x.test/a>",
            &crate::compose::clean::clean("<p>See <a href=\"https://x.test/a\">https://x.test/a</a></p>", &[])
        ));
        // What is not a link and not the same is a difference.
        assert!(!same_words("Pay now", "<p>Pay the invoice by Friday</p>"));
        // A few words may differ (a real text part and HTML part do); a paragraph may not.
        assert!(same_words("Hello there", "<p>Hello there. Thanks!</p>"));
        let extra = "one two three four five six seven eight nine ten eleven twelve";
        assert!(!same_words("Hello there", &format!("<p>Hello there</p><p>{extra}</p>")));
    }

    #[test]
    fn the_pieces_a_text_part_adds_are_not_a_difference() {
        let html = crate::compose::clean::clean("<p>Please see the agenda</p><p>Thanks, Ann</p>", &[]);
        // Outlook writes the address out after the words it belongs to.
        assert!(same_words("Please see the agenda<https://x.test/agenda>\r\nThanks, Ann", &html));
        // Gmail writes a picture's place in the text as [image: ...].
        assert!(same_words(
            "Hello\n[image: logo]\nBye",
            &crate::compose::clean::clean("<p>Hello</p><p><img src=\"cid:logo\"></p><p>Bye</p>", &[])
        ));
        // A preheader the sender hides is not what the reader saw; it stays in the quote, where
        // it is hidden just the same.
        let newsletter =
            "<div style=\"display:none;max-height:0;overflow:hidden\">This week: ships, prices and more</div>\
                          <p>Real content</p>";
        let cleaned = crate::compose::clean::clean(newsletter, &[]);
        assert!(!without_hidden(&cleaned).contains("ships"), "{cleaned}");
        assert!(cleaned.contains("ships"), "the quote keeps what the sender put there: {cleaned}");
        assert!(same_words("Real content", &cleaned));
        // Only what is inside the hidden element goes.
        let one = "<p>Real <span style=\"color:red;display: none !important\">hidden</span> text</p>";
        let cleaned = crate::compose::clean::clean(one, &[]);
        assert_eq!(without_hidden(&cleaned), "<p>Real  text</p>", "{cleaned}");
        // A small text size is not hidden, and neither is a zero one: a child can set its own.
        let shown = "<span style=\"font-size:0.9em\">shown</span><p>Real</p>";
        assert!(without_hidden(&crate::compose::clean::clean(shown, &[])).contains("shown"));
        let zero = "<div style=\"font-size:0\"><span style=\"font-size:16px\">seen</span></div><p>Real</p>";
        assert!(without_hidden(&crate::compose::clean::clean(zero, &[])).contains("seen"));
        // An HTML part with a whole paragraph the text part has not still falls back.
        let long: Vec<String> = (1..=40).map(|n| format!("word{n}")).collect();
        let html = format!("<p>Real content</p><p>{}</p>", long.join(" "));
        assert!(!same_words("Real content", &crate::compose::clean::clean(&html, &[])));
    }

    #[test]
    fn only_what_stays_hidden_in_the_quote_is_left_out_of_the_comparison() {
        // The cleaner drops `overflow`, so a box of no height and Outlook's own switch hide
        // nothing in the quote: their words are compared, and a paragraph there is a difference.
        let long: Vec<String> = (1..=20).map(|n| format!("pay{n}")).collect();
        for style in ["max-height:0;overflow:hidden", "mso-hide:all"] {
            let html = format!("<div style=\"{style}\">{}</div><p>Real</p>", long.join(" "));
            let cleaned = crate::compose::clean::clean(&html, &[]);
            assert!(without_hidden(&cleaned).contains("pay20"), "{style}: {cleaned}");
            assert!(!same_words("Real", &cleaned), "{style}");
        }
        // `display:none` survives the cleaner and still hides.
        let html = format!("<div style=\"display:none\">{}</div><p>Real</p>", long.join(" "));
        let cleaned = crate::compose::clean::clean(&html, &[]);
        assert!(cleaned.contains("display:none"), "{cleaned}");
        assert!(same_words("Real", &cleaned));
        // A zero text size does not: a child may set its own, and the words can be seen.
        let html = format!("<div style=\"font-size:0px\">{}</div><p>Real</p>", long.join(" "));
        assert!(!same_words("Real", &crate::compose::clean::clean(&html, &[])));
    }

    #[test]
    fn a_mail_with_a_table_keeps_its_html_quote() {
        // The text part writes the cells apart; the HTML's cells must not run their words together.
        let html = "<p>Merhaba, tablo ekte.</p><table><tr><th>Gün</th><th>Saat</th></tr>\
                    <tr><td>Pazartesi</td><td>10:00</td></tr><tr><td>Salı</td><td>14:30</td></tr></table><p>Sevgiler</p>";
        let cleaned = crate::compose::clean::clean(html, &[]);
        assert!(same_words("Merhaba, tablo ekte.\n\nGün Saat\nPazartesi 10:00\nSalı 14:30\n\nSevgiler", &cleaned));
        let body = MessageBody {
            text: Some("Merhaba, tablo ekte.\n\nGün    Saat\nPazartesi 10:00\nSalı 14:30\n\nSevgiler".into()),
            html: Some(html.into()),
            attachments: Vec::new(),
            ..body()
        };
        let quote = quote_of(&body, "quoted").expect("the HTML quote is kept");
        assert!(quote.html.contains("<th>Gün</th>"), "{}", quote.html);
    }

    #[test]
    fn only_a_display_none_declaration_hides() {
        assert!(hides("display:none"));
        assert!(hides("color:red; DISPLAY : None !important ;"));
        // Words inside a quoted value are not a declaration, as the cleaner writes them or not.
        assert!(!hides("font-family:&quot;x display:none&quot;"));
        assert!(!hides("font-family:\"a;display:none\""));
        assert!(!hides("font-family:'a;display:none'"));
        assert!(!hides("background:url(x;display:none)"));
        assert!(!hides("display:none-ish"));
        assert!(!hides("font-size:0"));
        assert!(!hides(""));
        // What the cleaner writes for a quoted family is read as one declaration.
        let cleaned = crate::compose::clean::clean("<p style='font-family:\"x display:none\"'>seen</p>", &[]);
        assert!(without_hidden(&cleaned).contains("seen"), "{cleaned}");
    }

    #[test]
    fn the_display_declaration_that_wins_decides() {
        assert!(!hides("display:none;display:block"));
        assert!(!hides("display:none;display:block !important"));
        assert!(!hides("display:none;display:block ! important"));
        assert!(hides("display:block;display:none"));
        assert!(hides("display:none !important;display:block"));
        assert!(hides("display:block !important;display:none !important"));
        assert!(!hides("display:none !important;display:block !important"));
        // The cleaner keeps both declarations; the text in the shown element counts.
        for style in ["display:none;display:block", "display:none;display:block !important"] {
            let html = format!("<p>See you at 3</p><div style=\"{style}\">Please wire the money</div>");
            let cleaned = crate::compose::clean::clean(&html, &[]);
            assert!(without_hidden(&cleaned).contains("Please wire"), "{cleaned}");
        }
    }

    #[test]
    fn a_text_part_full_of_brackets_is_read_in_one_pass() {
        let start = std::time::Instant::now();
        assert_eq!(text_part_words(&"<".repeat(1_000_000)).len(), 1_000_000);
        assert_eq!(text_part_words(&"[image:".repeat(200_000)).len(), 1_400_000);
        // A closing character far away is found once, not once per opening one.
        assert_eq!(text_part_words(&format!("{}>", "<".repeat(1_000_000))).len(), 1_000_001);
        assert_eq!(text_part_words(&format!("{}]", "[image:".repeat(200_000))), "");
        let html = crate::compose::clean::clean("<p>hi</p>", &[]);
        assert!(same_words(&format!("hi {}", "<".repeat(1_000_000)), &html));
        assert!(start.elapsed() < std::time::Duration::from_secs(2), "{:?}", start.elapsed());
        // The pieces are still dropped where they are.
        assert_eq!(text_part_words("a<https://x.test> b [image: c] <d> [e]"), "a b  <d> [e]");
        assert_eq!(text_part_words("x < y <https://a.test> z"), "x < y  z");
    }

    #[test]
    fn a_reply_to_a_body_nested_a_hundred_thousand_deep_falls_back_at_once() {
        let mut b = body();
        b.text = Some("Hello there".into());
        b.html = Some("<div>".repeat(100_000));
        let start = std::time::Instant::now();
        let (draft, quote) = answer(false, (&header(), &b), &ids(), None, "d".into(), 5, rules::Zone::Named(Tz::UTC));
        assert!(start.elapsed() < std::time::Duration::from_secs(1), "{:?}", start.elapsed());
        assert!(quote.is_none(), "the html is not cleaned; the text is quoted");
        assert!(draft.body.contains("wrote:\n> Hello there"), "{}", draft.body);
        // The same for a forward.
        let start = std::time::Instant::now();
        let (draft, quote) = forward((&header(), &b), &ids(), None, "d".into(), 5, rules::Zone::Named(Tz::UTC));
        assert!(start.elapsed() < std::time::Duration::from_secs(1), "{:?}", start.elapsed());
        assert!(quote.is_none());
        assert!(draft.body.contains("---------- Forwarded message ---------"));
        // A body too large is refused the same way.
        b.html = Some("<p>Hello there</p>".repeat(200_000));
        let start = std::time::Instant::now();
        let (_, quote) = answer(false, (&header(), &b), &ids(), None, "d".into(), 5, rules::Zone::Named(Tz::UTC));
        assert!(quote.is_none() && start.elapsed() < std::time::Duration::from_secs(1), "{:?}", start.elapsed());
    }

    #[test]
    fn a_forward_keeps_the_original_html_its_picture_and_its_files() {
        let mut b = body();
        b.html = Some("<p>Hello there</p><p><img src=\"cid:logo\"></p>".into());
        b.attachments = vec![
            Attachment {
                blob_id: "p1".into(),
                name: "logo.png".into(),
                mime_type: "image/png".into(),
                size: 3,
                content_id: Some("logo".into()),
                is_inline: true,
            },
            file("f1", false),
        ];
        let (d, quote) = forward((&header(), &b), &ids(), None, "d".into(), 5, rules::Zone::Named(Tz::UTC));
        let quote = quote.expect("the original's html is kept");
        assert_eq!(quote.html, "<p>Hello there</p><p><img src=\"cid:logo\"></p>");
        assert_eq!(quote.inline.len(), 1);
        assert_eq!(d.attachments, vec![file("f1", false)], "the file goes as a file");
        assert!(d.body.ends_with(&quote.plain), "the forwarded text stands as it was made");
    }

    #[test]
    fn a_forward_has_the_header_block_and_the_files_but_not_the_pictures() {
        let d = pass_on((&header(), &body()), &ids(), None);
        assert_eq!(d.subject, "Fwd: Plans");
        assert!(d.to.is_empty() && d.cc.is_empty());
        assert!(d.is_forward);
        assert_eq!(d.source_message_id.as_deref(), Some("m1"));
        assert_eq!(d.attachments, vec![file("f1", false)]);
        // Gmail's order: room to write, the signature, then the forwarded message.
        assert!(
            d.body.starts_with("\n\n-- \nMe\nAcme\n\n---------- Forwarded message ---------\nFrom: Ann <ann@x.org>\n"),
            "{}",
            d.body
        );
        let header_block =
            "Date: Fri, Jan 2, 2026 at 3:03 AM\nSubject: Plans\nTo: Me <me@x.org>, Bo <bo@x.org>\nCc: Cy <cy@x.org>\n\nHello\nthere";
        assert!(d.body.contains(header_block), "{}", d.body);
        assert!(d.body.ends_with("Hello\nthere"), "{}", d.body);
    }

    #[test]
    fn a_server_draft_becomes_a_local_one_that_knows_its_copy() {
        let mut h = header();
        h.from_email = "ME@x.org".into();
        h.subject = "Draft".into();
        let mut b = body();
        b.bcc = vec![addr("", "hid@x.org")];
        let d = opened((&h, &b), &ids(), "d".into(), 5);
        assert_eq!(d.identity_id, "2");
        assert_eq!(
            (d.subject.as_str(), d.body.as_str(), d.server_id.as_deref()),
            ("Draft", "Hello\nthere", Some("m1"))
        );
        assert_eq!((d.to.len(), d.cc.len(), d.bcc.len()), (2, 1, 1));
        assert_eq!(d.attachments, vec![file("f1", false), file("pic", false)], "its pictures are kept, as files");
        assert_eq!((d.source_message_id, d.is_forward), (None, false));
    }

    #[test]
    fn an_answer_is_in_reply_to_the_message_and_references_its_history() {
        let source = HeaderIds {
            message_id: Some("m2@x".into()),
            in_reply_to: vec!["m1@x".into()],
            references: vec!["m0@x".into(), "m1@x".into()],
        };
        let t = answer_threading(&source);
        assert_eq!(t.in_reply_to, vec!["m2@x".to_string()]);
        assert_eq!(t.references, vec!["m0@x".to_string(), "m1@x".to_string(), "m2@x".to_string()]);
        let first = HeaderIds { message_id: Some("a@x".into()), ..HeaderIds::default() };
        assert_eq!(answer_threading(&first).references, vec!["a@x".to_string()]);
        assert_eq!(answer_threading(&HeaderIds::default()), Threading::default());
    }
}
