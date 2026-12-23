//! The rules of writing a message that need no network and no cache: subjects, who a reply
//! goes to, which identity answers, the quoted text, the forward header, checking addresses and
//! matching what the user types against known people. All of it is pure, so it is tested here.

use std::collections::HashSet;

use chrono::{Datelike, Timelike};
use chrono_tz::Tz;

use crate::model::{Address, Draft, Identity};
use crate::{Error, Result};

/// The signature goes after this line (note the trailing space: it is what mail programs
/// recognise).
const SIGNATURE_SEPARATOR: &str = "-- ";

/// The words a subject carries before a reply or a forward, as they are folded for comparison.
/// A one- or two-letter word that means something in some language ("R", "TR", "Tr") is not one:
/// stripping it would change the subject's meaning.
const REPLY_WORDS: [&str; 11] = ["re", "aw", "sv", "vs", "antw", "ynt", "cevap", "rif", "odp", "res", "atb"];
const FORWARD_WORDS: [&str; 4] = ["fwd", "fw", "wg", "ilt"];

/// Which of the two a prefix marks.
#[derive(Clone, Copy, PartialEq)]
enum Prefix {
    Reply,
    Forward,
}

/// A character of a prefix word, folded the way subjects are compared.
fn fold(c: char) -> char {
    match c {
        // Turkish İ and I are both "i" in a subject.
        'İ' | 'I' | 'ı' | 'i' => 'i',
        c => c.to_ascii_lowercase(),
    }
}

/// The prefix at the very start of `subject`: its length in bytes and its kind. A word without a
/// colon is no prefix; a count in brackets or parentheses may stand before the colon.
fn prefix_at(subject: &str) -> Option<(usize, Prefix)> {
    let mut end = 0;
    for (offset, c) in subject.char_indices() {
        if !c.is_alphabetic() {
            break;
        }
        end = offset + c.len_utf8();
    }
    if end == 0 {
        return None;
    }
    let word: String = subject[..end].chars().map(fold).collect();
    let kind = if REPLY_WORDS.contains(&word.as_str()) {
        Prefix::Reply
    } else if FORWARD_WORDS.contains(&word.as_str()) {
        Prefix::Forward
    } else {
        return None;
    };
    let bytes = subject.as_bytes();
    let mut at = end;
    // A space before the colon is as good as none: "RE : x" is a reply.
    while bytes.get(at) == Some(&b' ') {
        at += 1;
    }
    if let Some(&open) = bytes.get(at).filter(|b| **b == b'[' || **b == b'(') {
        let close = if open == b'[' { b']' } else { b')' };
        let mut digit = at + 1;
        while bytes.get(digit).is_some_and(u8::is_ascii_digit) {
            digit += 1;
        }
        if digit == at + 1 || bytes.get(digit) != Some(&close) {
            return None;
        }
        at = digit + 1;
        while bytes.get(at) == Some(&b' ') {
            at += 1;
        }
    }
    // A colon, as a keyboard writes it or as a full-width one.
    if subject[at..].starts_with(':') {
        at += 1;
    } else if subject[at..].starts_with('\u{ff1a}') {
        at += '\u{ff1a}'.len_utf8();
    } else {
        return None;
    }
    // The spaces after the colon belong to the prefix.
    while subject[at..].starts_with(' ') {
        at += 1;
    }
    Some((at, kind))
}

/// The subject without the run of prefixes of the kinds taken. A reply takes only reply prefixes
/// (a forward after it stays: "Fwd: x" becomes "Re: Fwd: x"), a forward only forward ones (the
/// replies stay: "Re: x" becomes "Fwd: Re: x").
fn without_prefixes(subject: &str, taking: Prefix) -> &str {
    let mut rest = subject.trim_start();
    while let Some((len, kind)) = prefix_at(rest) {
        if kind != taking {
            break;
        }
        rest = &rest[len..];
    }
    rest
}

fn prefixed(prefix: &str, subject: &str) -> String {
    format!("{prefix} {subject}").trim_end().to_string()
}

/// "Re: " before the subject, with the run of reply prefixes it had taken off, as Gmail and
/// Outlook write it: "AW: Termin" becomes "Re: Termin", and "Fwd: x" becomes "Re: Fwd: x".
pub fn reply_subject(subject: &str) -> String {
    prefixed("Re:", without_prefixes(subject, Prefix::Reply))
}

/// "Fwd: " before the subject, with its forward prefixes taken off and any reply prefixes kept:
/// "Re: x" becomes "Fwd: Re: x", and "Fwd: Fw: x" becomes "Fwd: x".
pub fn forward_subject(subject: &str) -> String {
    prefixed("Fwd:", without_prefixes(subject, Prefix::Forward))
}

/// The key two spellings of one address share.
pub fn address_key(email: &str) -> String {
    email.trim().to_lowercase()
}

/// The addresses of the user's identities, as [`address_key`]s.
pub fn own_keys(identities: &[Identity]) -> HashSet<String> {
    identities.iter().map(|i| address_key(&i.email)).collect()
}

/// Whether `email` is one of the user's own addresses (`own`, see [`own_keys`]): exactly, or as
/// a plus-tagged form of one.
pub fn is_own(own: &HashSet<String>, email: &str) -> bool {
    own.contains(&address_key(email)) || plus_base(email).is_some_and(|base| own.contains(&base))
}

/// `list` without the user's own addresses.
fn without_own(list: &[Address], own: &HashSet<String>) -> Vec<Address> {
    list.iter().filter(|a| !is_own(own, &a.email)).cloned().collect()
}

/// The first of each address (without regard to case) among `list` that is not in `skip`; the
/// ones taken are added to `skip`, so a later list leaves them out. Entries without an address
/// are dropped.
fn take_new(list: &[Address], skip: &mut HashSet<String>) -> Vec<Address> {
    let mut out = Vec::new();
    for a in list {
        let key = address_key(&a.email);
        if !key.is_empty() && skip.insert(key) {
            out.push(a.clone());
        }
    }
    out
}

/// Who an answer goes to, and who is copied.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Recipients {
    pub to: Vec<Address>,
    pub cc: Vec<Address>,
}

/// The recipients of a reply. `Reply` goes to the Reply-To address, else the sender. `ReplyAll`
/// adds the source's To (to the To list) and Cc (to the Cc list); in a reply to everyone the
/// user's own addresses (`own`) are left out and every address appears once.
///
/// A plain reply to a message the user wrote himself would go to himself: it goes to the
/// people that message was sent to instead. A note to oneself has nobody else on it: then the
/// reply does go to the sender, since a reply with no recipient at all helps nobody.
pub fn reply_recipients(
    all: bool,
    reply_to: &[Address],
    from: &Address,
    to: &[Address],
    cc: &[Address],
    own: &HashSet<String>,
) -> Recipients {
    let sender = std::slice::from_ref(from);
    let primary = if reply_to.is_empty() { sender } else { reply_to };
    if !all {
        let mut seen = HashSet::new();
        let targets = take_new(primary, &mut seen);
        if targets.iter().all(|a| is_own(own, &a.email)) {
            let others = take_new(&without_own(to, own), &mut HashSet::new());
            if !others.is_empty() {
                return Recipients { to: others, cc: Vec::new() };
            }
        }
        return Recipients { to: targets, cc: Vec::new() };
    }
    let mut seen = HashSet::new();
    let main = take_new(&without_own(primary, own), &mut seen);
    let more = take_new(&without_own(to, own), &mut seen);
    let cc = take_new(&without_own(cc, own), &mut seen);
    if main.is_empty() && more.is_empty() && cc.is_empty() {
        // Everyone on it is the user: still better addressed than empty.
        return Recipients { to: take_new(primary, &mut HashSet::new()), cc };
    }
    Recipients { to: [main, more].concat(), cc }
}

/// The identity a reply or a forward is sent as: the first one the source was sent to (in the
/// order of its To and Cc recipients), else one whose address the source was sent to with a plus
/// tag (`me+shop@` for `me@`), else the first identity. The delivery headers are not looked at:
/// the cache does not hold them.
pub fn pick_identity<'a>(identities: &'a [Identity], source_recipients: &[Address]) -> Option<&'a Identity> {
    exact_identity(identities, source_recipients.iter().map(|r| r.email.as_str())).or_else(|| identities.first())
}

