//! The HTML alternative of a plain-text body, in the markup Gmail itself writes: the quoted
//! original behind Gmail's "..." button, the signature it recognises, and the forward header
//! it shows folded. Pure: text in, HTML out. Nothing is ever dropped and no input can panic.

use std::ops::Range;

use super::rules::html_to_text;
use crate::model::{FormatKind, TextFormat};

/// The style Gmail puts on every blockquote of a quote.
const QUOTE_STYLE: &str = "margin:0px 0px 0px 0.8ex;border-left:1px solid rgb(204,204,204);padding-left:1ex";

/// The separator Gmail writes above a forwarded message (ten dashes, then nine).
const FORWARD_SEPARATOR: &str = "---------- Forwarded message ---------";

/// The original a draft quotes, for the HTML version: its HTML as it was cleaned, and the plain
/// quote exactly as it was made (so the HTML is drawn only while the text still has that quote).
#[derive(Clone, Copy)]
pub struct Quote<'a> {
    pub plain: &'a str,
    pub html: &'a str,
}

/// An identity's signature: its plain text, and its HTML when the server has one.
#[derive(Clone, Copy)]
pub struct Signature<'a> {
    pub plain: &'a str,
    pub html: &'a str,
}

/// What the HTML version draws that the plain text does not carry itself.
#[derive(Default, Clone, Copy)]
pub struct Extras<'a> {
    pub quote: Option<Quote<'a>>,
    pub signature: Option<Signature<'a>>,
    /// How the user's own text is drawn (see [`TextFormat`]). Never the quote, never the signature.
    pub formats: &'a [TextFormat],
}

/// The plain-text body as Gmail's HTML alternative.
pub fn body_html(text: &str) -> String {
    body_html_with(text, Extras::default())
}

/// The plain-text body as Gmail's HTML alternative, with the quote and the signature the draft
/// was made with. A quote the user changed is drawn from the plain text, as is a signature that
/// is no longer exactly the identity's.
pub fn body_html_with(text: &str, extras: Extras<'_>) -> String {
    // The text as it is drawn (one kind of line ending), with the formats moved with it.
    let (text, formats) = normalize(text, extras.formats);
    let spans = spans(&text, &formats);
    // The quote as it was made, still standing: the original's own HTML takes the place of the
    // flattened text, and what the user wrote around it stays the user's own text.
    if let Some(quote) = extras.quote.filter(|q| !q.html.trim().is_empty()) {
        let plain = quote.plain.replace("\r\n", "\n");
        if let Some(at) = quote_at(&text, &plain) {
            let mut out = String::from("<div dir=\"ltr\">");
            out.push_str(&render_chunk_at(&lines(&text[..at]), 0, extras.signature, &spans));
            out.push_str("</div>");
            out.push_str(&html_quote(&plain, quote.html));
            let after = &text[at + plain.len()..];
            if !after.trim().is_empty() {
                out.push_str(&render_tail_at(&lines(after), at + plain.len(), extras.signature, &spans));
            }
            return out;
        }
    }
    let lines = lines(&text);
    let mut out = String::from("<div dir=\"ltr\">");
    match region_start(&lines) {
        None => out.push_str(&render_chunk_at(&lines, 0, extras.signature, &spans)),
        Some(Start::Quote { at }) => {
            out.push_str(&render_chunk_at(&lines[..at], 0, extras.signature, &spans));
            out.push_str("</div>");
            let end = quote_run_end(&lines, at + 1);
            out.push_str(&quote_block(&lines[at], &lines[at + 1..end]));
            // What follows the quote is the user's own text again: an answer below the quote
            // must never be hidden behind Gmail's "...".
            out.push_str(&render_tail_at(&lines[end..], line_offset(&lines, end), extras.signature, &spans));
            return out;
        }
        Some(Start::Forward { at }) => {
            out.push_str(&render_chunk_at(&lines[..at], 0, extras.signature, &spans));
            out.push_str("</div>");
            out.push_str(&forward_block(&lines[at..], extras.signature));
            return out;
        }
    }
    out.push_str("</div>");
    out
}

/// The plain text as it is sent: the body, with the address of a link written after the text it
/// covers when that text does not show the address. Only the user's own text is touched, never
/// the quote or the signature. `quote_plain` is the quote the HTML part still holds (if any).
pub fn plain_with_links(text: &str, formats: &[TextFormat], _quote_plain: Option<&str>) -> String {
    if formats.is_empty() {
        return text.to_string();
    }
    // The offsets are measured on the text as it is drawn, as in the HTML (see [`normalize`]).
    let (text, formats) = normalize(text, formats);
    let text = text.as_str();
    let formats = formats.as_slice();
    let parts = own_parts(text);
    let mut inserts: Vec<(usize, String)> = Vec::new();
    for f in formats {
        let FormatKind::Link { url } = &f.kind else { continue };
        if !is_linkable(url) {
            continue;
        }
        let (Some(start), Some(stop)) = (unit_to_byte(text, f.start), unit_to_byte(text, f.end)) else { continue };
        // Only the user's own words carry an address, never the quote or the signature.
        if start >= stop || !parts.iter().any(|p| p.start <= start && stop <= p.end) {
            continue;
        }
        let label = text[start..stop].trim();
        if label.eq_ignore_ascii_case(url.trim()) {
            continue;
        }
        inserts.push((stop, format!(" <{}>", url.trim())));
    }
    if inserts.is_empty() {
        return text.to_string();
    }
    inserts.sort_by_key(|(at, _)| *at);
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for (pos, add) in inserts {
        // A second link ending inside one already written is skipped, never doubled.
        if pos < at {
            continue;
        }
        out.push_str(&text[at..pos]);
        out.push_str(&add);
        at = pos;
    }
    out.push_str(&text[at..]);
    out
}

/// Where a link may be written in the plain part: the parts of the text that are the user's own —
/// above the quote and below it — each cut at its own "-- " line. The quote itself (attribution and
/// quoted lines, or a whole forward) is not one of them.
fn own_parts(text: &str) -> Vec<Range<usize>> {
    let lines = lines(text);
    let (quote_line, quote_end) = match region_start(&lines) {
        Some(Start::Quote { at }) => (at, quote_run_end(&lines, at + 1)),
        Some(Start::Forward { at }) => (at, lines.len()),
        None => (lines.len(), lines.len()),
    };
    let mut parts = Vec::with_capacity(2);
    parts.push(own_part(&lines, 0, quote_line, line_offset(&lines, quote_line)));
    let after = quote_end.min(lines.len());
    parts.push(own_part(&lines, after, lines.len(), text.len()));
    parts.retain(|p| p.start < p.end);
    parts
}

/// One part of the user's own text: the lines `from..to`, ending at the last "-- " line among them
/// (or at `end` when there is none).
fn own_part(lines: &[String], from: usize, to: usize, end: usize) -> Range<usize> {
    let signature = (from..to.min(lines.len())).rev().find(|&i| is_signature_line(&lines[i]));
    let start = line_offset(lines, from.min(lines.len()));
    let stop = signature.map_or(end, |i| line_offset(lines, i));
    start..stop
}

/// One format over byte offsets of the body (made from its UTF-16 ranges).
#[derive(Clone, PartialEq)]
struct Span {
    start: usize,
    end: usize,
    kind: FormatKind,
}

impl Span {
    fn open(&self) -> String {
        match &self.kind {
            FormatKind::Bold => "<b>".to_string(),
            FormatKind::Italic => "<i>".to_string(),
            FormatKind::Underline => "<u>".to_string(),
            FormatKind::Link { url } => format!("<a href=\"{}\">", escape(url.trim())),
        }
    }

    fn close(&self) -> &'static str {
        match &self.kind {
            FormatKind::Bold => "</b>",
            FormatKind::Italic => "</i>",
            FormatKind::Underline => "</u>",
            FormatKind::Link { .. } => "</a>",
        }
    }
}

/// The body's formats as byte spans: a range off the text, inside a surrogate pair, empty or of
/// a link that may not be drawn is dropped, and so is a link that runs into another.
fn spans(text: &str, formats: &[TextFormat]) -> Vec<Span> {
    let mut out: Vec<Span> = Vec::new();
    let mut links: Vec<Range<usize>> = Vec::new();
    for f in formats {
        let kind = f.kind.clone();
        if let FormatKind::Link { url } = &kind {
            if !is_linkable(url) {
                continue;
            }
        }
        let (Some(start), Some(end)) = (unit_to_byte(text, f.start), unit_to_byte(text, f.end)) else { continue };
        if start >= end {
            continue;
        }
        if matches!(kind, FormatKind::Link { .. }) {
            if links.iter().any(|l| l.start < end && start < l.end) {
                continue;
            }
            links.push(start..end);
        }
        out.push(Span { start, end, kind });
    }
    out
}

/// The byte offset of a UTF-16 code unit in `text`; `None` when it is past the end or inside a
/// character (a surrogate pair).
fn unit_to_byte(text: &str, unit: u32) -> Option<usize> {
    let mut at: u32 = 0;
    for (byte, c) in text.char_indices() {
        if at == unit {
            return Some(byte);
        }
        at += c.len_utf16() as u32;
        if at > unit {
            return None;
        }
    }
    (at == unit).then_some(text.len())
}

