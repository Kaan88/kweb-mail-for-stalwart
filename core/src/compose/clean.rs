//! Cleaning the HTML of a message to quote: the content of its body, always balanced, with
//! nothing that can run and no picture that would arrive broken.
//!
//! Ammonia parses with html5ever, the parser a browser uses, so the result is closed and nested
//! the way a browser would close it whatever the input says, entities are decoded before a URL is
//! judged, and no input can panic. Its work grows with the square of the depth, so [`quotable`]
//! looks at the depth first.

use std::{
    borrow::Cow,
    cell::{Cell, RefCell},
    collections::HashSet,
};

use ammonia::{Builder, UrlRelative};
use html5ever::{
    tendril::StrTendril,
    tokenizer::{TagKind, Token, TokenSink, TokenSinkResult},
    tree_builder::NodeOrText,
};

/// Elements whose content is not the message's visible text: the element and what is inside it go.
/// `script` and `style` are ammonia's own; the rest are the ones a quote never needs.
const DROP_WITH_CONTENT: [&str; 16] = [
    "title",
    "head",
    "textarea",
    "select",
    "plaintext",
    "xmp",
    "noembed",
    "noscript",
    "iframe",
    "frame",
    "frameset",
    "object",
    "embed",
    "applet",
    "template",
    "svg",
];

/// Tags a quote keeps that ammonia does not allow by itself.
const EXTRA_TAGS: [&str; 5] = ["tfoot", "address", "font", "big", "nobr"];

/// Attributes kept on every element: the layout of a mail is in its styles and table widths.
const GENERIC_ATTRIBUTES: [&str; 12] = [
    "style",
    "class",
    "dir",
    "align",
    "width",
    "height",
    "bgcolor",
    "border",
    "cellpadding",
    "cellspacing",
    "colspan",
    "rowspan",
];

/// The style declarations a quote keeps: the ones a mail's layout needs. Position, size overflow
/// and the rest (`position`, `top`, `z-index`, `transform`, `float`) are not among them: a quote
/// is content inside the reader's window, not a page of its own.
const STYLE_PROPERTIES: [&str; 58] = [
    "color",
    "background",
    "background-color",
    "font",
    "font-family",
    "font-size",
    "font-style",
    "font-weight",
    "text-align",
    "text-decoration",
    "text-indent",
    "text-transform",
    "line-height",
    "letter-spacing",
    "margin",
    "margin-top",
    "margin-right",
    "margin-bottom",
    "margin-left",
    "padding",
    "padding-top",
    "padding-right",
    "padding-bottom",
    "padding-left",
    "border",
    "border-top",
    "border-right",
    "border-bottom",
    "border-left",
    "border-width",
    "border-style",
    "border-color",
    "border-top-width",
    "border-top-style",
    "border-top-color",
    "border-right-width",
    "border-right-style",
    "border-right-color",
    "border-bottom-width",
    "border-bottom-style",
    "border-bottom-color",
    "border-left-width",
    "border-left-style",
    "border-left-color",
    "border-collapse",
    "border-spacing",
    "width",
    "height",
    "max-width",
    "min-width",
    "vertical-align",
    "white-space",
    "direction",
    "display",
    "list-style",
    "list-style-type",
    // Not layout: what a sender writes beside `display:none` to hide a preheader in clients that
    // ignore it. Without `overflow` (not kept) neither hides anything on its own, so
    // `compose::without_hidden` does not treat them as hidden.
    "max-height",
    "mso-hide",
];

/// The schemes a quoted link or picture may have; `data:` is allowed only for raster pictures,
/// which [`keep_url`] enforces.
const URL_SCHEMES: [&str; 6] = ["http", "https", "mailto", "tel", "cid", "data"];

/// The content of `html`'s body as it can be quoted: no script, no form, no element that could
/// run, no picture whose part is not in `keep_cids` and no `cid:` that names one of those
/// pictures. Styles, tables, links and every visible character stay; comments and `head` go.
pub fn clean(html: &str, keep_cids: &[String]) -> String {
    let keep: HashSet<String> = keep_cids.iter().map(|c| c.to_ascii_lowercase()).collect();
    let mut builder = Builder::default();
    builder
        .add_tags(EXTRA_TAGS)
        .add_tag_attributes("font", ["color", "face", "size"])
        .add_generic_attributes(GENERIC_ATTRIBUTES)
        .url_schemes(HashSet::from(URL_SCHEMES))
        .url_relative(UrlRelative::PassThrough)
        // A quoted link stays the link the sender wrote; the sender's own `rel` and `target` are
        // not kept with it (ammonia allows neither on a link), and no rel of ours is added.
        .link_rel(None)
        .filter_style_properties(HashSet::from(STYLE_PROPERTIES))
        .add_clean_content_tags(DROP_WITH_CONTENT)
        .attribute_filter(move |_tag, attribute, value| {
            if is_url_attribute(attribute) && !keep_url(&keep, value) {
                return None;
            }
            Some(Cow::Borrowed(value))
        });
    builder.clean(&without_trackers(html)).to_string()
}