/// The identity of the first of `addresses` (in their order) that is exactly the address of an
/// identity, without regard to case.
fn exact_identity<'a, 'b>(
    identities: &'a [Identity],
    addresses: impl IntoIterator<Item = &'b str>,
) -> Option<&'a Identity> {
    addresses.into_iter().find_map(|a| {
        let key = address_key(a);
        identities.iter().find(|i| address_key(&i.email) == key)
    })
}

/// `name@domain` for `name+tag@domain`; `None` for an address with no tag (or with nothing before
/// the plus sign, which is not a tag on a name).
pub fn plus_base(email: &str) -> Option<String> {
    let key = address_key(email);
    let (local, domain) = key.rsplit_once('@')?;
    let (name, tag) = local.split_once('+')?;
    (!name.is_empty() && !tag.is_empty() && !domain.is_empty()).then(|| format!("{name}@{domain}"))
}

/// The addresses in the text of delivery headers (`Delivered-To`, `X-Original-To`,
/// `Envelope-To`): `a@b`, `<a@b>` or `Name <a@b>`, a list of them separated by commas. Texts
/// with no address are dropped; the order is kept.
pub fn delivery_addresses(texts: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for text in texts {
        for part in text.split(',') {
            let part = part.trim();
            let inner = match (part.rfind('<'), part.rfind('>')) {
                (Some(open), Some(close)) if open < close => part[open + 1..close].trim(),
                _ => part,
            };
            if inner.contains('@') && !inner.contains(char::is_whitespace) {
                out.push(inner.to_string());
            }
        }
    }
    out
}

/// Whether the source's recipients already say which identity answers (an exact match in To or
/// Cc). When they do, the delivery headers need not be fetched.
pub fn is_sent_to_an_identity(identities: &[Identity], source_recipients: &[Address]) -> bool {
    exact_identity(identities, source_recipients.iter().map(|r| r.email.as_str())).is_some()
}

/// The identity a reply or forward is sent as. In this order: an identity that is exactly an
/// address in To or Cc (as [`pick_identity`]); one that is exactly an address the server
/// delivered the message to (`delivered`, the delivery headers, newest first), also as a
/// `name+tag@domain` base; one that is the base of a `name+tag@domain` in To or Cc (the identity
/// keeps its own address, the tag is not sent from); else the first identity.
///
/// Never an address that is not one of `identities`: the server would refuse to send as it.
pub fn pick_identity_for_reply<'a>(
    identities: &'a [Identity],
    source_recipients: &[Address],
    delivered: &[String],
) -> Option<&'a Identity> {
    matching_identity(identities, source_recipients, delivered).or_else(|| identities.first())
}

/// The identity the message was written to, chosen as [`pick_identity_for_reply`] does, or `None`
/// when it came to an address that is none of them.
pub fn matching_identity<'a>(
    identities: &'a [Identity],
    source_recipients: &[Address],
    delivered: &[String],
) -> Option<&'a Identity> {
    let to_cc = || source_recipients.iter().map(|r| r.email.as_str());
    exact_identity(identities, to_cc())
        .or_else(|| exact_identity(identities, delivered.iter().map(String::as_str)))
        .or_else(|| {
            let bases: Vec<String> = delivered.iter().filter_map(|a| plus_base(a)).collect();
            exact_identity(identities, bases.iter().map(String::as_str))
        })
        .or_else(|| {
            let bases: Vec<String> = to_cc().filter_map(plus_base).collect();
            exact_identity(identities, bases.iter().map(String::as_str))
        })
}

/// `Name <address>`, or the address alone when there is no name. Line breaks cannot get in.
pub fn address_text(a: &Address) -> String {
    let flat = |s: &str| s.replace(['\r', '\n'], " ");
    if a.name.trim().is_empty() {
        flat(&a.email)
    } else {
        format!("{} <{}>", flat(a.name.trim()), flat(&a.email))
    }
}

/// The text of a reply: room to write above, the line that says whose words follow, then those
/// words with every line marked. The line is Gmail's: the moment of the original in the reader's
/// zone, then who wrote it.
pub fn quoted_reply(from: &Address, sent_at: i64, text: &str, zone: Zone) -> String {
    let attribution = format!("On {} {} wrote:", gmail_date_time(sent_at, zone), address_text(from));
    let text = text.replace("\r\n", "\n");
    let text = text.trim_end_matches('\n');
    if text.is_empty() {
        return format!("\n\n{attribution}");
    }
    let quoted: Vec<String> = text.lines().map(|line| format!("> {line}")).collect();
    format!("\n\n{attribution}\n{}", quoted.join("\n"))
}

/// The text of a forward: room to write above, the header of the original, then its text.
pub fn forwarded_text(
    from: &Address,
    sent_at: i64,
    subject: &str,
    to: &[Address],
    cc: &[Address],
    text: &str,
    zone: Zone,
) -> String {
    let mut out = String::from("\n\n---------- Forwarded message ---------\n");
    out.push_str(&format!("From: {}\n", address_text(from)));
    out.push_str(&format!("Date: {}\n", gmail_date_time(sent_at, zone)));
    out.push_str(&format!("Subject: {}\n", subject.replace(['\r', '\n'], " ")));
    if !to.is_empty() {
        let list: Vec<String> = to.iter().map(address_text).collect();
        out.push_str(&format!("To: {}\n", list.join(", ")));
    }
    if !cc.is_empty() {
        let list: Vec<String> = cc.iter().map(address_text).collect();
        out.push_str(&format!("Cc: {}\n", list.join(", ")));
    }
    out.push('\n');
    out.push_str(text.replace("\r\n", "\n").trim_end_matches('\n'));
    out
}

/// The signature as it stands in a message: a blank line, the "-- " line, the signature.
/// `None` for no signature. Its line endings are made one, as the draft's body is: a signature
/// written elsewhere with Windows ones must still be found in a body saved with one kind.
fn signature_block(signature: &str) -> Option<String> {
    let signature = signature.replace("\r\n", "\n");
    let signature = signature.trim_end();
    (!signature.trim().is_empty()).then(|| format!("\n\n{SIGNATURE_SEPARATOR}\n{signature}"))
}

/// Adds the signature below the text, after the "-- " line. No signature, no change.
pub fn with_signature(body: &str, signature: &str) -> String {
    format!("{body}{}", signature_block(signature).unwrap_or_default())
}

/// The text of a reply with the signature above the quoted original, so what the user writes
/// goes above the signature and the quote follows it.
pub fn reply_with_signature(quoted: &str, signature: &str) -> String {
    format!("{}{quoted}", signature_block(signature).unwrap_or_default())
}

/// The body of a draft whose sender changed from the one with signature `old` to the one with
/// `new`: the old signature, if it stands there untouched, is replaced by the new one. `None`
/// when there is nothing to swap: the user wrote in the signature, or took it out. A body that
/// is still empty gets the new signature when the old sender had none. The change is returned
/// with the body, so the formatting below it is moved with the text.
///
/// The "-- " line is found after the blank line the app writes above it, after a line the user
/// wrote into that blank one, or at the very start of the body; the lines below it must be the
/// whole old signature, ending the body or followed by a line break.
pub fn swap_signature(body: &str, old: &str, new: &str) -> Option<Swapped> {
    swap_signature_beside(body, old, new, None)
}