/// Whether a link may be drawn: only http, https and mailto, and only with something after the
/// scheme. Anything else (a script address, a bare word) stays plain text.
fn is_linkable(url: &str) -> bool {
    let url = url.trim().to_ascii_lowercase();
    ["http://", "https://"].iter().any(|p| url.starts_with(p) && url.len() > p.len())
        || (url.starts_with("mailto:") && url.len() > "mailto:".len())
}

/// Whether the plain quote still stands in `text` exactly as it was made.
pub fn quote_stands(text: &str, plain: &str) -> bool {
    quote_at(&text.replace("\r\n", "\n"), &plain.replace("\r\n", "\n")).is_some()
}

/// The formats moved by one change to the text, as a signature swapped for another moves the text
/// below it: at unit `at`, `removed` units became `inserted`. A range that covered changed text
/// keeps the part of it that is left, and an empty one is dropped.
pub fn shift(formats: &[TextFormat], at: usize, removed: usize, inserted: usize) -> Vec<TextFormat> {
    let map = |unit: u32| -> u32 {
        let unit = unit as usize;
        let moved = if unit >= at.saturating_add(removed) {
            unit + inserted - removed
        } else if unit > at {
            at
        } else {
            unit
        };
        moved as u32
    };
    formats
        .iter()
        .filter_map(|f| {
            let (start, end) = (map(f.start), map(f.end));
            (start < end).then(|| TextFormat { start, end, kind: f.kind.clone() })
        })
        .collect()
}

/// The text with one kind of line ending and the formats moved with it: a Windows line ending
/// costs one UTF-16 unit that the ranges after it no longer count. A text with no "\r\n" is
/// returned as it is (borrowed), which is the usual case.
pub fn normalize(text: &str, formats: &[TextFormat]) -> (String, Vec<TextFormat>) {
    if !text.contains('\r') {
        return (text.to_string(), formats.to_vec());
    }
    // Where every boundary of the text lands once the "\r" of a "\r\n" is gone.
    let mut map: Vec<u32> = vec![0];
    let mut normal: u32 = 0;
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\r' && chars.peek() == Some(&'\n') {
            // The unit is dropped: the boundary after it is the one before it.
            map.push(normal);
            continue;
        }
        out.push(c);
        for _ in 0..c.len_utf16() {
            normal += 1;
            map.push(normal);
        }
    }
    let at = |unit: u32| map.get(unit as usize).copied();
    let moved = formats
        .iter()
        .filter_map(|f| {
            // A range past the end of the text is dropped, as in the text that never had a "\r".
            let (start, end) = (at(f.start)?, at(f.end)?);
            (start < end).then(|| TextFormat { start, end, kind: f.kind.clone() })
        })
        .collect();
    (out, moved)
}

/// Where `plain` (with one kind of line ending) starts in `text`, last first.
fn quote_at(text: &str, plain: &str) -> Option<usize> {
    if plain.trim().is_empty() {
        return None;
    }
    text.rfind(plain)
}

/// The lines of a text, with its line endings made one.
fn lines(text: &str) -> Vec<String> {
    text.split('\n').map(str::to_string).collect()
}

/// The first line of `lines` that is not blank, with where it is.
fn first_line(lines: &[String]) -> Option<(usize, &String)> {
    lines.iter().enumerate().find(|(_, l)| !l.trim().is_empty())
}

/// The quote in Gmail's container: the attribution (or the forward header) and the original's
/// own HTML. A reply's HTML is inside the blockquote the "..." folds; a forward's is not, as
/// Gmail does not wrap what is forwarded in one.
fn html_quote(plain: &str, html: &str) -> String {
    let lines = lines(plain);
    let start = first_line(&lines).map_or(0, |(at, _)| at);
    let lines = lines.get(start..).unwrap_or(&[]);
    let mut out = String::from("<br><div class=\"gmail_quote gmail_quote_container\">");
    match lines.first() {
        Some(line) if is_forward_separator(line) => {
            out.push_str("<div dir=\"ltr\" class=\"gmail_attr\">");
            out.push_str(FORWARD_SEPARATOR);
            out.push_str("<br>");
            let mut at = 1;
            while let Some(line) = lines.get(at) {
                if line.trim().is_empty() {
                    break;
                }
                out.push_str(&forward_header(line));
                out.push_str("<br>");
                at += 1;
            }
            out.push_str("</div><br><br>");
            out.push_str(html);
            out.push_str("</div>");
            return out;
        }
        Some(line) if is_attribution(line) => {
            out.push_str("<div dir=\"ltr\" class=\"gmail_attr\">");
            out.push_str(&render_line(line));
            out.push_str("<br></div>");
        }
        _ => {}
    }
    out.push_str("<blockquote class=\"gmail_quote\" style=\"");
    out.push_str(QUOTE_STYLE);
    out.push_str("\">");
    out.push_str(html);
    out.push_str("</blockquote></div>");
    out
}

/// Where the part that is not the user's own text begins: a reply's quote, which starts at its
/// attribution line ("... wrote:"), or a forwarded message, which starts at Gmail's separator.
/// A line that merely begins with ">" is the sender's own text, not a quote.
enum Start {
    Quote { at: usize },
    Forward { at: usize },
}

/// The first line of a quote (its attribution) or of a forward.
fn region_start(lines: &[String]) -> Option<Start> {
    for (at, line) in lines.iter().enumerate() {
        if is_forward_separator(line) {
            return Some(Start::Forward { at });
        }
        if is_attribution(line) && next_non_blank(lines, at + 1).is_some_and(|l| l.starts_with('>')) {
            return Some(Start::Quote { at });
        }
    }
    None
}

/// The first line at or after `from` that is not blank.
fn next_non_blank(lines: &[String], from: usize) -> Option<&String> {
    lines.get(from..)?.iter().find(|l| !l.trim().is_empty())
}

fn is_attribution(line: &str) -> bool {
    line.trim_end().ends_with("wrote:")
}

fn is_forward_separator(line: &str) -> bool {
    let line = line.trim();
    line.eq_ignore_ascii_case(FORWARD_SEPARATOR) || line.eq_ignore_ascii_case("---------- Forwarded message ----------")
}

fn is_signature_line(line: &str) -> bool {
    line == "-- " || line == "--"
}

/// A reply's quote: Gmail's container and attribution, then the quoted lines with one level of
/// ">" taken off, rendered as Gmail renders nested quotes.
fn quote_block(attr: &str, lines: &[String]) -> String {
    let mut stripped: Vec<String> = lines.iter().map(|l| strip_quote(l)).collect();
    trim_trailing_blank(&mut stripped);
    let mut out = String::from("<br><div class=\"gmail_quote gmail_quote_container\">");
    out.push_str("<div dir=\"ltr\" class=\"gmail_attr\">");
    out.push_str(&render_line(attr));
    out.push_str("<br></div>");
    out.push_str("<blockquote class=\"gmail_quote\" style=\"");
    out.push_str(QUOTE_STYLE);
    out.push_str("\">");
    out.push_str(&render_quoted(&stripped));
    out.push_str("</blockquote></div>");
    out
}

/// The end (exclusive) of the run of quoted lines at `from`: the ">" lines and the blank lines
/// between them while more ">" lines follow. A blank line with no ">" after it ends the run, as
/// does any other line.
fn quote_run_end(lines: &[String], from: usize) -> usize {
    let mut end = from;
    let mut at = from;
    while at < lines.len() {
        if lines[at].starts_with('>') {
            end = at + 1;
            at += 1;
        } else if lines[at].trim().is_empty() {
            let mut next = at + 1;
            while next < lines.len() && lines[next].trim().is_empty() {
                next += 1;
            }
            if next < lines.len() && lines[next].starts_with('>') {
                at = next;
            } else {
                break;
            }
        } else {
            break;
        }
    }
    end
}

/// The user's own text after a quote, in a div of its own, with its formatting. `at` is where
/// its first line begins in the body.
fn render_tail_at(lines: &[String], at: usize, signature: Option<Signature<'_>>, spans: &[Span]) -> String {
    let start = lines.iter().position(|l| !l.trim().is_empty()).unwrap_or(lines.len());
    let end = lines.iter().rposition(|l| !l.trim().is_empty()).map_or(start, |i| i + 1);
    if start >= end {
        String::new()
    } else {
        let offset = at + line_offset(lines, start);
        format!("<div dir=\"ltr\"><br>{}</div>", render_chunk_at(&lines[start..end], offset, signature, spans))
    }
}

/// How deep a nested quote is drawn as blockquotes. Deeper lines are text with their ">" kept,
/// so a line of ten thousand ">" costs a few copies of one line, not a stack per level.
const MAX_NESTING: usize = 20;

/// Quoted lines (already one level unmarked): text lines stay text, runs that still start with
/// ">" become a nested blockquote, and a "... wrote:" line right before such a run is kept as
/// the nested quote's attribution.
fn render_quoted(lines: &[String]) -> String {
    render_quoted_within(lines, 0)
}