/// `html` without its tracking pictures: a remote `<img>` that is not meant to be seen (a zero or
/// one pixel size, `display:none`, `visibility:hidden`, `opacity:0` or the `hidden` attribute) is
/// only there to tell the sender who opened the mail, and a quote must not carry it into a new
/// message. A real remote picture and a `cid:` or `data:` one are kept. Tags are read one at a
/// time with their quotes respected; a comment is skipped whole; the work is linear.
///
/// A remote picture inside an element that is `display:none` is dropped too (the reader never saw
/// it), and a hidden element's own `url(...)` style declarations (a background that loads) go.
fn without_trackers(html: &str) -> Cow<'_, str> {
    let has = |word: &[u8]| html.as_bytes().windows(word.len()).any(|w| w.eq_ignore_ascii_case(word));
    if !has(b"<img") && !has(b"url(") {
        return Cow::Borrowed(html);
    }
    let bytes = html.as_bytes();
    let mut out = String::with_capacity(html.len());
    let (mut copied, mut at) = (0, 0);
    // The names of the open hidden elements, as far as they nest in their own name.
    let mut hidden: Vec<String> = Vec::new();
    while at < bytes.len() {
        if bytes[at] != b'<' {
            at += 1;
            continue;
        }
        if bytes[at..].starts_with(b"<!--") {
            at = html[at + 4..].find("-->").map_or(bytes.len(), |end| at + 4 + end + 3);
            continue;
        }
        // Only `<` and a letter or `/` starts a tag; "a < b" is text.
        if !bytes.get(at + 1).is_some_and(|b| b.is_ascii_alphabetic() || *b == b'/') {
            at += 1;
            continue;
        }
        let Some(end) = tag_end(bytes, at) else { break };
        let tag = &html[at..end];
        let closing = bytes[at + 1] == b'/';
        let name: String =
            tag[if closing { 2 } else { 1 }..].chars().take_while(char::is_ascii_alphanumeric).collect::<String>();
        let name = name.to_ascii_lowercase();
        if name == "img" && !closing {
            if is_tracker(tag) || (!hidden.is_empty() && is_remote(tag)) {
                out.push_str(&html[copied..at]);
                copied = end;
            }
        } else if !hidden.is_empty() {
            if hidden.last() == Some(&name) {
                if closing {
                    hidden.pop();
                } else {
                    hidden.push(name);
                }
            }
        } else if !closing && !tag.ends_with("/>") && !is_void(&name) {
            let attrs = attributes(tag);
            let style = attrs.iter().find(|(n, _)| n == "style").map(|(_, v)| v.as_str()).unwrap_or("");
            if attrs.iter().any(|(n, _)| n == "hidden") || hides(style) {
                // Only elements that need a closing tag are followed: `p`, `li`, `td` and the like are closed
                // implicitly, and one that never sees its end tag would leave every later picture "hidden".
                if matches!(
                    name.as_str(),
                    "div" | "span" | "table" | "a" | "font" | "center" | "blockquote" | "section" | "ul" | "ol"
                ) {
                    hidden.push(name);
                }
                if style.to_ascii_lowercase().contains("url(") {
                    let kept: Vec<&str> =
                        style.split(';').filter(|d| !d.to_ascii_lowercase().contains("url(")).collect();
                    if let Some(from) = style_value_at(tag, style) {
                        out.push_str(&html[copied..at]);
                        out.push_str(&tag[..from]);
                        out.push_str(&kept.join(";"));
                        out.push_str(&tag[from + style.len()..]);
                        copied = end;
                    }
                }
            }
        }
        at = end;
    }
    out.push_str(&html[copied..]);
    Cow::Owned(out)
}

fn is_void(name: &str) -> bool {
    matches!(
        name,
        "br" | "hr"
            | "meta"
            | "link"
            | "input"
            | "col"
            | "area"
            | "base"
            | "embed"
            | "source"
            | "wbr"
            | "param"
            | "track"
    )
}

/// Whether the last `display` declaration of a style is `none`.
fn hides(style: &str) -> bool {
    let mut hidden = false;
    for declaration in style.split(';') {
        let Some((name, value)) = declaration.split_once(':') else { continue };
        if name.trim().eq_ignore_ascii_case("display") {
            hidden = value.replace("!important", "").trim().eq_ignore_ascii_case("none");
        }
    }
    hidden
}

/// Whether an `<img>` start tag points at the network.
fn is_remote(tag: &str) -> bool {
    let src = attributes(tag).into_iter().find(|(n, _)| n == "src").map(|(_, v)| v).unwrap_or_default();
    let src = src.trim().to_ascii_lowercase();
    src.starts_with("http:") || src.starts_with("https:") || src.starts_with("//")
}

/// The end (exclusive) of the tag that starts at `at`, which has its quotes closed; `None` when
/// the tag never ends. A quote opens only right after `=` (and spaces), as in [`attributes`]: an
/// apostrophe in an unquoted value or a quote in a name is not one. A `<` outside a quote ends the
/// tag where it stands: it was not a tag, or the tag was broken off.
fn tag_end(bytes: &[u8], at: usize) -> Option<usize> {
    #[derive(PartialEq)]
    enum Value {
        None,
        Expected,
        Bare,
    }
    let mut quote: Option<u8> = None;
    let mut value = Value::None;
    for (i, &b) in bytes.iter().enumerate().skip(at + 1) {
        if let Some(q) = quote {
            if b == q {
                quote = None;
            }
            continue;
        }
        match b {
            b'>' => return Some(i + 1),
            b'<' => return Some(i),
            _ if b.is_ascii_whitespace() => {
                if value == Value::Bare {
                    value = Value::None;
                }
            }
            b'"' | b'\'' if value == Value::Expected => {
                quote = Some(b);
                value = Value::None;
            }
            // Inside an unquoted value nothing opens a quote or another value.
            _ if value == Value::Bare => {}
            b'=' => value = Value::Expected,
            _ => value = if value == Value::Expected { Value::Bare } else { Value::None },
        }
    }
    None
}

/// Where the value of the `style` attribute (`value`, as [`attributes`] read it) starts in `tag`.
fn style_value_at(tag: &str, value: &str) -> Option<usize> {
    let lower = tag.to_ascii_lowercase();
    for (at, _) in lower.match_indices("style") {
        let before = lower[..at].bytes().next_back()?;
        if !(before.is_ascii_whitespace() || before == b'"' || before == b'\'' || before == b'/') {
            continue;
        }
        let Some(after) = lower[at + 5..].trim_start().strip_prefix('=') else { continue };
        let rest = after.trim_start();
        let mut start = tag.len() - rest.len();
        if rest.starts_with(['"', '\'']) {
            start += 1;
        }
        return tag.get(start..start + value.len()).filter(|v| *v == value).map(|_| start);
    }
    None
}