/// [`swap_signature`] for a draft that holds the quoted original as `quoted` (the plain text a
/// reply or a forward was made with, see [`crate::model::DraftQuote`]): a signature inside that
/// text is the original's, never the one to swap, even when the user took out their own.
pub fn swap_signature_beside(body: &str, old: &str, new: &str, quoted: Option<&str>) -> Option<Swapped> {
    // Where the quoted original stands: the last copy, as the HTML version finds it.
    let quote = quoted
        .map(|q| q.replace("\r\n", "\n"))
        .filter(|q| !q.trim().is_empty())
        .and_then(|q| body.rfind(q.as_str()).map(|at| at..at + q.len()));
    let new_block = signature_block(new).unwrap_or_default();
    let Some(old_block) = signature_block(old) else {
        return body.trim().is_empty().then_some(new_block).filter(|block| !block.is_empty()).map(|body| Swapped {
            inserted: body.len(),
            body,
            at: 0,
            removed: 0,
        });
    };
    // The "-- " line and the signature, without the blank line above them.
    let old_core = &old_block[2..];
    // The whole signature, at the start of a line, and it ends there: not the start of a longer
    // one. The last one: in a forward the draft's own signature ends the body, after the
    // forwarded text (which can carry the same block); in a reply it stands before the quote,
    // whose lines start "> ". Never inside the quoted original the draft holds.
    let found: Vec<usize> = body
        .match_indices(old_core)
        .map(|(at, _)| at)
        .filter(|&at| {
            let rest = &body[at + old_core.len()..];
            (at == 0 || body[..at].ends_with('\n'))
                && (rest.is_empty() || rest.starts_with('\n'))
                && !quote.as_ref().is_some_and(|q| q.start < at + old_core.len() && at < q.end)
        })
        .collect();
    // A forward has the signature above the forwarded header (as Gmail writes it): one there is the
    // user's. Drafts made before that (the signature at the end) still swap, by the last match.
    let above_forward = body
        .find("\n---------- Forwarded message ---------")
        .and_then(|forward_at| found.iter().copied().find(|&at| at < forward_at));
    let at = above_forward.or_else(|| found.last().copied())?;
    // The line breaks above the "-- " line go with it: two while the blank line is there, one
    // when the user wrote on it, none at the start of the body.
    let lead = if body[..at].ends_with("\n\n") { 2 } else { usize::from(at > 0) };
    let start = at - lead;
    let inserted = if new_block.is_empty() { "" } else { &new_block[2 - lead..] };
    Some(Swapped {
        body: format!("{}{inserted}{}", &body[..start], &body[at + old_core.len()..]),
        at: start,
        removed: lead + old_core.len(),
        inserted: inserted.len(),
    })
}

/// A body whose sender's signature was swapped, and the one change that made it: at `at`,
/// `removed` bytes became `inserted`.
pub struct Swapped {
    pub body: String,
    pub at: usize,
    pub removed: usize,
    pub inserted: usize,
}

impl Swapped {
    /// The same change in UTF-16 code units, which is how `TextFormat` ranges are measured (`before`
    /// is the body the swap was made on). A signature or a text above it with letters outside ASCII,
    /// or an emoji, takes more bytes than units: moving the ranges by the bytes would leave them a
    /// character or more off.
    pub fn units(&self, before: &str) -> (usize, usize, usize) {
        let at = before[..self.at].encode_utf16().count();
        let removed = before[self.at..self.at + self.removed].encode_utf16().count();
        let inserted = self.body[self.at..self.at + self.inserted].encode_utf16().count();
        (at, removed, inserted)
    }
}

/// The zone a quote's or a forward's dates are written in: an IANA zone, or a fixed offset the
/// phone names as "GMT+03:00" (a name the IANA list does not carry, and which must not quietly
/// become UTC).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Zone {
    Named(Tz),
    Offset(chrono::FixedOffset),
}

impl Default for Zone {
    fn default() -> Self {
        Zone::Named(Tz::UTC)
    }
}

/// A moment the way Gmail writes it in a quote or a forward, in the reader's zone:
/// `Tue, Nov 25, 2026 at 10:30 PM`. A time the calendar cannot hold is written as the epoch.
pub fn gmail_date_time(secs: i64, zone: Zone) -> String {
    match zone {
        Zone::Named(tz) => gmail_date_time_in(secs, tz),
        Zone::Offset(offset) => gmail_date_time_in(secs, offset),
    }
}

fn gmail_date_time_in<T: chrono::TimeZone>(secs: i64, zone: T) -> String {
    let utc = chrono::DateTime::from_timestamp(secs, 0).unwrap_or(chrono::DateTime::UNIX_EPOCH);
    let local = utc.with_timezone(&zone);
    let weekday = match local.weekday() {
        chrono::Weekday::Mon => "Mon",
        chrono::Weekday::Tue => "Tue",
        chrono::Weekday::Wed => "Wed",
        chrono::Weekday::Thu => "Thu",
        chrono::Weekday::Fri => "Fri",
        chrono::Weekday::Sat => "Sat",
        chrono::Weekday::Sun => "Sun",
    };
    let month = match local.month() {
        1 => "Jan",
        2 => "Feb",
        3 => "Mar",
        4 => "Apr",
        5 => "May",
        6 => "Jun",
        7 => "Jul",
        8 => "Aug",
        9 => "Sep",
        10 => "Oct",
        11 => "Nov",
        _ => "Dec",
    };
    let hour = match local.hour() % 12 {
        0 => 12,
        h => h,
    };
    let half = if local.hour() < 12 { "AM" } else { "PM" };
    format!("{weekday}, {month} {}, {} at {hour}:{:02} {half}", local.day(), local.year(), local.minute())
}

/// `2026-11-14T09:30:00Z`.
pub fn iso_utc(secs: i64) -> String {
    let days = secs.div_euclid(86_400);
    let rest = secs.rem_euclid(86_400);
    // Days since 1970-01-01 to a calendar date (Howard Hinnant's civil_from_days).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let mp = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z", rest / 3600, rest % 3600 / 60, rest % 60)
}

// ---- HTML to text ----

/// Tags whose end is a line break.
const BLOCKS: [&str; 16] =
    ["p", "div", "li", "ul", "ol", "tr", "table", "blockquote", "pre", "h1", "h2", "h3", "h4", "h5", "h6", "section"];

/// Table cells: the end of one is a tab, so the words of two cells never run together.
const CELLS: [&str; 2] = ["td", "th"];

/// A plain-text rendering of an HTML message, to quote when it has no text version. Script and
/// style content is dropped, `<br>` and the end of a block become line breaks, other tags are
/// removed, the common entities are decoded, and runs of blank lines shrink to one.
pub fn html_to_text(html: &str) -> String {
    let bytes = html.as_bytes();
    let starts = |at: usize, pattern: &str| {
        bytes.len() >= at + pattern.len() && bytes[at..at + pattern.len()].eq_ignore_ascii_case(pattern.as_bytes())
    };
    let mut out = String::new();
    // Inside a table cell whose end tag has not come yet.
    let mut cell_open = false;
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'<' if starts(i, "<!--") => i = find_ci(bytes, i + 4, b"-->").map_or(bytes.len(), |at| at + 3),
            b'<' if bytes.get(i + 1).is_some_and(|b| b.is_ascii_alphabetic() || matches!(b, b'/' | b'!' | b'?')) => {
                let end = tag_end(bytes, i);
                let closed = bytes[end - 1] == b'>';
                let tag = &html[i + 1..if closed { end - 1 } else { end }];
                i = end;
                let closing = tag.starts_with('/');
                let name: String = tag
                    .trim_start_matches('/')
                    .chars()
                    .take_while(char::is_ascii_alphanumeric)
                    .collect::<String>()
                    .to_ascii_lowercase();
                if !closing && (name == "script" || name == "style") && !tag.ends_with('/') {
                    // Everything up to the end tag is code, not text.
                    i = find_ci(bytes, i, format!("</{name}").as_bytes()).map_or(bytes.len(), |at| tag_end(bytes, at));
                } else if name == "br" || (closing && BLOCKS.contains(&name.as_str())) {
                    line_break(&mut out);
                } else if closing && CELLS.contains(&name.as_str()) {
                    cell_open = false;
                    cell_break(&mut out);
                } else if !closing && CELLS.contains(&name.as_str()) {
                    // A cell whose end tag was left out (`<td>a<td>b`) still stands apart.
                    if cell_open {
                        cell_break(&mut out);
                    }
                    cell_open = true;
                } else if name == "tr" || name == "table" {
                    cell_open = false;
                    // So does a row whose end tag was left out.
                    let text = out.trim_end_matches([' ', '\t']);
                    if !closing && !text.is_empty() && !text.ends_with('\n') {
                        line_break(&mut out);
                    }
                }
            }
            b'&' => match decode_html_entity(&html[i..]) {
                Some((decoded, used)) => {
                    for &c in decoded.as_slice() {
                        push_char(&mut out, c);
                    }
                    i += used;
                }
                None => {
                    push_char(&mut out, '&');
                    i += 1;
                }
            },
            _ => {
                let c = html[i..].chars().next().expect("inside the string");
                push_char(&mut out, c);
                i += c.len_utf8();
            }
        }
    }
    tidy(&out)
}

/// Where the first `needle` at or after `from` starts, compared without regard to ASCII case.
fn find_ci(bytes: &[u8], from: usize, needle: &[u8]) -> Option<usize> {
    let last = bytes.len().checked_sub(needle.len())?;
    (from..=last).find(|&at| bytes[at..at + needle.len()].eq_ignore_ascii_case(needle))
}