fn render_quoted_within(lines: &[String], depth: usize) -> String {
    if depth >= MAX_NESTING {
        return render_lines(lines);
    }
    let mut out = String::new();
    let mut from = 0;
    let mut at = 0;
    while at < lines.len() {
        if !lines[at].starts_with('>') {
            at += 1;
            continue;
        }
        let run = at;
        while at < lines.len() && lines[at].starts_with('>') {
            at += 1;
        }
        let mut attr = run;
        while attr > from && lines[attr - 1].trim().is_empty() {
            attr -= 1;
        }
        let attr = (attr > from && is_attribution(&lines[attr - 1])).then(|| attr - 1);
        out.push_str(&render_lines(&lines[from..attr.unwrap_or(run)]));
        let nested = attr.is_some();
        if let Some(attr) = attr {
            out.push_str("<div class=\"gmail_quote\"><div dir=\"ltr\" class=\"gmail_attr\">");
            out.push_str(&render_line(&lines[attr]));
            out.push_str("<br></div>");
        }
        out.push_str("<blockquote class=\"gmail_quote\" style=\"");
        out.push_str(QUOTE_STYLE);
        out.push_str("\">");
        let inner: Vec<String> = lines[run..at].iter().map(|l| strip_quote(l)).collect();
        out.push_str(&render_quoted_within(&inner, depth + 1));
        out.push_str("</blockquote>");
        if nested {
            out.push_str("</div>");
        }
        from = at;
    }
    out.push_str(&render_lines(&lines[from..]));
    out
}

/// One level of ">" and one space after it, if there is one.
fn strip_quote(line: &str) -> String {
    match line.strip_prefix('>') {
        Some(rest) => rest.strip_prefix(' ').unwrap_or(rest).to_string(),
        None => line.to_string(),
    }
}

/// A forwarded message: Gmail's separator and header block, then the forwarded text (and the
/// user's own signature after it). Gmail puts a forward's text in the container as it is, with
/// no blockquote around it, so the forward does not look like something being replied to.
fn forward_block(lines: &[String], signature: Option<Signature<'_>>) -> String {
    let mut out = String::from("<br><div class=\"gmail_quote gmail_quote_container\">");
    out.push_str("<div dir=\"ltr\" class=\"gmail_attr\">");
    out.push_str(FORWARD_SEPARATOR);
    out.push_str("<br>");
    let mut at = 1;
    while let Some(line) = lines.get(at) {
        if line.trim().is_empty() {
            break;
        }
        out.push_str(&forward_header(line));
        out.push_str("<br>");
        at += 1;
    }
    while lines.get(at).is_some_and(|l| l.trim().is_empty()) {
        at += 1;
    }
    out.push_str("</div><br><br>");
    out.push_str(&render_chunk(lines.get(at..).unwrap_or(&[]), signature));
    out.push_str("</div>");
    out
}

/// One line of a forward's header, with the name and address of `From:` marked up as Gmail does.
fn forward_header(line: &str) -> String {
    let Some((name, value)) = line.split_once(':') else { return render_line(line) };
    if name.trim().eq_ignore_ascii_case("from") {
        return format!("{}: {}", render_line(name), from_with_address(value));
    }
    format!("{}: {}", render_line(name), render_line(value.trim_start()))
}

/// `Name <addr>` as Gmail shows it in a forwarded message's From line; an address alone when
/// there is no name.
fn from_with_address(value: &str) -> String {
    let value = value.trim();
    if let (Some(open), Some(close)) = (value.rfind('<'), value.rfind('>')) {
        if open < close && close + 1 == value.len() {
            let name = value[..open].trim().trim_matches('"').trim();
            let addr = value[open + 1..close].trim();
            if addr.contains('@') {
                if name.is_empty() {
                    return escape(addr);
                }
                return format!(
                    "<strong class=\"gmail_sendername\" dir=\"auto\">{}</strong> <span dir=\"auto\">&lt;{}&gt;</span>",
                    escape(name),
                    escape(addr)
                );
            }
        }
    }
    escape(value)
}

/// The user's own text with its signature: text lines as Gmail writes them, the last "-- " line
/// and what follows as Gmail's signature block. The identity's HTML signature takes the place of
/// the plain lines only while those are still exactly its text.
fn render_chunk(lines: &[String], signature: Option<Signature<'_>>) -> String {
    render_chunk_at(lines, 0, signature, &[])
}

/// [`render_chunk`] with the user's formatting and lists, whose lines begin at byte `at` of the
/// body. The signature is the identity's text, never formatted.
fn render_chunk_at(lines: &[String], at: usize, signature: Option<Signature<'_>>, spans: &[Span]) -> String {
    let mut end = lines.len();
    while end > 0 && lines[end - 1].trim().is_empty() {
        end -= 1;
    }
    let lines = &lines[..end];
    match lines.iter().rposition(|l| is_signature_line(l)) {
        Some(sig) => {
            let mut signature_lines: Vec<String> = lines.get(sig + 1..).unwrap_or(&[]).to_vec();
            trim_trailing_blank(&mut signature_lines);
            let mut out = render_lines_styled(&lines[..sig], at, spans);
            // Gmail's own break before the "-- " line.
            out.push_str("<br clear=\"all\">");
            out.push_str("<span class=\"gmail_signature_prefix\">-- </span><br>");
            out.push_str("<div dir=\"ltr\" class=\"gmail_signature\">");
            // Balanced and harmless whatever the identity holds: an open comment, table or link in
            // it would otherwise swallow the quote that follows.
            match signature.and_then(|sig| identity_signature(&signature_lines, sig)) {
                Some(cleaned) => out.push_str(&cleaned),
                None => out.push_str(&render_lines(&signature_lines)),
            }
            out.push_str("</div>");
            out
        }
        None => render_lines_styled(lines, at, spans),
    }
}

/// The identity's HTML signature, cleaned, when the lines under the "-- " line are still exactly
/// the identity's signature and that HTML says what its text does. A stale HTML signature (one
/// left from an older text) is never sent. The comparison is made on the cleaned HTML, the one
/// that is sent: what the cleaner drops (a comment, a script, a hidden head) is not compared.
fn identity_signature(lines: &[String], sig: Signature<'_>) -> Option<String> {
    let plain = sig.plain.replace("\r\n", "\n");
    if sig.html.trim().is_empty() || plain.trim().is_empty() {
        return None;
    }
    let cleaned = super::clean::clean(sig.html, &[]);
    let shown = squash(&html_to_text(&cleaned));
    let text = squash(&plain);
    // The identity's own two versions must agree: an HTML one left over from another text is not
    // a version of this signature.
    if shown != text {
        return None;
    }
    // And the draft must still carry it, as text.
    (squash(&lines.join("\n")) == text).then_some(cleaned)
}