/// The attributes of a start tag as (lower-case name, value).
fn attributes(tag: &str) -> Vec<(String, String)> {
    let inner = tag.trim_start_matches('<').trim_end_matches('>');
    let bytes = inner.as_bytes();
    let mut out = Vec::new();
    // Past the tag's name.
    let mut at = bytes.iter().position(|b| b.is_ascii_whitespace()).unwrap_or(bytes.len());
    while at < bytes.len() {
        while at < bytes.len() && (bytes[at].is_ascii_whitespace() || bytes[at] == b'/') {
            at += 1;
        }
        let start = at;
        while at < bytes.len() && !bytes[at].is_ascii_whitespace() && bytes[at] != b'=' && bytes[at] != b'/' {
            at += 1;
        }
        let name = inner[start..at].to_ascii_lowercase();
        while at < bytes.len() && bytes[at].is_ascii_whitespace() {
            at += 1;
        }
        let mut value = String::new();
        if at < bytes.len() && bytes[at] == b'=' {
            at += 1;
            while at < bytes.len() && bytes[at].is_ascii_whitespace() {
                at += 1;
            }
            if at < bytes.len() && (bytes[at] == b'"' || bytes[at] == b'\'') {
                let q = bytes[at];
                let from = at + 1;
                let to = bytes[from..].iter().position(|&b| b == q).map_or(bytes.len(), |p| from + p);
                value = inner[from..to].to_string();
                at = (to + 1).min(bytes.len());
            } else {
                let from = at;
                while at < bytes.len() && !bytes[at].is_ascii_whitespace() {
                    at += 1;
                }
                value = inner[from..at].to_string();
            }
        }
        if !name.is_empty() {
            out.push((name, value));
        }
    }
    out
}

/// A length such as `1`, `1px` or `0.0px` as a number; `None` for anything else (a percentage, `auto`).
fn pixels(value: &str) -> Option<f64> {
    let value = value.trim().to_ascii_lowercase();
    value.strip_suffix("px").unwrap_or(&value).trim().parse::<f64>().ok()
}

/// Whether an `<img>` start tag is a hidden remote picture (see [`without_trackers`]).
fn is_tracker(tag: &str) -> bool {
    let attrs = attributes(tag);
    let get = |name: &str| attrs.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str());
    let src = get("src").unwrap_or("").trim().to_ascii_lowercase();
    if !(src.starts_with("http:") || src.starts_with("https:") || src.starts_with("//")) {
        return false;
    }
    let (mut width, mut height) = (get("width").and_then(pixels), get("height").and_then(pixels));
    let mut hidden = attrs.iter().any(|(n, _)| n == "hidden");
    for declaration in get("style").unwrap_or("").split(';') {
        let Some((name, value)) = declaration.split_once(':') else { continue };
        let value = value.replace("!important", "");
        let value = value.trim().to_ascii_lowercase();
        match name.trim().to_ascii_lowercase().as_str() {
            "display" => hidden |= value == "none",
            "visibility" => hidden |= value == "hidden" || value == "collapse",
            "opacity" => hidden |= pixels(&value) == Some(0.0),
            "width" => width = pixels(&value).or(width),
            "height" => height = pixels(&value).or(height),
            _ => {}
        }
    }
    // Nothing a reader can see: a side of zero, or one pixel (and no larger other side).
    let tiny = |side: Option<f64>| side.is_some_and(|v| v <= 1.0);
    let small_or_unset = |side: Option<f64>| side.is_none_or(|v| v <= 1.0);
    hidden
        || width.is_some_and(|v| v <= 0.0)
        || height.is_some_and(|v| v <= 0.0)
        || (tiny(width) && small_or_unset(height))
        || (tiny(height) && small_or_unset(width))
}

/// The most an HTML body may nest before it is not worth quoting: the cleaner is quadratic in
/// depth, so a body built to be deep would freeze the pass that makes a draft.
pub const MAX_DEPTH: usize = 500;

/// The largest HTML a quote is made from. A mail's body is fetched in pieces; this is a body that
/// no reader would see in one go.
pub const MAX_HTML: usize = 2 * 1024 * 1024;

/// Whether HTML is worth quoting at all: small enough and shallow enough that cleaning it cannot
/// take long. A hostile body (or an absurd signature) is used as text instead.
pub fn quotable(html: &str) -> bool {
    html.len() <= MAX_HTML && nesting(html) <= MAX_DEPTH
}

/// How deep the HTML nests, as html5ever itself builds it: the input goes through html5ever's own
/// tokenizer and tree builder (a fragment in a `div`, as the cleaner parses it), with a tree that
/// keeps nothing but element names, and the count is the builder's own stack of open elements plus
/// its list of formatting elements to open again. Nothing here imitates the parser, so no comment,
/// quote, raw text or foreign element can make the count lower than the real one.
///
/// The builder's state is read every [`SAMPLE_EVERY`] tokens, and at once whenever the start tags
/// since the last reading could have taken it past [`MAX_DEPTH`] (a start tag opens at most three
/// elements: a `td` right in a `table` opens a `tbody` and a `tr` too). So the count never passes
/// the limit unseen, and the parse stops as soon as it does: the work is linear in the length, with
/// the builder never much deeper than the limit. The value is an upper bound of the real depth.
pub fn nesting(html: &str) -> usize {
    use html5ever::{
        tendril::StrTendril,
        tokenizer::{BufferQueue, Tokenizer, TokenizerOpts},
        tree_builder::{create_element, TreeBuilder, TreeBuilderOpts},
        QualName, TokenizerResult,
    };
    let shape = Shape::default();
    let div = QualName::new(None, html5ever::ns!(html), html5ever::local_name!("div"));
    let context = create_element(&shape, div, vec![]);
    let builder = TreeBuilder::new_for_fragment(shape, context, None, TreeBuilderOpts::default());
    // The cleaner parses with a context that does not allow scripting (ammonia's choice).
    let state = builder.tokenizer_state_for_context_elem(false);
    let tokenizer =
        Tokenizer::new(Counted::new(builder), TokenizerOpts { initial_state: Some(state), ..TokenizerOpts::default() });
    let input = BufferQueue::default();
    input.push_back(StrTendril::from_slice(html));
    // `Script` is how the count asks the tokenizer to stop; anything else has run to the end.
    while let TokenizerResult::Script(_) = tokenizer.feed(&input) {
        if tokenizer.sink.stopped.get() {
            break;
        }
    }
    tokenizer.sink.finish()
}

/// How many tokens may pass between two readings of the builder's state.
const SAMPLE_EVERY: usize = 64;

/// The tree builder, read as tokens go through it.
struct Counted {
    builder: html5ever::tree_builder::TreeBuilder<usize, Shape>,
    /// What the builder held before any input: the document, the context and the root.
    base: usize,
    /// The deepest reading, and the deepest the builder could have been between two readings.
    deepest: Cell<usize>,
    /// The count at the last reading, the most the start tags since then can have added to the
    /// stack, and the tokens since then.
    last: Cell<usize>,
    pending: Cell<usize>,
    tokens: Cell<usize>,
    stopped: Cell<bool>,
}