/// The index after the `>` that closes the tag starting at `start`; quoted values may hold a `>`.
fn tag_end(bytes: &[u8], start: usize) -> usize {
    let mut quote = None;
    for (at, &b) in bytes.iter().enumerate().skip(start + 1) {
        match (quote, b) {
            (None, b'"' | b'\'') => quote = Some(b),
            (Some(q), _) if b == q => quote = None,
            (None, b'>') => return at + 1,
            _ => {}
        }
    }
    bytes.len()
}

/// Text is whitespace-collapsed as a browser does: runs become one space, none at a line start.
fn push_char(out: &mut String, c: char) {
    if c.is_whitespace() {
        if !out.is_empty() && !out.ends_with([' ', '\n', '\t']) {
            out.push(' ');
        }
    } else {
        out.push(c);
    }
}

fn line_break(out: &mut String) {
    let kept = out.trim_end_matches([' ', '\t']).len();
    out.truncate(kept);
    out.push('\n');
}

/// The end of a table cell: a tab after its text (an empty cell keeps its place), none at the
/// start of a line; the end of the row makes the line break.
fn cell_break(out: &mut String) {
    let kept = out.trim_end_matches(' ').len();
    out.truncate(kept);
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\t');
    }
}

/// One or two Unicode scalar values decoded from an HTML character reference.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct DecodedEntity {
    chars: [char; 2],
    len: u8,
}

impl DecodedEntity {
    fn one(c: char) -> Self {
        Self { chars: [c, '\0'], len: 1 }
    }

    fn two(a: char, b: char) -> Self {
        Self { chars: [a, b], len: 2 }
    }

    pub(crate) fn as_slice(&self) -> &[char] {
        &self.chars[..usize::from(self.len)]
    }
}

/// Decodes one HTML character reference (named or numeric) at the start of `text` using the
/// HTML5 data-state rules and `html5ever`'s entity/Windows-1252 tables. Returns the decoded
/// character(s) and how many bytes of `text` were consumed, or `None` if `text` does not start
/// with a valid character reference.
pub(crate) fn decode_html_entity(text: &str) -> Option<(DecodedEntity, usize)> {
    let rest = text.strip_prefix('&')?;
    if let Some(after_hash) = rest.strip_prefix('#') {
        let (radix, digits, prefix_len) = match after_hash.strip_prefix(['x', 'X']) {
            Some(hex) => (16u32, hex, 3usize),
            None => (10u32, after_hash, 2usize),
        };
        let mut num: u32 = 0;
        let mut overflow = false;
        let mut digit_bytes = 0usize;
        for b in digits.bytes() {
            let Some(d) = (b as char).to_digit(radix) else { break };
            digit_bytes += 1;
            if !overflow {
                num = num.saturating_mul(radix).saturating_add(d);
                if num > 0x10_FFFF {
                    overflow = true;
                }
            }
        }
        if digit_bytes == 0 {
            return None;
        }
        let semi = usize::from(digits.as_bytes().get(digit_bytes) == Some(&b';'));
        let c = if overflow || num == 0 || (0xD800..=0xDFFF).contains(&num) || num > 0x10_FFFF {
            '\u{FFFD}'
        } else if (0x80..=0x9F).contains(&num) {
            html5ever::data::C1_REPLACEMENTS[(num - 0x80) as usize]
                .unwrap_or_else(|| char::from_u32(num).unwrap_or('\u{FFFD}'))
        } else {
            char::from_u32(num).unwrap_or('\u{FFFD}')
        };
        return Some((DecodedEntity::one(c), prefix_len + digit_bytes + semi));
    }

    // Named reference: walk prefixes in html5ever's table (which stores every valid prefix as
    // `(0, 0)` and every complete match, including legacy semicolon-less names, with `c1 != 0`).
    // Longest complete match wins, and the loop stops on the first byte that cannot extend a name.
    let mut best: Option<((u32, u32), usize)> = None;
    let mut len = 0usize;
    for b in rest.bytes() {
        if !(b.is_ascii_alphanumeric() || b == b';') {
            break;
        }
        len += 1;
        match html5ever::data::NAMED_ENTITIES.get(&rest[..len]) {
            Some(&pair) => {
                if pair.0 != 0 {
                    best = Some((pair, len));
                }
                if b == b';' {
                    break;
                }
            }
            None => break,
        }
    }
    let ((c1, c2), matched_len) = best?;
    let first = char::from_u32(c1)?;
    let decoded = match char::from_u32(c2).filter(|_| c2 != 0) {
        Some(second) => DecodedEntity::two(first, second),
        None => DecodedEntity::one(first),
    };
    Some((decoded, 1 + matched_len))
}

/// Trims every line, drops blank lines at both ends and keeps at most one blank line in a row.
fn tidy(text: &str) -> String {
    let mut lines: Vec<&str> = Vec::new();
    for line in text.split('\n').map(str::trim) {
        if line.is_empty() && lines.last().is_none_or(|l| l.is_empty()) {
            continue;
        }
        lines.push(line);
    }
    while lines.last().is_some_and(|l| l.is_empty()) {
        lines.pop();
    }
    lines.join("\n")
}

// ---- addresses ----

/// The longest address SMTP knows: 64 characters, the `@`, 255 characters (RFC 5321, 4.5.3.1).
const MAX_ADDRESS: usize = 320;

/// Exactly one `@`, something before it and something after it, no spaces or control characters,
/// and not longer than an address can be (a longer one would also break the header line limit).
pub fn valid_address(email: &str) -> bool {
    if email.len() > MAX_ADDRESS {
        return false;
    }
    if email.chars().any(|c| c.is_whitespace() || c.is_control()) || email.matches('@').count() != 1 {
        return false;
    }
    email.split_once('@').is_some_and(|(local, domain)| !local.is_empty() && !domain.is_empty())
}

/// A draft can be sent when it has a recipient and every address looks like one.
pub fn check_recipients(draft: &Draft) -> Result<()> {
    let all: Vec<&Address> = draft.to.iter().chain(&draft.cc).chain(&draft.bcc).collect();
    if all.is_empty() {
        return Err(Error::invalid("add at least one recipient"));
    }
    match all.iter().find(|a| !valid_address(&a.email)) {
        Some(bad) => Err(Error::invalid(format!("'{}' is not a valid address", bad.email.trim()))),
        None => Ok(()),
    }
}

// ---- suggestions ----