/// A rendering as words: case and runs of whitespace make no difference.
fn squash(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

fn trim_trailing_blank(lines: &mut Vec<String>) {
    while lines.last().is_some_and(|l| l.trim().is_empty()) {
        lines.pop();
    }
}

/// Text lines joined as Gmail joins them: a line break between lines, an empty line is one.
fn render_lines(lines: &[String]) -> String {
    lines.iter().map(|l| render_line(l)).collect::<Vec<_>>().join("<br>")
}

/// A bulleted or numbered line of the user's own text.
#[derive(Clone, Copy, PartialEq)]
enum ListKind {
    Bullet,
    Number,
}

/// The item of a line that begins with "• " or with a number and ". ": its kind, the number it
/// carries (none for a bullet) and its own text.
fn list_item(line: &str) -> Option<(ListKind, Option<u32>, &str)> {
    if let Some(rest) = line.strip_prefix("\u{2022} ") {
        return Some((ListKind::Bullet, None, rest));
    }
    let digits = line.find(|c: char| !c.is_ascii_digit())?;
    if digits == 0 {
        return None;
    }
    let rest = line.get(digits..)?.strip_prefix(". ")?;
    // A number too large for a list is taken as the largest there is, so the line is still read
    // as one: nothing overflows when the next number is compared with this one.
    Some((ListKind::Number, Some(line[..digits].parse().unwrap_or(u32::MAX)), rest))
}

/// The byte offset of line `index` of `lines`.
fn line_offset(lines: &[String], index: usize) -> usize {
    lines.get(..index).unwrap_or_default().iter().map(|l| l.len() + 1).sum()
}

/// The opening tag of a list, with the number its first item carries so the reader sees the same
/// number the text does.
fn open_list(out: &mut String, kind: ListKind, number: Option<u32>) {
    match (kind, number) {
        (ListKind::Bullet, _) => out.push_str("<ul>"),
        (ListKind::Number, Some(n)) if n != 1 => out.push_str(&format!("<ol start=\"{n}\">")),
        _ => out.push_str("<ol>"),
    }
}

fn close_list(out: &mut String, kind: ListKind) {
    out.push_str(if kind == ListKind::Bullet { "</ul>" } else { "</ol>" });
}

/// The user's own lines as Gmail writes them, with its lists and the user's formatting. Lines
/// begin at byte `at` of the body, which is where their formats are measured from.
///
/// A numbered list continues only while the next number follows the one before it (1, 2, 3); any
/// other number starts a list of its own that begins with it, so "1. Bread", a blank line and
/// "2. Milk" reads as the text does instead of two items both numbered 1.
///
/// A list is a block: the line after it begins on a line of its own without a `<br>`, so a blank
/// line after a list is one `<br>` and no blank line is none, as Gmail shows it. (Before a list
/// the `<br>` that ends the line above draws nothing.)
fn render_lines_styled(lines: &[String], at: usize, spans: &[Span]) -> String {
    let mut out = String::new();
    let mut pos = at;
    let mut first = true;
    // The line before was the end of a list.
    let mut after_list = false;
    let mut i = 0;
    while i < lines.len() {
        let item = list_item(&lines[i]);
        if let Some((kind, _, _)) = item {
            if !first && !after_list {
                out.push_str("<br>");
            }
            let mut open: Option<ListKind> = None;
            let mut last: Option<u32> = None;
            while i < lines.len() {
                let Some((next, next_number, content)) = list_item(&lines[i]) else { break };
                match open {
                    Some(current) if next != current => break,
                    Some(ListKind::Number) => {
                        // Only a number that follows its predecessor continues the list. A huge
                        // number (u32::MAX) must not overflow, and a list that would end there
                        // simply starts a new one.
                        let follows =
                            matches!((last, next_number), (Some(prev), Some(n)) if prev.checked_add(1) == Some(n));
                        if !follows {
                            close_list(&mut out, ListKind::Number);
                            open = None;
                        }
                    }
                    _ => {}
                }
                if open.is_none() {
                    open_list(&mut out, next, next_number);
                    open = Some(next);
                }
                out.push_str("<li>");
                out.push_str(&render_line_at(content, pos + (lines[i].len() - content.len()), spans));
                out.push_str("</li>");
                last = next_number;
                pos += lines[i].len() + 1;
                i += 1;
            }
            close_list(&mut out, open.unwrap_or(kind));
            first = false;
            after_list = true;
            continue;
        }
        if !first && !after_list {
            out.push_str("<br>");
        }
        out.push_str(&render_line_at(&lines[i], pos, spans));
        pos += lines[i].len() + 1;
        i += 1;
        first = false;
        after_list = false;
    }
    out
}

/// One line of the user's own text. Its bare http and https addresses are found on the whole line
/// first, so a bold word inside one does not break it; the formatting is then drawn inside them
/// and in the text between them.
fn render_line_at(line: &str, at: usize, spans: &[Span]) -> String {
    let end = at + line.len();
    let line_spans: Vec<Span> = spans
        .iter()
        .filter_map(|s| {
            let (start, stop) = (s.start.max(at), s.end.min(end));
            (start < stop).then(|| Span { start: start - at, end: stop - at, kind: s.kind.clone() })
        })
        .collect();
    let mut out = String::with_capacity(line.len());
    for (start, stop, is_url) in url_pieces(line) {
        let piece = &line[start..stop];
        // A link the user made inside the address keeps its own `<a>`: two may not nest.
        let linked =
            line_spans.iter().any(|s| matches!(s.kind, FormatKind::Link { .. }) && s.start < stop && start < s.end);
        if is_url && !linked {
            out.push_str("<a href=\"");
            out.push_str(&escape(piece));
            out.push_str("\">");
            out.push_str(&styled_piece(piece, start, &line_spans));
            out.push_str("</a>");
        } else {
            out.push_str(&styled_piece(piece, start, &line_spans));
        }
    }
    out
}

/// `piece` (which begins at byte `at` of the line), escaped, with the formats that cover it opened
/// and closed so that they are always balanced, even where two ranges only partly overlap.
fn styled_piece(piece: &str, at: usize, spans: &[Span]) -> String {
    let offsets: Vec<Span> = spans
        .iter()
        .filter_map(|s| {
            let (start, stop) = (s.start.max(at), s.end.min(at + piece.len()));
            (start < stop).then(|| Span { start: start - at, end: stop - at, kind: s.kind.clone() })
        })
        .collect();
    if offsets.is_empty() {
        return escape(piece);
    }
    let mut points: Vec<usize> = vec![0, piece.len()];
    for s in &offsets {
        points.push(s.start);
        points.push(s.end);
    }
    points.sort_unstable();
    points.dedup();
    let mut out = String::with_capacity(piece.len());
    // The formats open now, in the order they were opened.
    let mut open: Vec<usize> = Vec::new();
    for pair in points.windows(2) {
        let (from, to) = (pair[0], pair[1]);
        if from >= to {
            continue;
        }
        // Everything that covers this whole piece. The points are every boundary, so a format
        // either covers a piece from end to end or not at all.
        let active: Vec<usize> =
            (0..offsets.len()).filter(|&i| offsets[i].start <= from && offsets[i].end >= to).collect();
        // A format that ends here closes; whatever was opened above it closes and opens again.
        while let Some(pos) = open.iter().rposition(|i| !active.contains(i)) {
            for &i in open[pos..].iter().rev() {
                out.push_str(offsets[i].close());
            }
            open.truncate(pos);
        }
        for &i in &active {
            if !open.contains(&i) {
                out.push_str(&offsets[i].open());
                open.push(i);
            }
        }
        out.push_str(&escape(&piece[from..to]));
    }
    for &i in open.iter().rev() {
        out.push_str(offsets[i].close());
    }
    out
}

/// One text line: escaped, with bare http and https addresses as links.
fn render_line(line: &str) -> String {
    render_line_at(line, 0, &[])
}

/// The pieces of a line: a bare http or https address (the address itself, with the punctuation
/// after it left as text) and the text between two of them, as `(start, end, is_an_address)`.
fn url_pieces(line: &str) -> Vec<(usize, usize, bool)> {
    let mut out = Vec::new();
    let mut plain = 0;
    let mut at = 0;
    while at < line.len() {
        let rest = &line[at..];
        let scheme = if rest.get(..8).is_some_and(|s| s.eq_ignore_ascii_case("https://")) {
            8
        } else if rest.get(..7).is_some_and(|s| s.eq_ignore_ascii_case("http://")) {
            7
        } else {
            0
        };
        if scheme == 0 {
            let c = rest.chars().next().expect("at is inside the line");
            at += c.len_utf8();
            continue;
        }
        let mut end = at;
        for (offset, c) in rest.char_indices() {
            if c.is_whitespace() || c == '<' || c == '>' {
                break;
            }
            end = at + offset + c.len_utf8();
        }
        let url_len = line[at..end].trim_end_matches(['.', ',', ';', ':', '!', '?', ')']).len();
        if url_len > scheme {
            if plain < at {
                out.push((plain, at, false));
            }
            out.push((at, at + url_len, true));
            plain = at + url_len;
        }
        at = end;
    }
    if plain < line.len() {
        out.push((plain, line.len(), false));
    }
    out
}

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        push_escaped(&mut out, c);
    }
    out
}