impl Counted {
    fn new(builder: html5ever::tree_builder::TreeBuilder<usize, Shape>) -> Counted {
        let base = held(&builder);
        Counted {
            builder,
            base,
            deepest: Cell::new(0),
            last: Cell::new(0),
            pending: Cell::new(0),
            tokens: Cell::new(0),
            stopped: Cell::new(false),
        }
    }

    fn finish(&self) -> usize {
        if !self.stopped.get() {
            self.read();
        }
        self.deepest.get()
    }

    fn read(&self) {
        let count = held(&self.builder).saturating_sub(self.base);
        self.last.set(count);
        self.pending.set(0);
        self.tokens.set(0);
        self.deepest.set(self.deepest.get().max(count));
        if count > MAX_DEPTH {
            self.stopped.set(true);
        }
    }
}

/// How many elements the builder holds now: its stack of open elements, its list of formatting
/// elements and the few it keeps besides (the document, the context, a head, a form).
fn held(builder: &html5ever::tree_builder::TreeBuilder<usize, Shape>) -> usize {
    struct Count(Cell<usize>);
    impl html5ever::tree_builder::Tracer for Count {
        type Handle = usize;
        fn trace_handle(&self, _node: &usize) {
            self.0.set(self.0.get() + 1);
        }
    }
    let count = Count(Cell::new(0));
    builder.trace_handles(&count);
    count.0.get()
}

impl TokenSink for Counted {
    type Handle = usize;

    fn process_token(&self, token: Token, line_number: u64) -> TokenSinkResult<usize> {
        let tag = matches!(token, Token::TagToken(_));
        // Stopped: the tokenizer is told so at the next tag (it accepts no answer but "go on" to
        // anything else), and the builder sees nothing more.
        if self.stopped.get() {
            return if tag { TokenSinkResult::Script(0) } else { TokenSinkResult::Continue };
        }
        // The most elements a start tag can leave on the stack: a cell or a row outside its
        // parents opens those too. The void elements that also leave SVG and MathML for HTML are
        // taken off again at once; the others are elements like any other inside SVG.
        let opens = match &token {
            Token::TagToken(t) if t.kind == TagKind::StartTag => match &*t.name {
                "td" | "th" => 3,
                "tr" | "col" => 2,
                "br" | "embed" | "hr" | "img" | "meta" => 0,
                _ => 1,
            },
            _ => 0,
        };
        let result = self.builder.process_token(token, line_number);
        self.pending.set(self.pending.get() + opens);
        self.tokens.set(self.tokens.get() + 1);
        let bound = self.last.get() + self.pending.get();
        if bound > MAX_DEPTH || self.tokens.get() >= SAMPLE_EVERY {
            self.read();
        } else {
            self.deepest.set(self.deepest.get().max(bound));
        }
        match result {
            _ if tag && self.stopped.get() => TokenSinkResult::Script(0),
            // A script that would run now: there is nothing to run, the tokenizer goes on.
            TokenSinkResult::Script(_) => TokenSinkResult::Continue,
            other => other,
        }
    }

    fn end(&self) {
        self.builder.end();
    }

    fn adjusted_current_node_present_but_not_in_html_namespace(&self) -> bool {
        self.builder.adjusted_current_node_present_but_not_in_html_namespace()
    }
}

/// A tree that keeps only what the builder asks of it: each node's name (nodes are numbered) and
/// whether it is a MathML annotation that HTML may go into. Nothing is attached to anything.
#[derive(Default)]
struct Shape {
    nodes: RefCell<Vec<(html5ever::QualName, bool)>>,
}

impl Shape {
    fn add(&self, name: html5ever::QualName, annotation: bool) -> usize {
        let mut nodes = self.nodes.borrow_mut();
        nodes.push((name, annotation));
        nodes.len() - 1
    }

    /// A node that is not an element: the document, a comment, a template's contents.
    fn other(&self) -> usize {
        self.add(no_name(), false)
    }
}

fn no_name() -> html5ever::QualName {
    html5ever::QualName::new(None, html5ever::ns!(), html5ever::LocalName::from(""))
}

/// An element's name, as the builder reads it.
#[derive(Debug)]
struct Name(html5ever::QualName);

impl html5ever::tree_builder::ElemName for Name {
    fn ns(&self) -> &html5ever::Namespace {
        &self.0.ns
    }

    fn local_name(&self) -> &html5ever::LocalName {
        &self.0.local
    }
}

impl html5ever::tree_builder::TreeSink for Shape {
    type Handle = usize;
    type Output = ();
    type ElemName<'a> = Name;

    fn finish(self) {}

    fn parse_error(&self, _msg: Cow<'static, str>) {}

    fn get_document(&self) -> usize {
        // The document is node 0, made before anything else.
        if self.nodes.borrow().is_empty() {
            self.other();
        }
        0
    }

    fn elem_name<'a>(&'a self, target: &'a usize) -> Name {
        Name(self.nodes.borrow().get(*target).map_or_else(no_name, |node| node.0.clone()))
    }

    fn create_element(
        &self,
        name: html5ever::QualName,
        _attrs: Vec<html5ever::Attribute>,
        flags: html5ever::tree_builder::ElementFlags,
    ) -> usize {
        self.get_document();
        let at = self.add(name, flags.mathml_annotation_xml_integration_point);
        if flags.template {
            // A template's contents are the node right after it.
            self.other();
        }
        at
    }

    fn create_comment(&self, _text: StrTendril) -> usize {
        self.other()
    }

    fn create_pi(&self, _target: StrTendril, _data: StrTendril) -> usize {
        self.other()
    }

    fn append(&self, _parent: &usize, _child: NodeOrText<usize>) {}

    fn append_based_on_parent_node(&self, _element: &usize, _prev: &usize, _child: NodeOrText<usize>) {}

    fn append_doctype_to_document(&self, _name: StrTendril, _public_id: StrTendril, _system_id: StrTendril) {}

    fn get_template_contents(&self, target: &usize) -> usize {
        target + 1
    }

    fn same_node(&self, x: &usize, y: &usize) -> bool {
        x == y
    }

    fn set_quirks_mode(&self, _mode: html5ever::tree_builder::QuirksMode) {}