/// How well what the user typed (`needle`, lower case) fits a person: 0 when the name or the
/// address begins with it, 1 when a later word of the name does, `None` when it does not fit.
pub fn match_rank(needle: &str, name: &str, email: &str) -> Option<u8> {
    let (name, email) = (name.to_lowercase(), email.to_lowercase());
    if name.starts_with(needle) || email.starts_with(needle) {
        return Some(0);
    }
    let by_word = name.split(|c: char| !c.is_alphanumeric()).any(|word| !word.is_empty() && word.starts_with(needle));
    by_word.then_some(1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{FormatKind, TextFormat};

    fn addr(name: &str, email: &str) -> Address {
        Address { name: name.into(), email: email.into() }
    }

    fn identity(id: &str, email: &str) -> Identity {
        Identity {
            id: id.into(),
            name: String::new(),
            email: email.into(),
            signature: String::new(),
            html_signature: String::new(),
        }
    }

    fn emails(list: &[Address]) -> Vec<&str> {
        list.iter().map(|a| a.email.as_str()).collect()
    }

    #[test]
    fn re_is_added_once_after_any_run_of_reply_prefixes() {
        assert_eq!(reply_subject("Lunch"), "Re: Lunch");
        for already in ["Re: Lunch", "RE: Lunch", "re: Lunch", "  Re: Lunch", "Re:Lunch", "RE : Lunch", "Re :Lunch"] {
            assert_eq!(reply_subject(already), "Re: Lunch");
        }
        // A foreign reply prefix gets one "Re: ".
        for already in [
            "AW: Lunch",
            "Re: AW: Lunch",
            "Sv: Lunch",
            "VS: Lunch",
            "Antw: Lunch",
            "Ynt: Lunch",
            "Cevap: Lunch",
            "Rif: Lunch",
            "Odp: Lunch",
            "Res: Lunch",
            "Atb: Lunch",
            "Re[2]: Lunch",
            "RE[3]: Lunch",
            "Re(2): Lunch",
            "Re：Lunch",
        ] {
            assert_eq!(reply_subject(already), "Re: Lunch", "{already}");
        }
        // A forward after it stays: a reply to a forward says so, as Gmail writes it.
        for already in ["Fwd: Lunch", "Fw: Lunch", "WG: Lunch", "İlt: Lunch", "Ilt: Lunch", "Fwd[2]: Lunch"] {
            assert_eq!(reply_subject(already), format!("Re: {already}"), "{already}");
        }
        // Words that mean something as they are: never taken for a prefix.
        for word in ["R: Lunch", "TR: Fiyat listesi", "Tr: Lunch", "Forward plan", "Reminder", "Regarding: x", "Re"] {
            assert_eq!(reply_subject(word), format!("Re: {word}"), "{word}");
        }
        assert_eq!(reply_subject(""), "Re:");
    }

    #[test]
    fn fwd_is_added_once_and_a_reply_keeps_its_prefix() {
        assert_eq!(forward_subject("Lunch"), "Fwd: Lunch");
        for already in ["Fwd: Lunch", "FWD: Lunch", "fw: Lunch", "FW: Lunch", "Fw:Lunch", "Fwd : Lunch"] {
            assert_eq!(forward_subject(already), "Fwd: Lunch");
        }
        assert_eq!(forward_subject("Fwd: Fw: x"), "Fwd: x");
        assert_eq!(forward_subject("Fwd[2]: x"), "Fwd: x");
        // A reply keeps its prefix, as Gmail forwards it.
        assert_eq!(forward_subject("Re: x"), "Fwd: Re: x");
        assert_eq!(forward_subject("Re: Fwd: x"), "Fwd: Re: Fwd: x");
        assert_eq!(forward_subject("AW: Termin"), "Fwd: AW: Termin");
        assert_eq!(forward_subject("TR: Fiyat listesi"), "Fwd: TR: Fiyat listesi");
        assert_eq!(forward_subject("Forward plan"), "Fwd: Forward plan");
        assert_eq!(forward_subject(""), "Fwd:");
    }

    #[test]
    fn reply_goes_to_reply_to_else_the_sender() {
        let own = own_keys(&[identity("i", "me@x.org")]);
        let from = addr("Ann", "ann@x.org");
        let got = reply_recipients(false, &[], &from, &[addr("", "me@x.org"), addr("", "bo@x.org")], &[], &own);
        assert_eq!(got, Recipients { to: vec![from.clone()], cc: Vec::new() });
        let list = addr("List", "list@x.org");
        let got = reply_recipients(false, std::slice::from_ref(&list), &from, &[], &[], &own);
        assert_eq!(got.to, vec![list]);
    }

    #[test]
    fn a_reply_to_ones_own_message_goes_to_its_recipients() {
        let own = own_keys(&[identity("i", "me@x.org")]);
        let from = addr("Me", "ME@x.org");
        let to = [addr("Bo", "bo@x.org"), addr("Me", "me@x.org"), addr("Bo again", "BO@x.org")];
        let got = reply_recipients(false, &[], &from, &to, &[], &own);
        assert_eq!(emails(&got.to), ["bo@x.org"]);
    }

    #[test]
    fn a_reply_to_a_note_to_oneself_still_has_a_recipient() {
        let me = addr("Me", "me@x.org");
        let own: HashSet<String> = [address_key("me@x.org")].into_iter().collect();
        for all in [false, true] {
            let r = reply_recipients(all, &[], &me, std::slice::from_ref(&me), &[], &own);
            assert_eq!(r.to, vec![me.clone()], "all = {all}");
            assert!(r.cc.is_empty());
        }
    }

    #[test]
    fn reply_all_adds_to_and_cc_without_own_addresses_each_address_once() {
        let own = own_keys(&[identity("1", "me@x.org"), identity("2", "Alias@x.org")]);
        let from = addr("Ann", "ann@x.org");
        let to = [addr("Me", "ME@x.org"), addr("Bo", "bo@x.org"), addr("Ann", "ANN@x.org")];
        let cc = [addr("", "alias@x.org"), addr("Cy", "cy@x.org"), addr("Bo", "bo@x.org"), addr("Di", "di@x.org")];
        let got = reply_recipients(true, &[], &from, &to, &cc, &own);
        assert_eq!(emails(&got.to), ["ann@x.org", "bo@x.org"]);
        assert_eq!(emails(&got.cc), ["cy@x.org", "di@x.org"]);
        // The name of the first mention is kept.
        assert_eq!(got.to[0].name, "Ann");
    }

    #[test]
    fn reply_all_to_ones_own_message_goes_to_the_original_recipients() {
        let own = own_keys(&[identity("1", "me@x.org")]);
        let got = reply_recipients(
            true,
            &[],
            &addr("Me", "me@x.org"),
            &[addr("Bo", "bo@x.org")],
            &[addr("Cy", "cy@x.org")],
            &own,
        );
        assert_eq!((emails(&got.to), emails(&got.cc)), (vec!["bo@x.org"], vec!["cy@x.org"]));
    }

    #[test]
    fn the_identity_is_the_one_the_source_was_sent_to_else_the_first() {
        let ids = [identity("1", "me@x.org"), identity("2", "work@x.org")];
        let pick = |to: &[Address]| pick_identity(&ids, to).map(|i| i.id.clone());
        assert_eq!(pick(&[addr("", "other@x.org"), addr("", "WORK@x.org")]), Some("2".into()));
        assert_eq!(pick(&[addr("", "other@x.org")]), Some("1".into()));
        assert_eq!(pick(&[]), Some("1".into()));
        assert_eq!(pick_identity(&[], &[addr("", "a@x.org")]), None);
        // The first recipient that is an identity wins, not the first identity.
        assert_eq!(pick(&[addr("", "work@x.org"), addr("", "me@x.org")]), Some("2".into()));
    }

    fn reply_pick(ids: &[Identity], to: &[&str], delivered: &[&str]) -> Option<String> {
        let to: Vec<Address> = to.iter().map(|e| addr("", e)).collect();
        let delivered: Vec<String> = delivered.iter().map(|d| d.to_string()).collect();
        pick_identity_for_reply(ids, &to, &delivered).map(|i| i.id.clone())
    }

    #[test]
    fn a_plus_address_is_its_name_at_its_domain() {
        assert_eq!(plus_base("Ann+news@X.org"), Some("ann@x.org".into()));
        assert_eq!(plus_base("ann+a+b@x.org"), Some("ann@x.org".into()));
        for none in ["ann@x.org", "+tag@x.org", "ann+@x.org", "ann+tag@", "ann+tag", "", "ann@x+y.org"] {
            assert_eq!(plus_base(none), None, "{none:?}");
        }
    }

    #[test]
    fn the_text_of_delivery_headers_gives_addresses() {
        let texts = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            delivery_addresses(&texts(&[
                " me@x.org",
                "<work@x.org>",
                "Desk <desk@x.org>, other@y.org",
                "",
                "no address",
                "a b@c"
            ])),
            ["me@x.org", "work@x.org", "desk@x.org", "other@y.org"]
        );
        assert!(delivery_addresses(&[]).is_empty());
    }

    #[test]
    fn a_reply_prefers_the_recipients_then_the_delivery_headers_then_the_plus_base_then_the_default() {
        let ids = [identity("1", "me@x.org"), identity("2", "work@x.org"), identity("3", "shop@x.org")];
        // 1. An exact address in To or Cc beats everything, the delivery headers included.
        assert_eq!(reply_pick(&ids, &["a@y.org", "Work@x.org"], &["shop@x.org"]), Some("2".into()));
        assert_eq!(reply_pick(&ids, &["shop+x@x.org", "work@x.org"], &["me@x.org"]), Some("2".into()));
        // 2. Else an address the server delivered to (a mailing list or a Bcc), in header order.
        assert_eq!(reply_pick(&ids, &["list@y.org"], &["SHOP@x.org", "work@x.org"]), Some("3".into()));
        assert_eq!(reply_pick(&ids, &["list@y.org"], &["nobody@x.org", "work@x.org"]), Some("2".into()));
        // The delivery header may carry a tag too.
        assert_eq!(reply_pick(&ids, &["list@y.org"], &["work+list@x.org"]), Some("2".into()));
        // 3. Else the plus base of an address in To or Cc; the identity keeps its own address.
        assert_eq!(reply_pick(&ids, &["a@y.org", "work+news@x.org"], &[]), Some("2".into()));
        assert_eq!(reply_pick(&ids, &["a@y.org", "work+news@x.org"], &["unknown@x.org"]), Some("2".into()));
        // A delivery header beats a plus base.
        assert_eq!(reply_pick(&ids, &["work+news@x.org"], &["shop@x.org"]), Some("3".into()));
        // 4. Else the first identity: never an address that is not an identity.
        assert_eq!(reply_pick(&ids, &["a@y.org", "other+tag@x.org"], &["catchall@x.org"]), Some("1".into()));
        assert_eq!(reply_pick(&ids, &[], &[]), Some("1".into()));
        assert_eq!(reply_pick(&[], &["me@x.org"], &["me@x.org"]), None);
        // A tag on another domain is not the identity.
        assert_eq!(reply_pick(&ids, &["work+t@y.org"], &[]), Some("1".into()));
    }

    #[test]
    fn the_delivery_headers_are_needed_only_when_no_recipient_is_an_identity() {
        let ids = [identity("1", "me@x.org")];
        assert!(is_sent_to_an_identity(&ids, &[addr("", "ME@x.org")]));
        assert!(!is_sent_to_an_identity(&ids, &[addr("", "me+t@x.org")]));
        assert!(!is_sent_to_an_identity(&ids, &[]));
        assert!(!is_sent_to_an_identity(&[], &[addr("", "me@x.org")]));
    }

    #[test]
    fn the_old_rule_stays_exact_only() {
        // `pick_identity` (a draft opened from the server, a shared message) stays exact only.
        let ids = [identity("1", "me@x.org"), identity("2", "work@x.org")];
        let pick = |to: &[Address]| pick_identity(&ids, to).map(|i| i.id.clone());
        assert_eq!(pick(&[addr("", "work+tag@x.org")]), Some("1".into()));
    }

    #[test]
    fn plus_tagged_forms_of_ones_own_address_are_dropped_from_a_reply_to_all() {
        let own = own_keys(&[identity("1", "me@x.org")]);
        let from = addr("Ann", "ann@x.org");
        let to = [addr("Me", "Me+shop@x.org"), addr("Bo", "bo@x.org")];
        let cc = [addr("", "me+other@X.org"), addr("Cy", "cy@x.org")];
        let got = reply_recipients(true, &[], &from, &to, &cc, &own);
        assert_eq!(emails(&got.to), ["ann@x.org", "bo@x.org"]);
        assert_eq!(emails(&got.cc), ["cy@x.org"]);
        // Not the same person: another domain, or a tag on another name.
        let got = reply_recipients(true, &[], &from, &[addr("", "me+a@y.org"), addr("", "mee+a@x.org")], &[], &own);
        assert_eq!(emails(&got.to), ["ann@x.org", "me+a@y.org", "mee+a@x.org"]);
        // The only recipient stays, tagged or not.
        let tagged = addr("Me", "me+x@x.org");
        let got = reply_recipients(true, &[], &tagged, std::slice::from_ref(&tagged), &[], &own);
        assert_eq!(got.to, vec![tagged.clone()]);
        // A plain reply to one's own tagged message goes to the others.
        let got = reply_recipients(false, &[], &tagged, &[addr("Bo", "bo@x.org")], &[], &own);
        assert_eq!(emails(&got.to), ["bo@x.org"]);
    }

    #[test]
    fn a_plus_tagged_address_picks_the_identity_after_the_exact_ones() {
        let ids = [identity("1", "first@x.org"), identity("2", "me@x.org"), identity("3", "me+tag@x.org")];
        let pick = |to: &[Address]| pick_identity_for_reply(&ids, to, &[]).map(|i| i.id.clone());
        assert_eq!(pick(&[addr("", "me+shop@x.org")]), Some("2".into()));
        // An exact match anywhere beats a tagged one before it.
        assert_eq!(pick(&[addr("", "me+shop@x.org"), addr("", "me+tag@x.org")]), Some("3".into()));
        assert_eq!(pick(&[addr("", "you+shop@x.org")]), Some("1".into()));
    }

    #[test]
    fn a_reply_quotes_every_line_behind_gmails_attribution() {
        let text =
            quoted_reply(&addr("Ann", "ann@x.org"), 1_767_323_045, "Hi\r\n\r\nSee you\n\n", Zone::Named(Tz::UTC));
        assert_eq!(text, "\n\nOn Fri, Jan 2, 2026 at 3:04 AM Ann <ann@x.org> wrote:\n> Hi\n> \n> See you");
        assert_eq!(
            quoted_reply(&addr("", "ann@x.org"), 1_767_323_045, "x", Zone::Named(Tz::UTC)),
            "\n\nOn Fri, Jan 2, 2026 at 3:04 AM ann@x.org wrote:\n> x"
        );
        assert_eq!(
            quoted_reply(&addr("Ann", "ann@x.org"), 1_767_323_045, "", Zone::Named(Tz::UTC)),
            "\n\nOn Fri, Jan 2, 2026 at 3:04 AM Ann <ann@x.org> wrote:"
        );
        // A name cannot add a line of its own.
        assert!(!quoted_reply(&addr("A\nB", "a@x.org"), 0, "x", Zone::Named(Tz::UTC)).contains("A\nB"));
    }

    #[test]
    fn a_forward_has_the_header_block_then_the_text() {
        let text = forwarded_text(
            &addr("Ann", "ann@x.org"),
            1_767_323_045,
            "Plans",
            &[addr("Bo", "bo@x.org"), addr("", "cy@x.org")],
            &[addr("Di", "di@x.org")],
            "Hello\n",
            Zone::Named(Tz::UTC),
        );
        assert_eq!(
            text,
            "\n\n---------- Forwarded message ---------\nFrom: Ann <ann@x.org>\n\
             Date: Fri, Jan 2, 2026 at 3:04 AM\nSubject: Plans\nTo: Bo <bo@x.org>, cy@x.org\n\
             Cc: Di <di@x.org>\n\nHello"
        );
        assert!(!forwarded_text(&addr("", "a@x.org"), 0, "s", &[], &[], "t", Zone::Named(Tz::UTC)).contains("To:"));
        assert!(!forwarded_text(&addr("", "a@x.org"), 0, "s", &[], &[], "t", Zone::Named(Tz::UTC)).contains("Cc:"));
    }

    #[test]
    fn gmail_writes_dates_in_the_readers_zone_with_a_twelve_hour_clock() {
        let zone = Zone::Named("America/New_York".parse().unwrap());
        assert_eq!(gmail_date_time(1_767_323_045, zone), "Thu, Jan 1, 2026 at 10:04 PM");
        // Midnight and noon, and no leading zero on the hour.
        assert_eq!(gmail_date_time(1_767_225_600, Zone::Named(Tz::UTC)), "Thu, Jan 1, 2026 at 12:00 AM");
        assert_eq!(gmail_date_time(1_767_268_800, Zone::Named(Tz::UTC)), "Thu, Jan 1, 2026 at 12:00 PM");
        assert_eq!(gmail_date_time(0, Zone::Named(Tz::UTC)), "Thu, Jan 1, 1970 at 12:00 AM");
        // A fixed offset is written as it is, half hours and all.
        let plus_three = Zone::Offset(chrono::FixedOffset::east_opt(3 * 3600).unwrap());
        assert_eq!(gmail_date_time(1_767_225_600, plus_three), "Thu, Jan 1, 2026 at 3:00 AM");
        let minus_five_thirty = Zone::Offset(chrono::FixedOffset::east_opt(-(5 * 3600 + 30 * 60)).unwrap());
        assert_eq!(gmail_date_time(1_767_225_600, minus_five_thirty), "Wed, Dec 31, 2025 at 6:30 PM");
    }

    #[test]
    fn the_signature_follows_the_separator_line() {
        assert_eq!(with_signature("", "Ann\nAcme"), "\n\n-- \nAnn\nAcme");
        assert_eq!(with_signature("text", "Ann\n"), "text\n\n-- \nAnn");
        assert_eq!(with_signature("text", ""), "text");
        assert_eq!(with_signature("text", " \n"), "text");
    }

    #[test]
    fn a_reply_has_the_signature_above_the_quote() {
        let quote = "\n\nAnn wrote:\n> Hi";
        assert_eq!(reply_with_signature(quote, "Me\nAcme"), "\n\n-- \nMe\nAcme\n\nAnn wrote:\n> Hi");
        assert_eq!(reply_with_signature(quote, " "), quote);
    }

    #[test]
    fn a_changed_sender_swaps_a_signature_nobody_touched() {
        let body = with_signature("Hello", "Old\nCo");
        assert_eq!(body_of(swap_signature(&body, "Old\nCo", "New")), Some("Hello\n\n-- \nNew".to_string()));
        // A reply: the quote after the signature stays.
        let reply = reply_with_signature("\n\nAnn wrote:\n> Hi", "Old");
        assert_eq!(body_of(swap_signature(&reply, "Old", "New")), Some("\n\n-- \nNew\n\nAnn wrote:\n> Hi".to_string()));
        // The new sender has none: it goes away.
        assert_eq!(body_of(swap_signature(&body, "Old\nCo", "")), Some("Hello".to_string()));
        // Edited, or only the start of a longer one: left alone.
        assert_eq!(body_of(swap_signature("Hello\n\n-- \nOld\nCo and more", "Old\nCo", "New")), None);
        assert_eq!(body_of(swap_signature("Hello\n\n-- \nOlder", "Old", "New")), None);
        assert_eq!(body_of(swap_signature("Hello", "Old", "New")), None);
        // No old signature: an empty body gets the new one, a written one does not.
        assert_eq!(body_of(swap_signature("", "", "New")), Some("\n\n-- \nNew".to_string()));
        assert_eq!(body_of(swap_signature("Hello", "", "New")), None);
        assert_eq!(body_of(swap_signature("", "", "")), None);
    }

    #[test]
    fn a_signature_whose_blank_line_the_user_wrote_on_is_still_swapped() {
        // The user's text fills the blank line above "-- ": the signature is still the old one.
        let body = "Hello\nsee you\n-- \nOld\nCo";
        let swapped = swap_signature(body, "Old\nCo", "New").expect("the signature is there");
        assert_eq!(swapped.body, "Hello\nsee you\n-- \nNew");
        assert_eq!((swapped.at, swapped.removed, swapped.inserted), (13, 11, 8));
        assert_eq!(body_of(swap_signature(body, "Old\nCo", "")).as_deref(), Some("Hello\nsee you"));
        // At the very start of the body, above a quote.
        let reply = "-- \nOld\n\nAnn wrote:\n> Hi";
        assert_eq!(body_of(swap_signature(reply, "Old", "New")).as_deref(), Some("-- \nNew\n\nAnn wrote:\n> Hi"));
        // Edited, or not at the start of a line: left alone.
        assert_eq!(body_of(swap_signature("Hello\n-- \nOld, Co", "Old", "New")), None);
        assert_eq!(body_of(swap_signature("Hello x-- \nOld", "Old", "New")), None);
        assert_eq!(body_of(swap_signature("Hello\n> -- \nOld", "Old", "New")), None);
    }

    #[test]
    fn the_signature_of_a_forward_is_swapped_at_the_end_not_inside_the_forwarded_text() {
        let body = "Hi\n\n-- \nOld\n\n-- \nOld";
        assert_eq!(body_of(swap_signature(body, "Old", "New")).as_deref(), Some("Hi\n\n-- \nOld\n\n-- \nNew"));
        // Gmail's order, with no stored quote to tell them apart: the one above the forwarded header is the user's.
        let above =
            "Hi\n\n-- \nOld\n\n\n---------- Forwarded message ---------\nFrom: Me <me@x.org>\n\nPlan\n\n-- \nOld";
        assert_eq!(
            body_of(swap_signature(above, "Old", "New")).as_deref(),
            Some("Hi\n\n-- \nNew\n\n\n---------- Forwarded message ---------\nFrom: Me <me@x.org>\n\nPlan\n\n-- \nOld")
        );
        // A reply: the signature stands before the quote.
        let reply = "\n\n-- \nOld\n\nOn Monday Bo wrote:\n> hi";
        assert_eq!(
            body_of(swap_signature(reply, "Old", "New")).as_deref(),
            Some("\n\n-- \nNew\n\nOn Monday Bo wrote:\n> hi")
        );
    }

    #[test]
    fn a_signature_inside_the_forwarded_original_is_never_swapped() {
        // A forward of the user's own mail: the original ends with the same signature.
        let original = "\n\n---------- Forwarded message ---------\nFrom: Me <me@x.org>\n\nPlan\n\n-- \nOld";
        let body = format!("FYI{original}\n\n-- \nOld");
        assert_eq!(
            body_of(swap_signature_beside(&body, "Old", "New", Some(original))),
            Some(format!("FYI{original}\n\n-- \nNew"))
        );
        // The user took out their own signature: the original's stays as it was.
        let body = format!("FYI{original}");
        assert_eq!(body_of(swap_signature_beside(&body, "Old", "New", Some(original))), None);
        // A signature the user wrote above the forward is theirs.
        let body = format!("FYI\n\n-- \nOld{original}");
        assert_eq!(
            body_of(swap_signature_beside(&body, "Old", "New", Some(original))),
            Some(format!("FYI\n\n-- \nNew{original}"))
        );
        // A quote stored with Windows line endings is found all the same.
        let windows = original.replace('\n', "\r\n");
        let body = format!("FYI{original}");
        assert_eq!(body_of(swap_signature_beside(&body, "Old", "New", Some(&windows))), None);
    }

    #[test]
    fn a_signature_written_with_windows_line_endings_is_still_swapped() {
        // The identity's signature came from elsewhere; the body was saved with one kind of line ending.
        let body = with_signature("Hello", "Me\r\nAcme");
        assert_eq!(body, "Hello\n\n-- \nMe\nAcme", "the block itself is written with one kind");
        assert_eq!(
            body_of(swap_signature(&body, "Me\r\nAcme", "New\r\nCorp")),
            Some("Hello\n\n-- \nNew\nCorp".to_string())
        );
        // A body that still carries the Windows bytes is normalized before the swap (see `Core::save_draft`).
        let legacy = "Hello\n\n-- \nMe\r\nAcme";
        let (normal, _) = crate::compose::html::normalize(legacy, &[]);
        assert_eq!(normal, body);
    }

    #[test]
    fn a_swap_says_what_it_changed() {
        // The formatting below the signature is moved by this edit, so it must be exact.
        let body = with_signature("Hello", "Old\nCo");
        let swapped = swap_signature(&body, "Old\nCo", "New\nSignature\nLonger").expect("the block is there");
        assert_eq!((swapped.at, swapped.removed, swapped.inserted), (5, 12, 26));
        assert_eq!(format!("{}{}", &body[..swapped.at], &body[swapped.at + swapped.removed..]), "Hello");
        // An empty body gains the whole block: nothing was taken away.
        let gained = swap_signature("", "", "New").expect("a new signature");
        assert_eq!((gained.at, gained.removed, gained.inserted), (0, 0, "\n\n-- \nNew".len()));
        // The formats below the signature move with the text.
        let formats = [TextFormat { start: 40, end: 45, kind: FormatKind::Bold }];
        let moved = crate::compose::html::shift(&formats, swapped.at, swapped.removed, swapped.inserted);
        assert_eq!(moved, [TextFormat { start: 54, end: 59, kind: FormatKind::Bold }]);
    }

    fn body_of(swapped: Option<Swapped>) -> Option<String> {
        swapped.map(|s| s.body)
    }

    #[test]
    fn a_swap_is_measured_in_utf16_units_as_the_formats_are() {
        // The signature and the text above it carry Turkish letters and an emoji: their bytes are
        // more than their UTF-16 units, and the ranges move by the units, or the bold word below
        // the signature lands a character or two off.
        let head = "İyi günler 🎉";
        let quote = "\n\nBo wrote:\n> Teşekkürler, ğ ş 🎉";
        let body = format!("{head}{}", reply_with_signature(quote, "Çağla"));
        let word = "Teşekkürler";
        let start = body[..body.find(word).expect("the word")].encode_utf16().count() as u32;
        let formats = [TextFormat { start, end: start + word.encode_utf16().count() as u32, kind: FormatKind::Bold }];
        let swapped = swap_signature(&body, "Çağla", "Ömer 🎉\nİş Ltd").expect("the block is there");
        let (at, removed, inserted) = swapped.units(&body);
        assert_eq!(at, head.encode_utf16().count(), "the block begins right below the text above it");
        assert!(swapped.at > at, "the bytes of the text above the signature are more than its units");
        assert_eq!(removed, "\n\n-- \nÇağla".encode_utf16().count());
        assert_eq!(inserted, "\n\n-- \nÖmer 🎉\nİş Ltd".encode_utf16().count());
        // The emoji alone is two units and four bytes: a byte-based move is a different move.
        assert_ne!((removed, inserted), (swapped.removed, swapped.inserted));
        let moved = crate::compose::html::shift(&formats, at, removed, inserted);
        let expected = swapped.body[..swapped.body.find(word).expect("the word")].encode_utf16().count() as u32;
        assert_eq!(
            moved,
            [TextFormat {
                start: expected,
                end: expected + word.encode_utf16().count() as u32,
                kind: FormatKind::Bold
            }]
        );
        let by_bytes = crate::compose::html::shift(&formats, swapped.at, swapped.removed, swapped.inserted);
        assert_ne!(by_bytes, moved, "the bytes put the bold somewhere else");
    }

    #[test]
    fn dates_are_written_as_utc() {
        assert_eq!(iso_utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(iso_utc(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(iso_utc(1_767_323_045), "2026-01-02T03:04:05Z");
        assert_eq!(iso_utc(-1), "1969-12-31T23:59:59Z");
    }

    #[test]
    fn html_becomes_plain_text() {
        let html = "<html><head><style>p { color: red }</style><script>alert('x > y')</script></head>\n\
            <body><p>Hello&nbsp;<b>world</b> &amp; &lt;friends&gt;</p>\n<p>Second<br>line</p><br><br><br>\n\
            <div>Tom&#39;s &#x41;</div><!-- hidden --><a href=\"x?a>b\">link</a></body></html>";
        assert_eq!(html_to_text(html), "Hello world & <friends>\nSecond\nline\n\nTom's A\nlink");
    }

    #[test]
    fn html_edge_cases_do_not_lose_or_break_text() {
        assert_eq!(html_to_text(""), "");
        assert_eq!(html_to_text("a < b && c"), "a < b && c");
        assert_eq!(html_to_text("<p>unclosed <b>tag"), "unclosed tag");
        assert_eq!(html_to_text("<SCRIPT>x</SCRIPT>kept<Style>y"), "kept");
        assert_eq!(html_to_text("caf\u{e9} &unknown; &#xZZ; &"), "caf\u{e9} &unknown; &#xZZ; &");
        assert_eq!(html_to_text("<li>one</li><li>two</li>"), "one\ntwo");
        assert_eq!(html_to_text("a<br/>b<br />c"), "a\nb\nc");
    }

    #[test]
    fn html_entities_cover_full_html5_table_legacy_and_numeric_rules() {
        // Common named entities beyond the old 9, plus &nbsp; becoming a normal space (0x20).
        assert_eq!(
            html_to_text("Caf&eacute;&nbsp;&euro;10 &ldquo;hi&rdquo; &rsquo;s &uuml;&ouml;&ccedil;"),
            "Café €10 “hi” ’s üöç"
        );
        assert_eq!(html_to_text("a&nbsp;b&#160;c&#xA0;d"), "a b c d");
        assert!(!html_to_text("a&nbsp;b").contains('\u{00A0}'));

        // Two-character named entities.
        assert_eq!(html_to_text("&NotEqualTilde; &fjlig; &nvlt;"), "\u{2242}\u{0338} fj <\u{20D2}");

        // Names longer than 12 characters.
        assert_eq!(
            html_to_text("&CounterClockwiseContourIntegral; &DifferentialD; &DoubleLongLeftRightArrow;"),
            "\u{2233} \u{2146} \u{27FA}"
        );

        // Legacy names allowed without a semicolon (HTML5 data-state longest-match rule).
        assert_eq!(html_to_text("&eacute &copy 2026"), "é © 2026");
        assert_eq!(html_to_text("&notit; &notin; &notin"), "¬it; ∉ ¬in");
        // Modern entities without a semicolon stay raw.
        assert_eq!(html_to_text("&euro &rsquo &unknown"), "&euro &rsquo &unknown");

        // Windows-1252 range 128..=159 (decimal and hex).
        assert_eq!(
            html_to_text("&#128; &#x80; &#133; &#145;&#146;&#147;&#148; &#150;&#151; &#153; &#159;"),
            "€ € … ‘’“” –— ™ Ÿ"
        );

        // Zero, surrogates, and out-of-range numeric references -> U+FFFD, never panic.
        assert_eq!(
            html_to_text("&#0; &#x0; &#55296; &#xD800; &#xDFFF; &#x110000; &#99999999999999999999;"),
            "\u{FFFD} \u{FFFD} \u{FFFD} \u{FFFD} \u{FFFD} \u{FFFD} \u{FFFD}"
        );
        // Numeric reference without trailing semicolon, and malformed numeric references.
        assert_eq!(html_to_text("&#65 &#x42 &#; &#x; &#xZZ;"), "A B &#; &#x; &#xZZ;");

        // Never decode twice.
        assert_eq!(html_to_text("&amp;eacute; &amp;#65; &amp;amp;"), "&eacute; &#65; &amp;");
    }

    #[test]
    fn html_entity_decoding_is_linear_on_hostile_input() {
        let amps = "&".repeat(100_000);
        assert_eq!(html_to_text(&amps), amps);
        let almost = "&CounterClockwiseContourIntegra".repeat(5_000);
        assert_eq!(html_to_text(&almost), almost);
        let huge_num = format!("&#{};", "9".repeat(100_000));
        assert_eq!(html_to_text(&huge_num), "\u{FFFD}");
        let bad_hex = "&#x".repeat(50_000);
        assert_eq!(html_to_text(&bad_hex), bad_hex);
    }

    #[test]
    fn a_table_is_a_line_per_row_with_its_cells_apart() {
        let html = "<p>Plan:</p><table><tr><th>Gün</th><th>Saat</th></tr>\
                    <tr><td>Pazartesi</td><td> 09:00 </td></tr><tr><td></td><td>10:00</td></tr></table><p>Bye</p>";
        assert_eq!(html_to_text(html), "Plan:\nGün\tSaat\nPazartesi\t09:00\n10:00\n\nBye");
        // Cells never run their words together, whatever the markup around them.
        assert_eq!(html_to_text("<td><b>a</b></td><td><i>b</i></td>"), "a\tb");
        // Cells and rows without end tags, as HTML allows.
        assert_eq!(
            html_to_text("<table><tr><td>Gün<td>Saat<tr><td>Pazartesi<td>09:00</table>"),
            "Gün\tSaat\nPazartesi\t09:00"
        );
        assert_eq!(html_to_text("<tr><th>a <th> <th>b</tr>"), "a\t\tb");
        assert_eq!(html_to_text("x<table><tr><td>a</td></tr></table>"), "x\na");
    }

    #[test]
    fn addresses_need_one_at_sign_and_both_sides() {
        for ok in ["a@b", "ann@example.org", "a.b+c@d.e.f"] {
            assert!(valid_address(ok), "{ok}");
        }
        for bad in ["", "a", "@b", "a@", "a@@b", "a@b@c", "a b@c", "a@b c", " a@b", "a@b\n", "a@b\u{0}"] {
            assert!(!valid_address(bad), "{bad:?}");
        }
        assert!(valid_address(&format!("{}@{}", "a".repeat(64), "b".repeat(255))));
        assert!(!valid_address(&format!("{}@example.org", "a".repeat(1000))));
    }

    #[test]
    fn a_draft_needs_a_recipient_and_good_addresses() {
        let mut d = Draft {
            id: "d".into(),
            identity_id: "i".into(),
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
            updated_at: 0,
            protection: Default::default(),
            formats: Vec::new(),
            edited: false,
        };
        assert!(matches!(check_recipients(&d), Err(Error::Invalid { .. })));
        d.bcc = vec![addr("", "hidden@x.org")];
        assert!(check_recipients(&d).is_ok());
        d.cc = vec![addr("", "nope")];
        let message = check_recipients(&d).unwrap_err().to_string();
        assert!(message.contains("nope"), "{message}");
    }

    #[test]
    fn matches_begin_a_name_a_word_of_it_or_an_address() {
        assert_eq!(match_rank("ann", "Ann Keller", "x@y"), Some(0));
        assert_eq!(match_rank("kel", "Ann Keller", "x@y"), Some(1));
        assert_eq!(match_rank("ann", "", "ANN@x.org"), Some(0));
        assert_eq!(match_rank("ller", "Ann Keller", "x@y"), None);
        assert_eq!(match_rank("x.org", "Ann", "ann@x.org"), None);
        assert_eq!(match_rank("\u{e7}a", "\u{c7}a\u{11f}lar Demir", "c@y"), Some(0));
        assert_eq!(match_rank("de", "\u{c7}a\u{11f}lar Demir", "c@y"), Some(1));
    }
}