fn push_escaped(out: &mut String, c: char) {
    match c {
        '&' => out.push_str("&amp;"),
        '<' => out.push_str("&lt;"),
        '>' => out.push_str("&gt;"),
        '"' => out.push_str("&quot;"),
        '\'' => out.push_str("&#39;"),
        _ => out.push(c),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plain_message_is_the_text_in_a_div() {
        let html = body_html("Hello\n\nSee you");
        assert_eq!(html, "<div dir=\"ltr\">Hello<br><br>See you</div>");
    }

    #[test]
    fn a_signature_gets_gmails_markup() {
        let html = body_html("Hi\n\n-- \nAnn\nAcme");
        assert_eq!(
            html,
            "<div dir=\"ltr\">Hi<br><br clear=\"all\"><span class=\"gmail_signature_prefix\">-- </span><br>\
             <div dir=\"ltr\" class=\"gmail_signature\">Ann<br>Acme</div></div>"
        );
        assert_eq!(
            body_html("-- \nAnn"),
            "<div dir=\"ltr\"><br clear=\"all\"><span class=\"gmail_signature_prefix\">-- </span><br>\
             <div dir=\"ltr\" class=\"gmail_signature\">Ann</div></div>"
        );
    }

    #[test]
    fn a_reply_puts_the_quote_in_gmails_container() {
        let body = "\n\n-- \nMe\nAcme\n\nOn Tue, Nov 25, 2026 at 10:30 PM Ann <ann@x.org> wrote:\n> Hi\n> there";
        let html = body_html(body);
        assert_eq!(
            html,
            "<div dir=\"ltr\"><br><br clear=\"all\"><span class=\"gmail_signature_prefix\">-- </span><br>\
             <div dir=\"ltr\" class=\"gmail_signature\">Me<br>Acme</div></div>\
             <br><div class=\"gmail_quote gmail_quote_container\">\
             <div dir=\"ltr\" class=\"gmail_attr\">On Tue, Nov 25, 2026 at 10:30 PM Ann &lt;ann@x.org&gt; wrote:<br></div>\
             <blockquote class=\"gmail_quote\" style=\"margin:0px 0px 0px 0.8ex;border-left:1px solid rgb(204,204,204);padding-left:1ex\">\
             Hi<br>there</blockquote></div>"
        );
    }

    #[test]
    fn a_nested_quote_is_a_nested_blockquote_with_its_attribution() {
        let body = "Hi\n\nOn Tue, Nov 25, 2026 at 10:30 PM Ann <ann@x.org> wrote:\n> Mine\n> \n> On Mon, Nov 24, 2026 at 9:00 AM Bo <bo@x.org> wrote:\n> > Theirs";
        let html = body_html(body);
        assert!(html.contains("<blockquote class=\"gmail_quote\" style=\""));
        assert!(html.contains(
            "<div class=\"gmail_quote\"><div dir=\"ltr\" class=\"gmail_attr\">On Mon, Nov 24, 2026 at 9:00 AM Bo &lt;bo@x.org&gt; wrote:<br></div><blockquote class=\"gmail_quote\""
        ));
        assert!(html.contains(">Theirs</blockquote>"));
        assert!(html.ends_with("</blockquote></div>"));
    }

    /// Whether the first `needle` stands outside every blockquote (no blockquote is open at it).
    fn outside_any_blockquote(html: &str, needle: &str) -> bool {
        let at = html.find(needle).expect("the needle is in the html");
        html[..at].matches("<blockquote").count() == html[..at].matches("</blockquote>").count()
    }

    #[test]
    fn text_below_the_quote_is_the_users_own_and_not_folded() {
        let html = body_html("Hi\n\nOn Tue, Nov 25, 2026 at 10:30 PM Ann <ann@x.org> wrote:\n> quoted\n\nMy answer");
        let close = html.find("</blockquote></div>").expect("the quote container is closed");
        assert_eq!(&html[close..], "</blockquote></div><div dir=\"ltr\"><br>My answer</div>");
        assert!(outside_any_blockquote(&html, "My answer"), "{html}");
        assert_eq!(html.matches("gmail_quote_container").count(), 1, "{html}");
        // Bottom-posting: no text above the quote, the answer below it is still the user's.
        let html = body_html("\n\nOn Tue, Nov 25, 2026 at 10:30 PM Ann <ann@x.org> wrote:\n> q\n\nAnswer");
        assert!(outside_any_blockquote(&html, "Answer"), "{html}");
        assert_eq!(html.matches("gmail_quote_container").count(), 1, "{html}");
        assert!(!html[html.find("</blockquote></div>").unwrap()..].contains("<blockquote"), "{html}");
    }

    #[test]
    fn an_inline_reply_keeps_every_answer_outside_the_quotes() {
        let html = body_html(
            "On Tue, Nov 25, 2026 at 10:30 PM Ann <ann@x.org> wrote:\n> a\n\nmy answer\n\n> b\n\nmy second answer",
        );
        assert_eq!(html.matches("gmail_quote_container").count(), 1, "{html}");
        assert_eq!(html.matches("<blockquote").count(), 1, "{html}");
        assert!(outside_any_blockquote(&html, "my answer"), "{html}");
        assert!(outside_any_blockquote(&html, "my second answer"), "{html}");
        let first_quote = html.find(">a<").expect("the first quote");
        let first_answer = html.find("my answer").expect("the first answer");
        let second_quote = html.find("&gt; b").expect("the second quote, which is the user's text now");
        let second_answer = html.find("my second answer").expect("the second answer");
        assert!(first_quote < first_answer && first_answer < second_quote && second_quote < second_answer, "{html}");
    }

    #[test]
    fn a_gt_line_in_the_senders_own_text_is_not_a_quote() {
        assert_eq!(body_html("Forecast\n>30 degrees"), "<div dir=\"ltr\">Forecast<br>&gt;30 degrees</div>");
        // Only a "... wrote:" line just above a ">" line begins a quote.
        assert_eq!(body_html("> quoted?\n\nOn Tue, Nov 25, 2026 at 10:30 PM Ann <ann@x.org> wrote:\n> yes"),
            "<div dir=\"ltr\">&gt; quoted?</div><br><div class=\"gmail_quote gmail_quote_container\">\
             <div dir=\"ltr\" class=\"gmail_attr\">On Tue, Nov 25, 2026 at 10:30 PM Ann &lt;ann@x.org&gt; wrote:<br></div>\
             <blockquote class=\"gmail_quote\" style=\"margin:0px 0px 0px 0.8ex;border-left:1px solid rgb(204,204,204);padding-left:1ex\">yes</blockquote></div>");
        // A "wrote:" line with nothing quoted under it is ordinary text too.
        assert_eq!(body_html("I wrote:\nnothing yet"), "<div dir=\"ltr\">I wrote:<br>nothing yet</div>");
    }

    #[test]
    fn a_line_quoted_deeply_more_times_than_we_draw_is_text() {
        // Ten thousand levels of quoting used to recurse once per level; the stack in a send
        // pass is small, so the nesting stops and the ">" that are left are text.
        let deep =
            format!("Hi\n\nOn Tue, Nov 25, 2026 at 10:30 PM Ann <ann@x.org> wrote:\n{}deep", ">".repeat(100_000));
        let start = std::time::Instant::now();
        let html = body_html(&deep);
        assert!(start.elapsed() < std::time::Duration::from_secs(5), "{:?}", start.elapsed());
        assert_eq!(html.matches("<blockquote").count(), 21, "one and twenty levels, no more");
        assert!(html.matches("&gt;").count() > 99_000, "{}", html.matches("&gt;").count());
        let closings = format!("&gt;deep{}</div>", "</blockquote>".repeat(21));
        assert!(html.ends_with(&closings), "{html:.200}");
        // A few levels are still drawn as nested blockquotes.
        let three = format!("On Tue, Nov 25, 2026 at 10:30 PM Ann <ann@x.org> wrote:\n{}x", "> ".repeat(3));
        assert_eq!(body_html(&three).matches("<blockquote").count(), 3);
        assert!(body_html(&three).contains("x</blockquote></blockquote></blockquote>"));
    }

    #[test]
    fn a_forward_gets_the_header_block_and_the_text() {
        let body = "Look\n\n---------- Forwarded message ----------\nFrom: Ann <ann@x.org>\n\
                    Date: Tue, Nov 25, 2026 at 10:30 PM\nSubject: Plans\nTo: Me <me@x.org>\nCc: Cy <cy@x.org>\n\nHello\n\n-- \nMe\nAcme";
        let html = body_html(body);
        assert_eq!(
            html,
            "<div dir=\"ltr\">Look</div>\
             <br><div class=\"gmail_quote gmail_quote_container\"><div dir=\"ltr\" class=\"gmail_attr\">\
             ---------- Forwarded message ---------<br>\
             From: <strong class=\"gmail_sendername\" dir=\"auto\">Ann</strong> <span dir=\"auto\">&lt;ann@x.org&gt;</span><br>\
             Date: Tue, Nov 25, 2026 at 10:30 PM<br>Subject: Plans<br>To: Me &lt;me@x.org&gt;<br>Cc: Cy &lt;cy@x.org&gt;<br>\
             </div><br><br>Hello<br><br clear=\"all\"><span class=\"gmail_signature_prefix\">-- </span><br>\
             <div dir=\"ltr\" class=\"gmail_signature\">Me<br>Acme</div></div>"
        );
    }

    #[test]
    fn a_forward_without_a_name_shows_the_address() {
        let body = "---------- Forwarded message ---------\nFrom: ann@x.org\nSubject: x\n\nBody";
        let html = body_html(body);
        assert!(html.contains("From: ann@x.org<br>"), "{html}");
        assert!(!html.contains("gmail_sendername"), "{html}");
    }

    #[test]
    fn special_characters_are_escaped_and_never_run() {
        let html = body_html("<script>alert(\"x\")</script> & 'a' > b");
        assert_eq!(
            html,
            "<div dir=\"ltr\">&lt;script&gt;alert(&quot;x&quot;)&lt;/script&gt; &amp; &#39;a&#39; &gt; b</div>"
        );
        assert!(!html.contains("<script>"));
    }

    #[test]
    fn a_bare_url_becomes_a_link() {
        let html = body_html("See https://example.org/a?b=1&c=2. Also http://x.test/y, ok");
        assert_eq!(
            html,
            "<div dir=\"ltr\">See <a href=\"https://example.org/a?b=1&amp;c=2\">https://example.org/a?b=1&amp;c=2</a>. \
             Also <a href=\"http://x.test/y\">http://x.test/y</a>, ok</div>"
        );
        assert_eq!(body_html("https://), []"), "<div dir=\"ltr\">https://), []</div>");
    }

    #[test]
    fn odd_input_is_text_and_never_a_panic() {
        assert_eq!(body_html("> only\n> quote"), "<div dir=\"ltr\">&gt; only<br>&gt; quote</div>");
        assert_eq!(
            body_html("-- "),
            "<div dir=\"ltr\"><br clear=\"all\"><span class=\"gmail_signature_prefix\">-- </span><br><div dir=\"ltr\" class=\"gmail_signature\"></div></div>"
        );
        assert_eq!(body_html(""), "<div dir=\"ltr\"></div>");
        assert_eq!(body_html("a\r\nb\r\n"), "<div dir=\"ltr\">a<br>b</div>");
        assert_eq!(body_html("wrote:\n> x"), "<div dir=\"ltr\"></div><br><div class=\"gmail_quote gmail_quote_container\"><div dir=\"ltr\" class=\"gmail_attr\">wrote:<br></div><blockquote class=\"gmail_quote\" style=\"margin:0px 0px 0px 0.8ex;border-left:1px solid rgb(204,204,204);padding-left:1ex\">x</blockquote></div>");
        // A message whose body is only a forward separator is still a forward.
        assert!(body_html(FORWARD_SEPARATOR).contains("gmail_quote_container"));
        // A character whose bytes could be cut by a careless slice of a URL.
        assert_eq!(
            body_html("http://x.test/\u{e9}"),
            "<div dir=\"ltr\"><a href=\"http://x.test/\u{e9}\">http://x.test/\u{e9}</a></div>"
        );
        assert!(!body_html(&"\u{0}".repeat(10)).is_empty());
    }

    const ATTRIBUTION: &str = "On Tue, Nov 25, 2026 at 10:30 PM Ann <ann@x.org> wrote:";
    const QUOTE: &str = "<table border=\"1\"><tr><td><a href=\"https://x.test\">Hi</a></td></tr></table>";

    #[test]
    fn a_reply_to_html_mail_quotes_that_html_itself() {
        let plain = format!("\n\n{ATTRIBUTION}\n> Hi\n> there");
        let body = format!("\n\n-- \nMe\nAcme{plain}");
        let html =
            body_html_with(&body, Extras { quote: Some(Quote { plain: &plain, html: QUOTE }), ..Default::default() });
        assert_eq!(
            html,
            format!(
                "<div dir=\"ltr\"><br><br clear=\"all\"><span class=\"gmail_signature_prefix\">-- </span><br>\
                 <div dir=\"ltr\" class=\"gmail_signature\">Me<br>Acme</div></div>\
                 <br><div class=\"gmail_quote gmail_quote_container\">\
                 <div dir=\"ltr\" class=\"gmail_attr\">On Tue, Nov 25, 2026 at 10:30 PM Ann \
                 &lt;ann@x.org&gt; wrote:<br></div>\
                 <blockquote class=\"gmail_quote\" style=\"{QUOTE_STYLE}\">{QUOTE}</blockquote></div>"
            )
        );
    }

    #[test]
    fn an_unbalanced_html_signature_does_not_swallow_the_quote() {
        let plain = format!("\n\n{ATTRIBUTION}\n> Hi\n> there");
        let body = format!("\n\n-- \nMe{plain}");
        for (signature, drawn) in [
            ("<div>Me<!--", "<div>Me</div>"),
            ("<table><tr><td>Me", "<table><tbody><tr><td>Me</td></tr></tbody></table>"),
            ("<a href=\"https://me.test\">Me", "<a href=\"https://me.test\">Me</a>"),
            ("<b onclick=\"x()\">Me</b><script>y()</script>", "<b>Me</b>"),
        ] {
            let sig = Signature { plain: "Me", html: signature };
            let html = body_html_with(
                &body,
                Extras {
                    quote: Some(Quote { plain: &plain, html: QUOTE }),
                    signature: Some(sig),
                    ..Default::default()
                },
            );
            assert!(
                html.contains(&format!("<div dir=\"ltr\" class=\"gmail_signature\">{drawn}</div></div><br>")),
                "{signature}: {html}"
            );
            assert!(html.ends_with(&format!("{QUOTE}</blockquote></div>")), "{signature}: {html}");
        }
    }

    #[test]
    fn a_quote_the_user_changed_is_drawn_from_the_text() {
        let plain = format!("\n\n{ATTRIBUTION}\n> Hi\n> there");
        let body = format!("\n\n-- \nMe\nAcme\n\n{ATTRIBUTION}\n> Hi\n> my own words");
        let html =
            body_html_with(&body, Extras { quote: Some(Quote { plain: &plain, html: QUOTE }), ..Default::default() });
        assert!(!html.contains("<table"), "{html}");
        assert!(html.contains("my own words"), "{html}");
        let attr = ATTRIBUTION.replace('<', "&lt;").replace('>', "&gt;");
        assert!(html.contains(&format!("<div dir=\"ltr\" class=\"gmail_attr\">{attr}<br></div>")), "{html}");
        assert!(!quote_stands(&body, &plain));
        assert!(quote_stands(&format!("\n\n-- \nMe\nAcme{plain}"), &plain));
        assert!(!quote_stands(&body, "  "));
    }

    #[test]
    fn an_answer_written_below_the_quote_stays_outside_it() {
        let plain = format!("\n\n{ATTRIBUTION}\n> Hi");
        let body = format!("{plain}\n\nThanks, all clear");
        let html =
            body_html_with(&body, Extras { quote: Some(Quote { plain: &plain, html: QUOTE }), ..Default::default() });
        assert!(outside_any_blockquote(&html, "Thanks, all clear"), "{html}");
        assert!(html.contains("</blockquote></div><div dir=\"ltr\"><br>Thanks, all clear</div>"), "{html}");
        assert!(html.contains(QUOTE), "{html}");
    }

    #[test]
    fn a_forward_with_the_signature_above_puts_it_before_gmails_header() {
        let header = "---------- Forwarded message ---------\nFrom: Ann <ann@x.org>\nSubject: Plans\n\nHello";
        let plain = format!("\n\n{header}");
        let body = format!("Look\n\n-- \nMe\nAcme{plain}");
        for html in [
            body_html(&body),
            body_html_with(
                &body,
                Extras { quote: Some(Quote { plain: &plain, html: "<p>Hello</p>" }), ..Default::default() },
            ),
        ] {
            let signature = html.find("gmail_signature\">Me<br>Acme</div>").expect("the signature is drawn");
            let forwarded = html.find("---------- Forwarded message ---------").expect("the header is drawn");
            assert!(signature < forwarded, "{html}");
            assert_eq!(html.matches("gmail_signature\"").count(), 1, "{html}");
        }
    }

    #[test]
    fn a_forward_to_html_mail_keeps_gmails_header_and_the_html() {
        let header = "---------- Forwarded message ---------\nFrom: Ann <ann@x.org>\n\
                      Date: Tue, Nov 25, 2026 at 10:30 PM\nSubject: Plans\nTo: Me <me@x.org>";
        let plain = format!("\n\n{header}\n\nHello");
        let body = format!("Look{plain}\n\n-- \nMe\nAcme");
        let html =
            body_html_with(&body, Extras { quote: Some(Quote { plain: &plain, html: QUOTE }), ..Default::default() });
        assert!(
            html.starts_with("<div dir=\"ltr\">Look</div><br><div class=\"gmail_quote gmail_quote_container\">"),
            "{html}"
        );
        assert!(html.contains("---------- Forwarded message ---------<br>"), "{html}");
        assert!(html.contains("<strong class=\"gmail_sendername\" dir=\"auto\">Ann</strong>"), "{html}");
        assert!(
            html.contains(&format!("</div><br><br>{QUOTE}</div>")),
            "a forward's content is not wrapped in a blockquote: {html}"
        );
        // The user's own signature after the forwarded mail is still the user's.
        assert!(html.ends_with("<div dir=\"ltr\"><br><br clear=\"all\"><span class=\"gmail_signature_prefix\">-- </span><br><div dir=\"ltr\" class=\"gmail_signature\">Me<br>Acme</div></div>"), "{html}");
    }

    #[test]
    fn the_identitys_html_signature_stands_in_for_its_text() {
        let sig = Signature { plain: "Me\nAcme", html: "<b>Me</b><br><span>Acme</span>" };
        let html = body_html_with("Hello\n\n-- \nMe\nAcme", Extras { signature: Some(sig), ..Default::default() });
        assert_eq!(
            html,
            "<div dir=\"ltr\">Hello<br><br clear=\"all\"><span class=\"gmail_signature_prefix\">-- </span><br>\
             <div dir=\"ltr\" class=\"gmail_signature\"><b>Me</b><br><span>Acme</span></div></div>"
        );
        // A signature the user changed, or an identity without an HTML one, stays the text.
        let changed =
            body_html_with("Hello\n\n-- \nMe\nAcme and more", Extras { signature: Some(sig), ..Default::default() });
        assert!(changed.contains("Me<br>Acme and more"), "{changed}");
        let none = Signature { plain: "Me\nAcme", html: "" };
        let plain = body_html_with("Hello\n\n-- \nMe\nAcme", Extras { signature: Some(none), ..Default::default() });
        assert!(!plain.contains("<b>Me</b>"), "{plain}");
        // Windows line endings in the signature itself are not a change.
        let crlf = Signature { plain: "Me\r\nAcme", html: "<b>Me</b><br>Acme" };
        let html = body_html_with("Hello\n\n-- \nMe\nAcme", Extras { signature: Some(crlf), ..Default::default() });
        assert!(html.contains("<b>Me</b>"), "{html}");
        // An identity whose HTML lays its text out differently is still the same signature.
        let laid_out = Signature { plain: "Me Acme\nSales", html: "<div><b>Me Acme</b><br>\nSales</div>" };
        let html = body_html_with("-- \nMe Acme\nSales", Extras { signature: Some(laid_out), ..Default::default() });
        assert!(html.contains("<div><b>Me Acme</b><br>\nSales</div>"), "{html}");
        // An HTML signature left from an older text says something else: it is not sent.
        let stale = Signature { plain: "Me Acme\nSales", html: "<div>Someone else</div>" };
        let html = body_html_with("-- \nMe Acme\nSales", Extras { signature: Some(stale), ..Default::default() });
        assert!(!html.contains("Someone else"), "{html}");
        assert!(html.contains("Me Acme<br>Sales"), "{html}");
        // It is judged as it is sent, cleaned: words the cleaner drops are not a difference, and
        // words only those parts carried are not taken for the signature.
        let extra = Signature { plain: "Me\nAcme", html: "<template>Old Corp</template><b>Me</b><br>Acme" };
        let html = body_html_with("-- \nMe\nAcme", Extras { signature: Some(extra), ..Default::default() });
        assert!(html.contains("<b>Me</b><br>Acme</div>"), "{html}");
        assert!(!html.contains("Old Corp"), "{html}");
        let hidden = Signature { plain: "Me\nAcme", html: "<template>Me Acme</template>Someone else" };
        let html = body_html_with("-- \nMe\nAcme", Extras { signature: Some(hidden), ..Default::default() });
        assert!(!html.contains("Someone else") && html.contains("Me<br>Acme"), "{html}");
    }

    // ---- formatting (rich text) ----

    fn fmt(start: u32, end: u32, kind: FormatKind) -> TextFormat {
        TextFormat { start, end, kind }
    }

    fn styled(text: &str, formats: &[TextFormat]) -> String {
        body_html_with(text, Extras { formats, ..Default::default() })
    }

    #[test]
    fn bold_italic_and_underline_are_wrapped_where_they_are() {
        let html = styled("Hi bold", &[fmt(3, 7, FormatKind::Bold)]);
        assert_eq!(html, "<div dir=\"ltr\">Hi <b>bold</b></div>");
        let html = styled(
            "Hi bold",
            &[fmt(3, 7, FormatKind::Bold), fmt(3, 7, FormatKind::Italic), fmt(3, 7, FormatKind::Underline)],
        );
        assert!(html.contains("<b><i><u>bold</u></i></b>"), "{html}");
        // Nothing of the text is dropped when a format is replaced by another.
        assert!(html.contains("Hi "), "{html}");
    }

    #[test]
    fn overlapping_ranges_are_split_so_the_tags_stay_balanced() {
        let html = styled("abcdef", &[fmt(0, 4, FormatKind::Bold), fmt(2, 6, FormatKind::Italic)]);
        assert_eq!(html, "<div dir=\"ltr\"><b>ab<i>cd</i></b><i>ef</i></div>");
        // The same range twice is not two different things.
        let twice = styled("abc", &[fmt(0, 2, FormatKind::Bold), fmt(0, 2, FormatKind::Bold)]);
        assert_eq!(twice, "<div dir=\"ltr\"><b><b>ab</b></b>c</div>");
    }

    #[test]
    fn formats_are_measured_in_utf16_units_as_kotlin_counts_them() {
        // The emoji is two code units, so "bold" starts at 3.
        let html = styled("\u{1F600} bold", &[fmt(3, 7, FormatKind::Bold)]);
        assert_eq!(html, "<div dir=\"ltr\">\u{1F600} <b>bold</b></div>");
        // Turkish letters are one unit each: "günler" in "İyi günler" starts at 4.
        let html = styled("İyi günler", &[fmt(4, 10, FormatKind::Italic)]);
        assert_eq!(html, "<div dir=\"ltr\">İyi <i>günler</i></div>");
        // A format over two lines is closed at each line break and drawn on both.
        let html = styled("one\ntwo", &[fmt(0, 7, FormatKind::Bold)]);
        assert_eq!(html, "<div dir=\"ltr\"><b>one</b><br><b>two</b></div>");
    }

    #[test]
    fn a_bad_range_is_dropped_and_never_panics() {
        let text = "\u{1F600} ok";
        for formats in [
            vec![fmt(0, 999, FormatKind::Bold)],
            vec![fmt(1, 2, FormatKind::Bold)], // inside the surrogate pair
            vec![fmt(3, 1, FormatKind::Bold)], // backwards
            vec![fmt(4, 4, FormatKind::Bold)], // empty
            vec![fmt(u32::MAX, u32::MAX, FormatKind::Bold)],
        ] {
            assert_eq!(styled(text, &formats), body_html(text), "{formats:?}");
        }
        // A range that runs past the text is out of bounds, and is dropped whole.
        let html = styled("abc", &[fmt(1, 99, FormatKind::Bold)]);
        assert_eq!(html, "<div dir=\"ltr\">abc</div>");
    }

    #[test]
    fn a_link_draws_only_http_https_and_mailto() {
        let html = styled("click here", &[fmt(0, 5, FormatKind::Link { url: "https://x.org".into() })]);
        assert_eq!(html, "<div dir=\"ltr\"><a href=\"https://x.org\">click</a> here</div>");
        let html = styled("see plan", &[fmt(4, 8, FormatKind::Link { url: "mailto:ann@x.org".into() })]);
        assert_eq!(html, "<div dir=\"ltr\">see <a href=\"mailto:ann@x.org\">plan</a></div>");
        // An address is escaped in the href as it is in the text.
        let html = styled("a", &[fmt(0, 1, FormatKind::Link { url: "https://x.org/?a=1&b=2".into() })]);
        assert_eq!(html, "<div dir=\"ltr\"><a href=\"https://x.org/?a=1&amp;b=2\">a</a></div>");
        // Anything else is plain text, and a link is not drawn inside another.
        for url in ["javascript:alert(1)", "data:text/html,x", "x.org", ""] {
            let html = styled("a", &[fmt(0, 1, FormatKind::Link { url: url.into() })]);
            assert_eq!(html, "<div dir=\"ltr\">a</div>", "{url}");
        }
        let html = styled(
            "abcd",
            &[
                fmt(0, 3, FormatKind::Link { url: "https://x.org".into() }),
                fmt(2, 4, FormatKind::Link { url: "https://y.org".into() }),
            ],
        );
        assert_eq!(html, "<div dir=\"ltr\"><a href=\"https://x.org\">abc</a>d</div>");
        // The text under a link is not also turned into one by its bare address.
        let html = styled("https://x.org", &[fmt(0, 13, FormatKind::Link { url: "https://x.org".into() })]);
        assert_eq!(html.matches("<a ").count(), 1, "{html}");
    }

    #[test]
    fn bullet_and_number_lines_become_lists() {
        assert_eq!(body_html("\u{2022} one\n\u{2022} two"), "<div dir=\"ltr\"><ul><li>one</li><li>two</li></ul></div>");
        assert_eq!(
            body_html("1. one\n2. two\n\nafter"),
            "<div dir=\"ltr\"><ol><li>one</li><li>two</li></ol><br>after</div>"
        );
        // Two runs, each in its own list, and a line that is not an item ends it.
        assert_eq!(body_html("\u{2022} a\n1. b"), "<div dir=\"ltr\"><ul><li>a</li></ul><ol><li>b</li></ol></div>");
        // A list is a block: no empty line around it that the text does not have, and one where it has one.
        assert_eq!(body_html("a\n\u{2022} b\nc"), "<div dir=\"ltr\">a<br><ul><li>b</li></ul>c</div>");
        assert_eq!(body_html("a\n\n\u{2022} b\n\nc"), "<div dir=\"ltr\">a<br><br><ul><li>b</li></ul><br>c</div>");
        // Formatting applies to the item's own text, not to the marker.
        let html = styled("\u{2022} one", &[fmt(2, 5, FormatKind::Bold)]);
        assert_eq!(html, "<div dir=\"ltr\"><ul><li><b>one</b></li></ul></div>");
        // A line of the quote is never made into a list of the user's.
        let quoted = body_html("Hi\n\nOn Tue, Nov 25, 2026 at 10:30 PM Ann <ann@x.org> wrote:\n> \u{2022} quoted");
        assert!(!quoted.contains("<ul>"), "{quoted}");
    }

    #[test]
    fn a_numbered_list_says_the_number_its_text_says() {
        // Two lists, each starting at the number its line carries, as the text reads.
        assert_eq!(
            body_html("1. Bread\n\n2. Milk"),
            "<div dir=\"ltr\"><ol><li>Bread</li></ol><br><ol start=\"2\"><li>Milk</li></ol></div>"
        );
        assert_eq!(
            body_html("Gündem:\n3. madde"),
            "<div dir=\"ltr\">Gündem:<br><ol start=\"3\"><li>madde</li></ol></div>"
        );
        // A number that does not follow the one before it starts a list of its own.
        assert_eq!(
            body_html("1. a\n2. b\n4. c\n5. d"),
            "<div dir=\"ltr\"><ol><li>a</li><li>b</li></ol><ol start=\"4\"><li>c</li><li>d</li></ol></div>"
        );
        // A list that begins at one keeps Gmail's plain tag.
        assert_eq!(body_html("1. a\n2. b"), "<div dir=\"ltr\"><ol><li>a</li><li>b</li></ol></div>");
        // Zero is carried as it is read; a leading zero is simply one.
        assert_eq!(body_html("0. a"), "<div dir=\"ltr\"><ol start=\"0\"><li>a</li></ol></div>");
        assert_eq!(body_html("01. a"), "<div dir=\"ltr\"><ol><li>a</li></ol></div>");
    }

    #[test]
    fn a_number_at_the_end_of_its_range_does_not_panic_or_overflow() {
        // The debug build turns overflow checks on, and a panic here would stop the send pass.
        let html = body_html("4294967295. a\n5. b");
        assert_eq!(
            html,
            "<div dir=\"ltr\"><ol start=\"4294967295\"><li>a</li></ol><ol start=\"5\"><li>b</li></ol></div>"
        );
        // A number larger than a list can carry is taken as the largest there is.
        let html = body_html("99999999999. a");
        assert_eq!(html, "<div dir=\"ltr\"><ol start=\"4294967295\"><li>a</li></ol></div>");
        // Two in a row of the largest, and the one before it, neither overflow.
        let html = body_html("4294967294. a\n4294967295. b");
        assert_eq!(html, "<div dir=\"ltr\"><ol start=\"4294967294\"><li>a</li><li>b</li></ol></div>");
    }

    #[test]
    fn an_address_is_linked_whole_even_when_a_bold_word_sits_inside_it() {
        let line = "see https://x.org/a now";
        let html = styled(line, &[fmt(8, 12, FormatKind::Bold)]);
        assert_eq!(
            html, "<div dir=\"ltr\">see <a href=\"https://x.org/a\">http<b>s://</b>x.org/a</a> now</div>",
            "{html}"
        );
        // A format over the whole address keeps one link around all of it.
        let html = styled(line, &[fmt(4, 19, FormatKind::Italic)]);
        assert_eq!(
            html, "<div dir=\"ltr\">see <a href=\"https://x.org/a\"><i>https://x.org/a</i></a> now</div>",
            "{html}"
        );
        // A link the user made inside the address is the one that is drawn, not two nested ones.
        let html = styled("https://x.org/a", &[fmt(8, 11, FormatKind::Link { url: "https://y.org".into() })]);
        assert_eq!(html.matches("<a ").count(), 1, "{html}");
        assert!(html.contains("href=\"https://y.org\""), "{html}");
    }

    #[test]
    fn windows_line_endings_are_counted_once_and_the_formats_follow() {
        // A draft written elsewhere: "one\r\ntwo three", the bold on "three" measured over that text.
        let raw = "one\r\ntwo three";
        let formats = [TextFormat { start: 9, end: 14, kind: FormatKind::Bold }];
        assert_eq!(normalize(raw, &formats).0, "one\ntwo three");
        assert_eq!(normalize(raw, &formats).1, [TextFormat { start: 8, end: 13, kind: FormatKind::Bold }]);
        // The HTML drawn from the raw text puts the bold on the same words.
        let html = body_html_with(raw, Extras { formats: &formats, ..Default::default() });
        assert_eq!(html, "<div dir=\"ltr\">one<br>two <b>three</b></div>", "{html}");
        // The plain part writes a link's address after the same words.
        let raw = "one\r\nsee the plan";
        let link = [TextFormat { start: 9, end: 12, kind: FormatKind::Link { url: "https://x.org".into() } }];
        assert_eq!(plain_with_links(raw, &link, None), "one\nsee the <https://x.org> plan");
        // A text without one is handed back as it is.
        assert_eq!(normalize("a\nb", &[]), ("a\nb".to_string(), Vec::new()));
        // A range past the end is dropped, as it is for a text that never had a "\r".
        let past = [TextFormat { start: 5, end: 99, kind: FormatKind::Bold }];
        assert!(normalize(raw, &past).1.is_empty());
        assert_eq!(
            body_html_with(raw, Extras { formats: &past, ..Default::default() }),
            body_html("one\nsee the plan")
        );
    }

    #[test]
    fn an_answer_below_the_quote_keeps_its_formatting() {
        let body = "On Tue, Nov 25, 2026 at 10:30 PM Ann <ann@x.org> wrote:\n> quoted\n\nThanks, noted";
        let at = body.find("Thanks").expect("the answer is in the body") as u32;
        let formats = [fmt(at, at + 13, FormatKind::Bold)];
        let html = body_html_with(body, Extras { formats: &formats, ..Default::default() });
        assert!(html.contains("<b>Thanks, noted</b>"), "{html}");
        assert!(!html.contains("<b>quoted"), "{html}");
    }

    #[test]
    fn a_signature_above_the_quote_does_not_stop_the_answer_below_it_being_formatted() {
        // The same body `FormatRulesTest.a_signature_above_the_quote_does_not_hide_the_answer_below_it` uses.
        let body = "\n\n-- \nMe\nAcme\n\nOn Tue, Nov 25, 2026 at 10:30 PM Ann <ann@x.org> wrote:\n> quoted\n\nThanks";
        let at = body.find("Thanks").expect("the answer") as u32;
        let html = body_html_with(body, Extras { formats: &[fmt(at, at + 6, FormatKind::Bold)], ..Default::default() });
        assert!(html.contains("<b>Thanks</b>"), "{html}");
        // A format put on the signature's own words is not drawn.
        let sig = body.find("Me\nAcme").expect("the signature") as u32;
        let html =
            body_html_with(body, Extras { formats: &[fmt(sig, sig + 7, FormatKind::Bold)], ..Default::default() });
        assert!(!html.contains("<b>Me"), "{html}");
        // A second signature below the quote ends that stretch: the answer before it is formatted, the
        // signature after it is not.
        let twice = "\n\n-- \nMe\n\nOn Monday Bo wrote:\n> hi\n\nAnswer\n\n-- \nMe again";
        let answer = twice.find("Answer").expect("the answer") as u32;
        let again = twice.rfind("Me again").expect("the second signature") as u32;
        let formats = [fmt(answer, answer + 6, FormatKind::Bold), fmt(again, again + 8, FormatKind::Italic)];
        let html = body_html_with(twice, Extras { formats: &formats, ..Default::default() });
        assert!(html.contains("<b>Answer</b>"), "{html}");
        assert!(!html.contains("<i>Me again</i>"), "{html}");
    }

    #[test]
    fn formats_never_reach_the_signature_or_the_quote() {
        let body = "Hello\n\n-- \nMe\n\nOn Tue, Nov 25, 2026 at 10:30 PM Ann <ann@x.org> wrote:\n> Quoted";
        let all = vec![fmt(0, body.len() as u32, FormatKind::Bold)];
        let html = styled(body, &all);
        assert!(html.contains("<b>Hello</b>"), "{html}");
        assert!(html.contains("<div dir=\"ltr\" class=\"gmail_signature\">Me</div>"), "{html}");
        assert!(!html.contains("<b>Me"), "{html}");
        assert!(html.contains(">Quoted</blockquote>") || html.contains(">Quoted"), "{html}");
        assert!(!html.contains("<b>Quoted"), "{html}");
        // A quote whose original HTML stands in is not formatted either.
        let plain = "\n\nOn Tue, Nov 25, 2026 at 10:30 PM Ann <ann@x.org> wrote:\n> Quoted";
        let body = format!("Hello{plain}");
        let html = body_html_with(
            &body,
            Extras {
                quote: Some(Quote { plain, html: "<p>Quoted</p>" }),
                formats: &[fmt(0, body.len() as u32, FormatKind::Bold)],
                ..Default::default()
            },
        );
        assert!(html.contains("<b>Hello</b>"), "{html}");
        assert!(html.contains("<p>Quoted</p>"), "{html}");
        assert!(!html.contains("<b>Quoted"), "{html}");
    }

    #[test]
    fn the_plain_part_writes_the_address_of_a_link_over_other_words() {
        let body = "Read the plan";
        let link = fmt(5, 13, FormatKind::Link { url: "https://x.org/p".into() });
        assert_eq!(plain_with_links(body, &[link], None), "Read the plan <https://x.org/p>");
        // Text that is already the address gets no second copy of it.
        let shown = fmt(5, 13, FormatKind::Link { url: "the plan".into() });
        assert_eq!(plain_with_links(body, &[shown], None), body);
        let bare = "https://x.org/p";
        let same = fmt(0, bare.len() as u32, FormatKind::Link { url: "https://x.org/p".into() });
        assert_eq!(plain_with_links(bare, &[same], None), bare);
        // Nothing is added to the quote below the user's own text.
        let quoted = format!("Hi{ATTRIBUTION_PLAIN}");
        let over_all = fmt(0, quoted.len() as u32, FormatKind::Link { url: "https://x.org".into() });
        assert_eq!(plain_with_links(&quoted, &[over_all], Some(ATTRIBUTION_PLAIN)), quoted);
        // Nor to the signature.
        let signed = "Hi\n\n-- \nMe";
        let over_all = fmt(0, signed.len() as u32, FormatKind::Link { url: "https://x.org".into() });
        assert_eq!(plain_with_links(signed, &[over_all], None), "Hi\n\n-- \nMe");
        // Without formatting the body is handed on as it is.
        assert_eq!(plain_with_links("Hi", &[], None), "Hi");
    }

    const ATTRIBUTION_PLAIN: &str = "\n\nOn Tue, Nov 25, 2026 at 10:30 PM Ann <ann@x.org> wrote:\n> Hi";
}