    fn append_before_sibling(&self, _sibling: &usize, _new_node: NodeOrText<usize>) {}

    fn add_attrs_if_missing(&self, _target: &usize, _attrs: Vec<html5ever::Attribute>) {}

    fn remove_from_parent(&self, _target: &usize) {}

    fn reparent_children(&self, _node: &usize, _new_parent: &usize) {}

    fn is_mathml_annotation_xml_integration_point(&self, handle: &usize) -> bool {
        self.nodes.borrow().get(*handle).is_some_and(|node| node.1)
    }
}

/// The Content-IDs the HTML refers to as `cid:...` (lower case), each once.
pub fn cid_references(html: &str) -> Vec<String> {
    let bytes = html.as_bytes();
    let mut out: Vec<String> = Vec::new();
    let mut at = 0;
    while let Some(hit) = find_ci(bytes, at, b"cid:") {
        let start = hit + 4;
        let mut end = start;
        while end < bytes.len()
            && !matches!(bytes[end], b'"' | b'\'' | b'>' | b'<' | b')' | b' ' | b'\t' | b'\r' | b'\n')
        {
            end += 1;
        }
        if let Some(id) = html.get(start..end) {
            let id = percent_decoded(id.trim_start_matches('<').trim_end_matches('>')).to_ascii_lowercase();
            if !id.is_empty() && !out.contains(&id) {
                out.push(id);
            }
        }
        at = end.max(hit + 4);
    }
    out
}

/// Whether an attribute holds a URL, and so is judged by [`keep_url`]. The ones ammonia checks
/// itself, and the few old ones a mail still uses.
fn is_url_attribute(attribute: &str) -> bool {
    matches!(
        attribute,
        "href"
            | "xlink:href"
            | "src"
            | "action"
            | "formaction"
            | "poster"
            | "data"
            | "background"
            | "cite"
            | "longdesc"
            | "usemap"
    )
}

/// Whether a URL may stay: a `data:` one only when it is a raster picture (never a document,
/// and never SVG, which can carry script), and a `cid:` one only when its part goes with the
/// quote. Spaces and control characters are ignored, as a browser ignores them in a scheme.
fn keep_url(keep: &HashSet<String>, url: &str) -> bool {
    let squeezed: String = url.chars().filter(|c| !c.is_whitespace() && !c.is_control()).collect();
    let lower = squeezed.to_ascii_lowercase();
    if let Some(rest) = lower.strip_prefix("data:") {
        let media = rest.split([';', ',']).next().unwrap_or_default();
        return matches!(media, "image/png" | "image/gif" | "image/jpeg" | "image/webp");
    }
    if let Some(id) = lower.strip_prefix("cid:") {
        let id = percent_decoded(id.trim_start_matches('<').trim_end_matches('>')).to_ascii_lowercase();
        return !id.is_empty() && keep.contains(&id);
    }
    true
}

/// A `cid:` URL's Content-ID: RFC 2392 writes it with `%hh` escapes (`logo%40x.org` is
/// `logo@x.org`). A `%` not followed by two hex digits stays as it is.
fn percent_decoded(id: &str) -> String {
    let bytes = id.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |b: u8| (b as char).to_digit(16);
        match (bytes[i], bytes.get(i + 1).copied().and_then(hex), bytes.get(i + 2).copied().and_then(hex)) {
            (b'%', Some(high), Some(low)) => {
                out.push((high * 16 + low) as u8);
                i += 3;
            }
            (b, _, _) => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn find_ci(bytes: &[u8], from: usize, needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || from >= bytes.len() || needle.len() > bytes.len() {
        return None;
    }
    (from..=bytes.len() - needle.len()).find(|&at| bytes[at..at + needle.len()].eq_ignore_ascii_case(needle))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hidden_remote_pictures_are_dropped_and_real_ones_kept() {
        let trackers = [
            "<img src=\"https://t.example/o.gif\" width=\"1\" height=\"1\">",
            "<IMG SRC='http://t.example/o.gif' Width=1 height=1 />",
            "<img src=\"//t.example/o.gif\" width=\"0\" height=\"0\" border=\"0\">",
            "<img src=\"https://t.example/o.gif\" style=\"display:none\">",
            "<img src=\"https://t.example/o.gif\" style=\"visibility: hidden\">",
            "<img src=\"https://t.example/o.gif\" style=\"width:1px;height:1px\">",
            "<img src=\"https://t.example/o.gif\" style=\"opacity:0\">",
            "<img src=\"https://t.example/o.gif\" width=\"1px\">",
            "<img src=\"https://t.example/o.gif?a=1>2\" height=\"0\">",
            "<img src=\"https://t.example/o.gif\" hidden>",
        ];
        for tracker in trackers {
            let cleaned = clean(&format!("<p>Hello</p>{tracker}<p>Bye</p>"), &[]);
            assert!(!cleaned.contains("<img") && !cleaned.contains("t.example"), "{tracker} -> {cleaned}");
            assert!(cleaned.contains("Hello") && cleaned.contains("Bye") && balanced(&cleaned), "{cleaned}");
        }
        let real = [
            "<img src=\"https://x.example/photo.jpg\" width=\"600\" height=\"400\">",
            "<img src=\"https://x.example/photo.jpg\">",
            "<img src=\"https://x.example/line.png\" width=\"600\" height=\"1\">",
            "<img src=\"https://x.example/logo.png\" style=\"width:120px;height:40px\">",
        ];
        for picture in real {
            let cleaned = clean(&format!("<p>Hello</p>{picture}"), &[]);
            assert!(cleaned.contains("<img") && cleaned.contains("x.example"), "{picture} -> {cleaned}");
        }
        // An inline picture is kept whatever its size says.
        let cleaned = clean("<img src=\"cid:logo\" width=\"1\" height=\"1\">", &["logo".to_string()]);
        assert!(cleaned.contains("cid:logo"), "{cleaned}");
        // Text that only looks like a tag, and a comment, do not confuse it.
        let cleaned =
            clean("<!-- <img src=\"https://t.example/a.gif\" width=1 height=1> --><p>a &lt;img width=1&gt; b</p>", &[]);
        assert!(cleaned.contains("a &lt;img width=1&gt; b"), "{cleaned}");
        // A tag that never ends is left to the cleaner.
        let _ = clean("<p>x</p><img src=\"https://t.example/a.gif width=1", &[]);
    }

    #[test]
    fn an_apostrophe_in_an_unquoted_value_does_not_open_a_quote() {
        let cleaned = clean("<p>a</p><img src=http://t.example/o.gif width=1 alt=Bob's><p>text after</p>", &[]);
        assert!(!cleaned.contains("t.example") && cleaned.contains("text after"), "{cleaned}");
        // A quote right after `=` still holds a `>`.
        let cleaned = clean("<img src=\"https://t.example/o.gif\" alt='a>b' width=1><p>text after</p>", &[]);
        assert!(!cleaned.contains("t.example") && cleaned.contains("text after"), "{cleaned}");
    }

    #[test]
    fn an_equals_sign_or_apostrophe_inside_an_unquoted_value_opens_nothing() {
        let cleaned = clean("<img src=http://t.example/o.gif?u='x width=1><p>Don't worry</p>", &[]);
        assert!(!cleaned.contains("t.example") && cleaned.contains("Don"), "{cleaned}");
    }

    #[test]
    fn an_implicitly_closed_hidden_paragraph_does_not_hide_later_pictures() {
        let cleaned = clean("<p style=\"display:none\">pre<p>Hello</p><img src=\"https://x.example/photo.jpg\">", &[]);
        assert!(cleaned.contains("x.example") && cleaned.contains("Hello"), "{cleaned}");
        let cleaned = clean(
            "<table><tr><td style=\"display:none\">a<tr><td>b</td></tr></table><img src=\"https://x.example/p.jpg\">",
            &[],
        );
        assert!(cleaned.contains("x.example"), "{cleaned}");
    }

    #[test]
    fn the_style_rewrite_hits_the_style_attribute_only() {
        let cleaned = clean(
            "<div title=\"display:none;background:url(a)\" style=\"display:none;background:url(https://t.example/b.gif)\">x</div>",
            &[],
        );
        assert!(!cleaned.contains("t.example"), "{cleaned}");
        assert!(cleaned.contains("title=\"display:none;background:url(a)\""), "{cleaned}");
    }

    #[test]
    fn a_stray_less_than_does_not_hide_a_real_tag() {
        let cleaned =
            clean("<p>a < b</p><img src=\"https://t.example/o.gif\" width=\"1\" height=\"1\"><p>end</p>", &[]);
        assert!(!cleaned.contains("t.example") && cleaned.contains("a &lt; b") && cleaned.contains("end"), "{cleaned}");
        let cleaned = clean("<p>if 1<2 then</p><p>x</p><img src=\"https://t.example/o.gif\" hidden>", &[]);
        assert!(!cleaned.contains("t.example") && cleaned.contains("then"), "{cleaned}");
    }

    #[test]
    fn a_remote_picture_in_a_hidden_element_goes() {
        let html = "<p>Hello</p><div style=\"display:none\"><span><img src=\"https://t.example/o.gif\"></span></div>\
                    <p>Bye</p><img src=\"https://x.example/photo.jpg\">";
        let cleaned = clean(html, &[]);
        assert!(!cleaned.contains("t.example") && cleaned.contains("x.example") && balanced(&cleaned), "{cleaned}");
        // A hidden element's background that loads goes; a shown one's stays.
        let cleaned = clean("<div style=\"display:none;background:url(https://t.example/b.gif)\">x</div>", &[]);
        assert!(!cleaned.contains("t.example"), "{cleaned}");
        let cleaned = clean("<div style=\"background:url(https://x.example/b.gif)\">x</div>", &[]);
        assert!(cleaned.contains("x.example"), "{cleaned}");
        // After the hidden element is closed a remote picture stays.
        let cleaned = clean(
            "<div hidden><div>a</div><img src=\"https://t.example/o.gif\"></div><img src=\"https://x.example/p.jpg\">",
            &[],
        );
        assert!(!cleaned.contains("t.example") && cleaned.contains("x.example"), "{cleaned}");
    }

    /// Whether every element the HTML opens is closed again inside it.
    fn balanced(html: &str) -> bool {
        const VOID: [&str; 12] =
            ["br", "img", "hr", "meta", "link", "input", "col", "area", "base", "embed", "param", "source"];
        let mut stack: Vec<String> = Vec::new();
        let bytes = html.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] != b'<' {
                i += 1;
                continue;
            }
            let Some(end) = html[i..].find('>') else { return false };
            let tag = &html[i + 1..i + end];
            i += end + 1;
            let closing = tag.starts_with('/');
            let name: String =
                tag.trim_start_matches('/').chars().take_while(|c| c.is_ascii_alphanumeric()).collect::<String>();
            let name = name.to_ascii_lowercase();
            if name.is_empty() || VOID.contains(&name.as_str()) || tag.ends_with('/') {
                continue;
            }
            if closing {
                if stack.pop().as_deref() != Some(name.as_str()) {
                    return false;
                }
            } else {
                stack.push(name);
            }
        }
        stack.is_empty()
    }

    #[test]
    fn a_whole_document_keeps_its_body_and_loses_what_runs() {
        let html = "<html><head><title>T</title><style>p{}</style>\
                    <script>alert(1)</script><meta charset=\"utf-8\"><link rel=\"x\" href=\"a.css\"></head>\
                    <body class=\"x\"><p style=\"color:red\">Hi <b>there</b></p>\
                    <script>evil()</script><iframe src=\"https://x.test\">frame</iframe>\
                    <form action=\"https://x.test\"><input name=\"q\"><button>Go</button></form>\
                    <object data=\"x.swf\"></object><embed src=\"y.swf\"></body></html>";
        let cleaned = clean(html, &[]);
        assert_eq!(cleaned, "<p style=\"color:red\">Hi <b>there</b></p>Go");
        assert!(balanced(&cleaned));
    }

    #[test]
    fn a_table_a_link_a_style_and_a_picture_stay() {
        let html = "<table border=\"1\" cellpadding=\"0\"><tr><td style=\"padding:4px\">\
                    <a href=\"https://example.org/a?b=1&amp;c=2\" title=\"Go\">Link</a></td></tr></table>\
                    <p>See <img src=\"cid:logo.png\" width=\"10\" alt=\"Logo\"> here</p>";
        assert_eq!(
            clean(html, &["logo.png".to_string()]),
            "<table border=\"1\" cellpadding=\"0\"><tbody><tr><td style=\"padding:4px\">\
             <a href=\"https://example.org/a?b=1&amp;c=2\" title=\"Go\">Link</a></td></tr></tbody></table>\
             <p>See <img src=\"cid:logo.png\" width=\"10\" alt=\"Logo\"> here</p>"
        );
    }

    #[test]
    fn event_handlers_and_running_urls_go() {
        let html = "<a href=\"javascript:alert(1)\" onclick=\"x()\" ONMOUSEOVER=\"y()\">a</a>\
                    <img src=\"vbscript:msgbox\" onerror=\"z()\">\
                    <a href=\"java\tscript:alert(1)\">b</a>\
                    <img src=\"data:image/png;base64,AAAA\"><img src=\"data:text/html,<script>x</script>\">\
                    <div style=\"background:url(x.png)\" class=\"k\">c</div>";
        assert_eq!(
            clean(html, &[]),
            "<a>a</a><img><a>b</a><img src=\"data:image/png;base64,AAAA\"><img>\
             <div style=\"background:url(&quot;x.png&quot;)\" class=\"k\">c</div>"
        );
    }

    #[test]
    fn a_picture_whose_part_is_not_there_goes_and_the_others_stay() {
        let keep = [cid("a"), cid("B")];
        let html = "<img src=\"cid:a\"><img src=\"CID:b\"><img src=\"cid:c\">";
        assert_eq!(clean(html, &keep), "<img src=\"cid:a\"><img src=\"CID:b\"><img>");
    }

    #[test]
    fn only_raster_pictures_may_be_data_urls() {
        assert_eq!(
            clean("<img src=\"data:image/svg+xml;base64,PHN2Zz4=\"><img src=\"data:image/webp;base64,AA\">", &[]),
            "<img><img src=\"data:image/webp;base64,AA\">"
        );
    }

    #[test]
    fn the_visible_text_is_never_lost() {
        assert_eq!(clean("a < b & c", &[]), "a &lt; b &amp; c");
        assert_eq!(clean("Tom &#39;s &amp; Ann's", &[]), "Tom 's &amp; Ann's");
        assert_eq!(clean("caf\u{e9} \u{4e2d}\u{6587}", &[]), "caf\u{e9} \u{4e2d}\u{6587}");
        assert_eq!(clean("<p>unclosed <b>tag", &[]), "<p>unclosed <b>tag</b></p>");
        assert_eq!(clean("<body>x", &[]), "x");
        assert_eq!(clean("</body>", &[]), "");
        assert_eq!(clean("<p>&lt;script&gt; is text</p>", &[]), "<p>&lt;script&gt; is text</p>");
    }

    #[test]
    fn injected_attributes_and_text_never_become_code() {
        // A quote inside a value, then a handler: one attribute, escaped, no handler.
        assert_eq!(
            clean("<a title='x\" onclick=\"alert(1)'>", &[]),
            "<a title=\"x&quot; onclick=&quot;alert(1)\"></a>"
        );
        // A stray quote in the tag name, then a script: the text after it stays, escaped.
        let html = clean("<a x'><script>alert(1)</script>'>", &[]);
        assert_eq!(html, "<a>'&gt;</a>");
        assert!(!html.contains("script"));
        // An attribute that was never closed.
        let html = clean("<body>Hi<img src=x onerror=alert(1)//</body>", &[]);
        assert_eq!(html, "Hi<img src=\"x\">");
        // A scheme written with entities, or split by a tab, is judged after decoding.
        for href in ["&#106;avascript:alert(1)", "javascript&colon;alert(1)", "jAvA&#x0D;ScRiPt:alert(1)"] {
            let html = clean(&format!("<a href=\"{href}\">x</a>"), &[]);
            assert_eq!(html, "<a>x</a>", "{href}");
        }
        // SVG animation that would set a link's address.
        let html = clean(
            "<svg><a><animate attributeName=\"href\" values=\"javascript:alert(1)\"></animate>\
             <text>click</text></a></svg>",
            &[],
        );
        assert!(!html.contains("animate") && !html.contains("javascript"), "{html}");
        // A raw-text element that never closes swallows the rest.
        assert_eq!(clean("<plaintext><b>never</b>", &[]), "");
        assert_eq!(clean("<xmp><b>never</b>", &[]), "");
    }

    #[test]
    fn unbalanced_input_comes_out_balanced() {
        for html in [
            "<div><table><a href=\"https://x.test/p\">t",
            "<b><i><u>all open",
            "<table><tr><td>a<td>b",
            "<a href=\"https://x.test\"><div>block in a link",
        ] {
            let cleaned = clean(html, &[]);
            assert!(balanced(&cleaned), "{html} -> {cleaned}");
        }
    }

    #[test]
    fn many_open_tags_are_quick_and_kept_as_text() {
        let start = std::time::Instant::now();
        let html = clean(&"<a".repeat(200_000), &[]);
        assert!(start.elapsed() < std::time::Duration::from_secs(5), "{:?}", start.elapsed());
        assert!(!html.contains('<'), "{html:.80}");
    }

    #[test]
    fn only_the_layout_of_a_style_survives_and_the_page_beyond_it_does_not() {
        assert_eq!(
            clean("<div style=\"position:fixed;top:0;left:0;width:100%;z-index:9;color:red\">x</div>", &[]),
            "<div style=\"width:100%;color:red\">x</div>"
        );
        // Shorthands and their longhands, on a table as mail writes it.
        assert_eq!(
            clean(
                "<table style=\"border-collapse:collapse;margin:0 auto;padding:4px\">\
                 <tr><td style=\"border:1px solid #ccc;border-bottom-color:red;font-size:14px;text-align:left\">a</td></tr></table>",
                &[]
            ),
            "<table style=\"border-collapse:collapse;margin:0 auto;padding:4px\"><tbody><tr>\
             <td style=\"border:1px solid #ccc;border-bottom-color:red;font-size:14px;text-align:left\">a</td>\
             </tr></tbody></table>"
        );
        // A style that hides its element is layout too; a broken one keeps what parses.
        assert_eq!(clean("<span style=\"display:none\">x</span>", &[]), "<span style=\"display:none\">x</span>");
        assert_eq!(
            clean("<p style=\"color:red;garbage;text-indent:2em\">x</p>", &[]),
            "<p style=\"color:red;text-indent:2em\">x</p>"
        );
        assert_eq!(clean("<p style=\"COLOR:red\">x</p>", &[]), "<p style=\"\">x</p>");
        // A `url()` inside a kept property is judged as a URL.
        assert_eq!(clean("<p style=\"background:url(javascript:alert(1))\">x</p>", &[]), "<p style=\"\">x</p>");
    }

    #[test]
    fn a_body_too_deep_or_too_large_is_not_quotable() {
        assert_eq!(nesting("<div><div><p>x</p></div></div>"), 3);
        // What a browser does not read as a tag is not counted: a comment, a quoted attribute
        // value, text that looks like a tag, and elements that are taken off at once.
        assert_eq!(nesting("<!-- <div><div><div> --><p>x</p>"), 1);
        assert_eq!(nesting("<p title=\"</div></div><div>\">x</p>"), 1);
        assert_eq!(nesting("a < b, 3<4 and <3"), 0);
        assert_eq!(nesting("<br><img><hr><div><br></div>"), 1);
        // HTML ignores the slash of `<div/>`: it opens a div.
        assert_eq!(nesting("<div/>"), 1);
        assert!(quotable("<div><p>x</p></div>"));
        // 500 levels are fine, 501 are not.
        assert!(quotable(&"<div>".repeat(MAX_DEPTH)));
        assert!(!quotable(&"<div>".repeat(MAX_DEPTH + 1)));
        // A hundred thousand are refused at once: the parse stops past the limit.
        let start = std::time::Instant::now();
        assert!(!quotable(&"<div>".repeat(100_000)));
        assert!(start.elapsed() < std::time::Duration::from_secs(1), "{:?}", start.elapsed());
        // Two megabytes are the most a quote is made from.
        assert!(quotable(&"<p>x</p>".repeat(200_000)));
        assert!(!quotable(&"<p>x</p>".repeat(300_000)));
        // A tag that never closes hides the rest, as it does in a browser.
        assert_eq!(nesting("<div><p>never"), 2);
        // A real mail's table counts the parts the parser adds (tbody), and nothing is left open.
        assert!(nesting("<table><tr><td>a</td></tr></table>") >= 4);
    }

    #[test]
    fn an_end_tag_closes_only_what_the_parser_would_close() {
        // Nothing named `x` is open: the end tag is ignored, as html5ever ignores it.
        assert_eq!(nesting("<div></x><div></x>"), 2);
        // A `</span>` does not reach past an open div.
        assert_eq!(nesting("<span><div></span><span><div></span>"), 4);
        // A list item does not close past a list inside it.
        assert_eq!(nesting("<li><ul></li><li><ul></li>"), 4);
        // `</body>` and `</html>` close nothing, and their start tags open nothing.
        assert!(nesting("<body><div></body><div>") >= 2);
        // A formatting element shut by another's end tag is opened again by the parser.
        assert!(nesting("<p><b></p>x<p><b></p>x") >= 3);
        // An end tag in a script's text is text.
        assert!((2..=3).contains(&nesting("<div><script>\"</div>\"</script><div>")));
        // A quote outside a value is part of a name: it hides nothing.
        assert_eq!(nesting("<div a'><div b'><p>x</p>"), 3);
        assert_eq!(nesting("<div title='</div>'><div>"), 2);
        // The pattern that once came out as one level, and made the cleaner work for minutes.
        let body = "<div></x>".repeat(110_000);
        let start = std::time::Instant::now();
        assert!(nesting(&body) > MAX_DEPTH);
        assert!(!quotable(&body));
        let quoted = "<div a'><div>'></x>".repeat(110_000);
        assert!(!quotable(&quoted));
        assert!(start.elapsed() < std::time::Duration::from_secs(1), "{:?}", start.elapsed());
    }

    /// Each of these once made the hand-made count come out low, and the cleaner hang.
    #[test]
    fn what_fooled_the_old_count_is_refused_at_once() {
        let deep = "<div>".repeat(190_000);
        let cases = [
            // A quote opened after any `=`.
            format!("<div a=x=\">{deep}\">"),
            format!("<div =\"x>{deep}\">"),
            format!("<div a=\"x\"=\">{deep}\">"),
            // A comment that ends at `--!>`.
            format!("<!----!>{deep}-->"),
            // Elements of SVG and MathML that HTML goes into.
            format!("<svg><foreignObject>{}", "<div></x>".repeat(100_000)),
            format!("<svg><desc>{deep}"),
            format!("<svg><title>{deep}"),
            format!("<math><mi>{deep}"),
            format!("<math><mtext>{deep}"),
            format!("<math><annotation-xml encoding=\"text/html\">{deep}"),
        ];
        for html in &cases {
            let start = std::time::Instant::now();
            assert!(nesting(html) > MAX_DEPTH, "{:.60}", html);
            assert!(!quotable(html), "{:.60}", html);
            assert!(start.elapsed() < std::time::Duration::from_secs(1), "{:.60}: {:?}", html, start.elapsed());
        }
        // Raw text, as the parser reads it, is still not counted.
        assert!(quotable(&format!("<style>{deep}</style><p>x</p>")));
        assert!(quotable(&format!("<textarea>{deep}</textarea>")));
    }

    #[test]
    fn a_picture_named_with_percent_escapes_is_the_same_picture() {
        let keep = [cid("logo@x.org")];
        assert_eq!(clean("<img src=\"cid:logo%40x.org\">", &keep), "<img src=\"cid:logo%40x.org\">");
        assert_eq!(clean("<img src=\"cid:logo%40y.org\">", &keep), "<img>");
        assert_eq!(cid_references("<img src=\"cid:Logo%40X.org\">"), ["logo@x.org"]);
        // A broken escape is left as it is, and does not match.
        assert_eq!(clean("<img src=\"cid:logo%4\">", &[cid("logo@")]), "<img>");
    }

    #[test]
    fn the_pictures_the_html_refers_to_are_listed_once_without_case() {
        assert_eq!(cid_references("<img src=\"cid:Logo\"><img src='cid:logo'><a href=\"cid:x@y\">"), ["logo", "x@y"]);
        assert!(cid_references("no pictures here").is_empty());
        assert!(cid_references("cid:").is_empty());
    }

    fn cid(id: &str) -> String {
        id.to_string()
    }
}
