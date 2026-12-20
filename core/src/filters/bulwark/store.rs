//! The filters on the server, the way Bulwark's store handles them: the script that runs (else
//! the first one that is not the away message's) holds the rules in its metadata comment; the
//! app writes rules, never parses Sieve, keeps the external section as it was, and never
//! writes over a script it cannot read as rules.
//!
//! Every write checks that the scripts are still in the state the host read them at.

use std::collections::HashSet;

use super::{
    check::check_rules,
    forward::max_forwards,
    generate::{
        bulwark_requires, generate, is_managed_script_name, is_server_vacation_script, rule_requires, Options,
        VACATION_SCRIPT_NAME,
    },
    json::J,
    migrate::convert_all,
    model::{Metadata, Rule},
    read::{is_stalwart_away_script, leading_requires, read, Parsed, Reading},
};
use crate::{
    filters::{check_state, find, SAVED_NOT_READ},
    jmap::{Connection, SieveList, SieveScript},
    Error, Result,
};

/// The script the app made before it shared Bulwark's (M8).
pub const OLD_SCRIPT: &str = "kweb-filters";
/// What a new script is called, as in Bulwark.
pub const NEW_SCRIPT: &str = "filters";
const NO_FILTERS: &str = "this server has no mail filters";
const LOCKED: &str = "The filter script on the server was written by hand or by another program, and the rules in it \
                      cannot be read. Edit it as text, or start the rules over from the editor.";

/// What the server allows, for the editor to offer only what works.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Caps {
    pub regex: bool,
    pub body: bool,
    pub mime: bool,
    pub period: bool,
    pub mailboxid: bool,
    pub spamguard: bool,
    pub include: bool,
    pub envelope: bool,
    /// `maxNumberRedirects`; `None` when the server does not say.
    pub redirect_limit: Option<u64>,
    /// The most forwards one message can collect through the rules now.
    pub max_forwards_now: u32,
    pub max_size: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    /// No script of ours yet.
    None,
    Empty,
    Rules,
    Opaque,
    Foreign,
}

#[derive(Debug, Clone, PartialEq)]
pub struct View {
    pub script_name: String,
    /// The script is the one the server runs.
    pub active: bool,
    pub kind: Kind,
    /// The script's text when it is opaque or foreign.
    pub raw_text: String,
    pub rules: Vec<Rule>,
    /// The external section, as text ("" when none).
    pub external: String,
    /// The rule part is not what this app would write (see `Parsed::differs`).
    pub differs: bool,
    pub caps: Caps,
    /// The script runs the away message's script too.
    pub vacation_included: bool,
    /// The away message is on and cannot run beside the filters (no `include` here, or a script
    /// the app cannot change): switching the filters on switches it off.
    pub vacation_conflict: bool,
    /// The away message was switched on elsewhere and displaced the filters.
    pub displaced: bool,
    pub old_script_present: bool,
    /// The old script's rules in the new model.
    pub old_rules: Vec<Rule>,
    /// There is no script of the new kind yet and `rules` are the old script's.
    pub migration_pending: bool,
    /// The old script is the one the server runs.
    pub old_active: bool,
    pub vacation_forward: bool,
    /// The script runs and includes the away message: switching the filters off stops the away
    /// message too.
    pub off_stops_vacation: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Loaded {
    pub view: View,
    pub state: String,
}

struct Inspect {
    list: SieveList,
    max_size: Option<u64>,
    redirects: Option<u64>,
    extensions: Vec<String>,
    chosen: Option<SieveScript>,
    text: String,
    reading: Reading,
    /// A script of the server's away message ("vacation", or "managed" on Stalwart 1.2) runs.
    vacation_active: bool,
    /// A "vacation" script on Stalwart 1.2 that is not the away message's ([`ordinary_vacation`]).
    ordinary_vacation: Option<String>,
    old: Option<(SieveScript, String)>,
}

/// The script the server runs the away message from: "managed" where the server keeps one (Stalwart
/// 1.2), else "vacation". Next to "managed", a "vacation" script is one left from before 1.2.
fn server_vacation(scripts: &[SieveScript]) -> Option<&SieveScript> {
    scripts
        .iter()
        .find(|s| is_managed_script_name(&s.name))
        .or_else(|| scripts.iter().find(|s| s.name.eq_ignore_ascii_case(VACATION_SCRIPT_NAME)))
}

impl Inspect {
    fn has(&self, ext: &str) -> bool {
        self.extensions.iter().any(|e| e == ext)
    }

    fn parsed(&self) -> Option<&Parsed> {
        match &self.reading {
            Reading::Rules(p) => Some(p),
            _ => None,
        }
    }

    fn locked(&self) -> bool {
        matches!(self.reading, Reading::Opaque | Reading::Foreign)
    }

    /// Whether the generated script includes the away message's script.
    fn include_now(&self) -> bool {
        self.has("include") && (self.parsed().is_some_and(|p| p.meta.include_vacation) || self.vacation_active)
    }

    /// The script the include names when the filters are written (Bulwark's `vacationScriptToInclude`):
    /// the server's away script that runs now, which the filters take over from; else the one they
    /// include now, so a save of the rules leaves the away message as it is; else the server's own.
    fn vacation_name(&self) -> String {
        let scripts = &self.list.scripts;
        if let Some(active) = scripts.iter().find(|s| s.is_active && self.is_away_script(s)) {
            return active.name.clone();
        }
        if let Some(p) = self.parsed().filter(|p| p.meta.include_vacation) {
            return p.vacation_script_name.clone().unwrap_or_else(|| VACATION_SCRIPT_NAME.to_string());
        }
        server_vacation(scripts).map_or_else(|| VACATION_SCRIPT_NAME.to_string(), |s| s.name.clone())
    }

    /// The parsed include's script, as written.
    fn included_name(&self) -> Option<String> {
        let p = self.parsed().filter(|p| p.meta.include_vacation)?;
        Some(p.vacation_script_name.clone().unwrap_or_else(|| VACATION_SCRIPT_NAME.to_string()))
    }

    fn server_rules(&self) -> &str {
        self.parsed().map_or("", |p| p.server_rules.as_str())
    }

    /// Stalwart 1.2 keeps "managed".
    fn has_managed(&self) -> bool {
        self.list.scripts.iter().any(|s| is_managed_script_name(&s.name))
    }

    /// A script of the server's away message: "managed", or "vacation" unless it is an ordinary
    /// script of that name on Stalwart 1.2.
    fn is_away_script(&self, s: &SieveScript) -> bool {
        is_server_vacation_script(&s.name) && !self.is_ordinary(s)
    }

    fn is_ordinary(&self, s: &SieveScript) -> bool {
        self.ordinary_vacation.as_deref() == Some(s.id.as_str())
    }

    /// A "vacation" script left from before Stalwart 1.2 runs: it still answers, and 1.2 reports
    /// the away message off for it.
    fn stale_vacation_runs(&self) -> bool {
        self.has_managed()
            && self
                .list
                .scripts
                .iter()
                .any(|s| s.is_active && s.name.eq_ignore_ascii_case(VACATION_SCRIPT_NAME) && self.is_away_script(s))
    }
}

/// On Stalwart 1.2 (where "managed" is there) "vacation" is an ordinary name: a script of it is the
/// away message's, left from before 1.2, only when its text is exactly what Stalwart up to 1.1
/// wrote for the away message. The id of a "vacation" script that is not: it is never counted as
/// the away message, never stopped for it, and, as every "vacation", never written or taken for
/// the filters. `None` on Stalwart 1.1, where the name alone says it.
async fn ordinary_vacation(conn: &Connection, scripts: &[SieveScript]) -> Result<Option<String>> {
    if !scripts.iter().any(|s| is_managed_script_name(&s.name)) {
        return Ok(None);
    }
    let Some(script) = scripts.iter().find(|s| s.name.eq_ignore_ascii_case(VACATION_SCRIPT_NAME)) else {
        return Ok(None);
    };
    let text = conn.sieve_text(script).await?;
    Ok((!is_stalwart_away_script(&text)).then(|| script.id.clone()))
}

/// The away message's own script for the assistant's checks: the one of the server's that runs, else
/// "managed", else "vacation"; never an ordinary "vacation" of Stalwart 1.2 ([`ordinary_vacation`]).
pub async fn server_vacation_id(conn: &Connection, scripts: &[SieveScript]) -> Result<Option<String>> {
    let ordinary = ordinary_vacation(conn, scripts).await?;
    let away = |s: &&SieveScript| is_server_vacation_script(&s.name) && ordinary.as_deref() != Some(s.id.as_str());
    Ok(scripts
        .iter()
        .filter(away)
        .find(|s| s.is_active)
        .or_else(|| server_vacation(scripts).filter(away))
        .map(|s| s.id.clone()))
}

/// Whether the include is written for every sender although an audience is stored (Bulwark's
/// `isVacationAudienceIdle`, asked right before each write as in 8f28457): only where "managed"
/// runs once the write is done, as the script that runs or included by the filters that run
/// (they run when they do now or `activate` makes them), and the server says the away message is
/// off. Not known counts as on: that keeps an away message for some senders to those senders.
async fn audience_idle(conn: &Connection, ins: &Inspect, activate: bool) -> bool {
    let Some(p) = ins.parsed() else { return false };
    if p.meta.vacation_audience.is_none() {
        return false;
    }
    let filters_run = activate || ins.chosen.as_ref().is_some_and(|c| c.is_active);
    let managed_runs = match filters_run {
        // The include as the write names it.
        true => is_managed_script_name(&ins.vacation_name()),
        false => ins.list.scripts.iter().find(|s| s.is_active).is_some_and(|a| is_managed_script_name(&a.name)),
    };
    managed_runs && conn.away_message().await.is_ok_and(|a| !a.is_enabled)
}

/// How many scripts that do not run are looked into for a metadata comment.
const LOOK_INTO: usize = 5;

/// The script the filters live in: the one that runs; else one that does not run, with a
/// metadata comment (`text_of` gives a script's text), else named `filters`, else the first; never
/// the away message's, and not the old one.
async fn choose<'a, F, Fut>(scripts: &'a [SieveScript], text_of: F) -> Result<Option<(&'a SieveScript, Option<String>)>>
where
    F: Fn(&'a SieveScript) -> Fut,
    Fut: std::future::Future<Output = Result<String>>,
{
    let ours: Vec<&SieveScript> = scripts
        .iter()
        .filter(|s| !is_server_vacation_script(&s.name) && !s.name.eq_ignore_ascii_case(OLD_SCRIPT))
        .collect();
    if let Some(active) = ours.iter().find(|s| s.is_active) {
        return Ok(Some((active, None)));
    }
    let named = |s: &&&SieveScript| s.name.eq_ignore_ascii_case(NEW_SCRIPT);
    let mut ordered: Vec<&SieveScript> = ours.iter().filter(named).copied().collect();
    ordered.extend(ours.iter().filter(|s| !named(s)).copied());
    if ordered.len() > 1 {
        for script in ordered.iter().take(LOOK_INTO) {
            // A script that cannot be read now is passed over, not a failure of the whole read.
            let Ok(text) = text_of(script).await else { continue };
            if text.contains(super::model::METADATA_BEGIN) {
                return Ok(Some((script, Some(text))));
            }
        }
    }
    Ok(ordered.first().map(|s| (*s, None)))
}

async fn inspect(conn: &Connection) -> Result<Inspect> {
    if !conn.has_sieve() {
        return Err(Error::invalid(NO_FILTERS));
    }
    let list = conn.sieve_scripts().await?;
    let limits = conn.sieve_limits().await?;
    let picked = choose(&list.scripts, |s| conn.sieve_text(s)).await?;
    let (chosen, known_text) = match picked {
        Some((s, t)) => (Some(s.clone()), t),
        None => (None, None),
    };
    let (text, reading) = match &chosen {
        Some(script) => {
            let text = match known_text {
                Some(t) => t,
                None => conn.sieve_text(script).await?,
            };
            let reading = read(&text, &limits.extensions);
            (text, reading)
        }
        None => (String::new(), Reading::Empty),
    };
    let ordinary_vacation = ordinary_vacation(conn, &list.scripts).await?;
    let vacation_active = list
        .scripts
        .iter()
        .any(|s| s.is_active && is_server_vacation_script(&s.name) && ordinary_vacation.as_deref() != Some(&s.id));
    let old = match find(&list.scripts, OLD_SCRIPT) {
        Some(script) => Some((script.clone(), conn.sieve_text(script).await?)),
        None => None,
    };
    Ok(Inspect {
        list,
        max_size: limits.max_size,
        redirects: limits.max_redirects,
        extensions: limits.extensions,
        chosen,
        text,
        reading,
        vacation_active,
        ordinary_vacation,
        old,
    })
}

async fn view(conn: &Connection, ins: &Inspect) -> Result<View> {
    let old_entries = match &ins.old {
        Some((_, text)) => match crate::filters::read(text) {
            crate::filters::Reading::Rules(entries) => Some(entries),
            crate::filters::Reading::Edited => None,
        },
        None => None,
    };
    let old_rules = match &old_entries {
        Some(entries) => convert_all(entries, &conn.mailboxes().await?.0),
        None => Vec::new(),
    };
    let kind = match (&ins.chosen, &ins.reading) {
        (None, _) => Kind::None,
        (_, Reading::Empty) => Kind::Empty,
        (_, Reading::Foreign) => Kind::Foreign,
        (_, Reading::Opaque) => Kind::Opaque,
        (_, Reading::Rules(_)) => Kind::Rules,
    };
    let migration_pending = kind == Kind::None && ins.old.is_some() && old_entries.is_some();
    let (rules, external, differs, forward) = match ins.parsed() {
        Some(p) => (p.meta.rules.clone(), p.external.clone(), p.differs, p.meta.vacation_forward.clone()),
        None if migration_pending => (old_rules.clone(), String::new(), false, None),
        None => (Vec::new(), String::new(), false, None),
    };
    let vacation_included = !ins.locked() && ins.include_now();
    let active = match (&ins.chosen, &ins.old) {
        (Some(c), _) => c.is_active,
        (None, Some((o, _))) if migration_pending => o.is_active,
        _ => false,
    };
    // Switching off stops an away message: the server's, run through the include, or one written
    // into this script by another client. Stalwart reports its away message off while another
    // script runs (the include is what runs it), so the include itself is the sign it is on.
    let inline_away = ins.parsed().is_some_and(|p| {
        p.meta.vacation.as_ref().is_some_and(|v| v.get("isEnabled").is_some_and(J::truthy))
            || p.meta.vacation_forward.as_ref().is_some_and(|f| f.enabled)
    });
    // An include of Stalwart 1.2's "managed" stays while the away message is off (it answers
    // nobody then): it is the away message only while the server says that is on, and not known
    // counts as on. One of "vacation" (1.1) is written only while the away message is on.
    let include_stops = active
        && vacation_included
        && (!is_managed_script_name(&ins.vacation_name())
            || !matches!(conn.away_message().await, Ok(a) if !a.is_enabled));
    let off_stops_vacation = active && ins.chosen.is_some() && (inline_away || include_stops);
    let caps = Caps {
        regex: ins.has("regex"),
        body: ins.has("body"),
        mime: ins.has("mime"),
        period: super::period::supports_periods(&ins.extensions),
        mailboxid: ins.has("mailboxid"),
        spamguard: super::generate::supports_spam_guard(&ins.extensions),
        include: ins.has("include"),
        envelope: ins.has("envelope"),
        redirect_limit: ins.redirects,
        max_forwards_now: max_forwards(&rules, forward.as_ref()) as u32,
        max_size: ins.max_size,
    };
    Ok(View {
        script_name: ins.chosen.as_ref().map(|c| c.name.clone()).unwrap_or_default(),
        active,
        kind,
        raw_text: ins.text.clone(),
        rules,
        external,
        differs,
        caps,
        vacation_included,
        vacation_conflict: ins.vacation_active && !vacation_included,
        displaced: ins.chosen.as_ref().is_some_and(|c| !c.is_active) && ins.vacation_active,
        old_script_present: ins.old.is_some(),
        old_rules,
        migration_pending,
        old_active: ins.old.as_ref().is_some_and(|(o, _)| o.is_active),
        vacation_forward: forward.is_some_and(|f| f.enabled),
        off_stops_vacation,
    })
}

/// Reads the filters.
pub async fn load(conn: &Connection) -> Result<Loaded> {
    let ins = inspect(conn).await?;
    Ok(Loaded { view: view(conn, &ins).await?, state: ins.list.state.clone() })
}

/// After a write that went through: read again, once more on failure, and never report a
/// failed save for it.
async fn read_back(conn: &Connection) -> Result<Loaded> {
    match load(conn).await {
        Ok(l) => Ok(l),
        Err(_) => load(conn).await.map_err(|_| Error::temporary(SAVED_NOT_READ)),
    }
}

fn new_id(used: &HashSet<String>) -> Result<String> {
    loop {
        let mut bytes = [0u8; 8];
        getrandom::fill(&mut bytes).map_err(|e| Error::temporary(format!("random numbers: {e}")))?;
        let id: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        if !used.contains(&id) {
            return Ok(id);
        }
    }
}

pub fn rules_to_json(rules: &[Rule]) -> String {
    J::Arr(rules.iter().map(Rule::to_j).collect()).to_json()
}

pub fn rules_from_json(text: &str) -> Result<Vec<Rule>> {
    let j = J::parse(text).ok_or_else(|| Error::invalid("The rules are not valid JSON."))?;
    let items = j.as_arr().ok_or_else(|| Error::invalid("The rules are a JSON list."))?;
    items.iter().map(|r| Rule::from_j(r).map_err(Error::invalid)).collect()
}

/// Uploads, has the server check, and writes `text` as the filters script.
async fn put(conn: &Connection, ins: &Inspect, text: &str, activate: bool) -> Result<()> {
    if let Some(max) = ins.max_size.filter(|max| text.len() as u64 > *max) {
        return Err(Error::invalid(format!(
            "These filters are too big for the server: the script would be {} bytes and the server takes {max}. \
             Remove or shorten some rules.",
            text.len()
        )));
    }
    let blob_id = conn.sieve_upload(text).await?;
    if let Some(reason) = conn.sieve_validate(&blob_id).await? {
        return Err(Error::invalid(format!("The server does not accept these filters: {reason}")));
    }
    let (name, id) = match &ins.chosen {
        Some(c) => (c.name.as_str(), Some(c.id.as_str())),
        None => (NEW_SCRIPT, None),
    };
    conn.sieve_write(name, id, &blob_id, &ins.list.state, activate).await
}

/// The script runs when it is the active one; a first script is made active, as Bulwark does,
/// unless an ordinary "vacation" script of Stalwart 1.2 runs (it is left running, as any other
/// script the app did not write would be).
fn activate_after(ins: &Inspect) -> bool {
    match &ins.chosen {
        Some(c) => c.is_active,
        None => !ins.list.scripts.iter().any(|s| s.is_active && ins.is_ordinary(s)),
    }
}

/// How the away message's include is written beside the rules.
#[derive(Debug, Clone, Default)]
struct Include {
    name: String,
    idle: bool,
}

impl Include {
    /// `activate`: the write makes the filters run.
    async fn now(conn: &Connection, ins: &Inspect, activate: bool) -> Include {
        Include { name: ins.vacation_name(), idle: audience_idle(conn, ins, activate).await }
    }
}

fn options<'a>(
    ins: &'a Inspect,
    meta: &Metadata,
    how: &'a Include,
    ext_requires: &'a [String],
    server_rules: &'a str,
) -> Options<'a> {
    Options {
        external_requires: ext_requires,
        include_vacation: meta.include_vacation,
        vacation_script_name: &how.name,
        vacation_audience_idle: how.idle,
        server_rules,
        extensions: &ins.extensions,
    }
}

/// `meta` with `rules` in it, after every check that needs no server write; `ext_requires` are the
/// external section's tokens.
fn prepared(
    ins: &Inspect,
    mut meta: Metadata,
    rules: Vec<Rule>,
    ext_requires: &[String],
    how: &Include,
    server_rules: &str,
) -> Result<Metadata> {
    let mut rules = rules;
    // A rule keeps the keys of its own that this app does not know.
    for rule in &mut rules {
        if let Some(old) = meta.rules.iter().find(|o| o.id == rule.id) {
            for (k, v) in &old.extra {
                if !rule.extra.iter().any(|(rk, _)| rk == k) {
                    rule.extra.push((k.clone(), v.clone()));
                }
            }
        }
    }
    // A line break in a one-line value (a subject Bulwark 1.22 or 1.23 made a rule from) is saved
    // as a space, as Bulwark 1.24 saves it: the script holds none either way.
    rules.iter_mut().for_each(Rule::one_line_values);
    let mut used: HashSet<String> = rules.iter().filter(|r| !r.id.is_empty()).map(|r| r.id.clone()).collect();
    for rule in rules.iter_mut().filter(|r| r.id.is_empty()) {
        rule.id = new_id(&used)?;
        used.insert(rule.id.clone());
    }
    check_rules(&rules, &ins.extensions).map_err(Error::invalid)?;
    let include = ins.has("include") && (meta.include_vacation || ins.vacation_active);
    meta.rules = rules;
    meta.include_vacation = include;
    if !ins.extensions.is_empty() {
        let mailboxid = ins.has("mailboxid");
        for rule in meta.rules.iter().filter(|r| r.enabled) {
            if let Some(missing) = rule_requires(rule, mailboxid, &ins.extensions).into_iter().find(|e| !ins.has(e)) {
                return Err(Error::invalid(format!(
                    "The rule \"{}\" needs the Sieve extension \"{missing}\", which this server does not have.",
                    rule.name.trim()
                )));
            }
        }
        let wanted = bulwark_requires(&meta, &options(ins, &meta, how, ext_requires, server_rules));
        if let Some(missing) = wanted.iter().find(|e| !ins.has(e) && !ext_requires.contains(e)) {
            return Err(Error::invalid(format!(
                "These filters need the Sieve extension \"{missing}\", which this server does not have."
            )));
        }
    }
    Ok(meta)
}

#[allow(clippy::too_many_arguments)]
async fn write_meta(
    conn: &Connection,
    ins: &Inspect,
    meta: &Metadata,
    external: &str,
    ext_requires: &[String],
    how: &Include,
    server_rules: &str,
    activate: bool,
) -> Result<Loaded> {
    let opts = options(ins, meta, how, ext_requires, server_rules);
    put(conn, ins, &generate(meta, external, &opts), activate).await?;
    read_back(conn).await
}

async fn save_with(conn: &Connection, ins: &Inspect, rules: Vec<Rule>, activate: bool) -> Result<Loaded> {
    let (meta, external, ext_requires) = match ins.parsed() {
        Some(p) => (p.meta.clone(), p.external.clone(), p.external_requires.clone()),
        None if ins.locked() => return Err(Error::invalid(LOCKED)),
        None => (Metadata::default(), String::new(), Vec::new()),
    };
    let how = Include::now(conn, ins, activate).await;
    let server_rules = ins.server_rules();
    let meta = prepared(ins, meta, rules, &ext_requires, &how, server_rules)?;
    write_meta(conn, ins, &meta, &external, &ext_requires, &how, server_rules, activate).await
}

/// Writes `rules` as the filters. A script the app cannot read as rules is never replaced.
pub async fn save(conn: &Connection, base: Option<&str>, rules: Vec<Rule>) -> Result<Loaded> {
    let ins = inspect(conn).await?;
    check_state(base, &ins.list.state)?;
    let activate = activate_after(&ins);
    save_with(conn, &ins, rules, activate).await
}

/// What a single-rule edit does.
pub enum Edit {
    Toggle(bool),
    Up,
    Down,
    Delete,
}

/// Changes the rule `id` and saves.
pub async fn edit(conn: &Connection, base: Option<&str>, id: &str, how: Edit) -> Result<Loaded> {
    let ins = inspect(conn).await?;
    check_state(base, &ins.list.state)?;
    let mut rules = ins.parsed().map(|p| p.meta.rules.clone()).unwrap_or_default();
    let at = rules.iter().position(|r| r.id == id).ok_or_else(|| Error::invalid("That rule is not there any more."))?;
    match how {
        Edit::Toggle(on) => rules[at].enabled = on,
        Edit::Up if at > 0 => rules.swap(at, at - 1),
        Edit::Down if at + 1 < rules.len() => rules.swap(at, at + 1),
        Edit::Up | Edit::Down => {}
        Edit::Delete => {
            rules.remove(at);
        }
    }
    let activate = activate_after(&ins);
    save_with(conn, &ins, rules, activate).await
}

/// The app's "Use these filters" switch: makes the script the one the server runs, or stops
/// it. Switching on rewrites a script the app can read when the away message needs including.
pub async fn set_enabled(conn: &Connection, base: Option<&str>, on: bool) -> Result<Loaded> {
    let ins = inspect(conn).await?;
    check_state(base, &ins.list.state)?;
    let script = ins.chosen.as_ref().ok_or_else(|| Error::invalid("There are no filters saved yet."))?;
    if on {
        match ins.parsed() {
            Some(p) if needs_rewrite(conn, &ins, p).await => {
                let rules = p.meta.rules.clone();
                return save_with(conn, &ins, rules, true).await;
            }
            _ if script.is_active => {}
            _ => conn.sieve_activate(Some(&script.id), &ins.list.state).await?,
        }
    } else if script.is_active {
        conn.sieve_activate(None, &ins.list.state).await?;
    }
    read_back(conn).await
}

/// Whether the script that is there includes the away message otherwise than a write now would:
/// with or without the include, the script it names (Stalwart 1.2's "managed" took over from
/// "vacation"), or for every sender against an audience that should narrow it, once the write made the
/// filters run (it is asked for "Use these filters" switched on).
async fn needs_rewrite(conn: &Connection, ins: &Inspect, p: &Parsed) -> bool {
    if ins.include_now() != p.meta.include_vacation {
        return true;
    }
    if !p.meta.include_vacation {
        return false;
    }
    let now = Include::now(conn, ins, true).await;
    ins.included_name().as_deref() != Some(now.name.as_str())
        || (p.meta.vacation_audience.is_some() && p.vacation_audience_idle != now.idle)
}

/// Writes `text` as the script as it is (the raw editor): the server checks it first.
pub async fn raw_save(conn: &Connection, base: Option<&str>, text: &str) -> Result<Loaded> {
    let ins = inspect(conn).await?;
    check_state(base, &ins.list.state)?;
    let activate = activate_after(&ins);
    put(conn, &ins, text, activate).await?;
    read_back(conn).await
}

/// Throws the script the app cannot read away and starts with no rules.
pub async fn reset_to_visual(conn: &Connection, base: Option<&str>) -> Result<Loaded> {
    let ins = inspect(conn).await?;
    check_state(base, &ins.list.state)?;
    if !ins.locked() {
        return Err(Error::invalid("The filters can be read as rules; there is nothing to start over."));
    }
    // The rules (and unknown keys) of a metadata comment that can still be read are kept, through
    // the same checks as a save; the away parts and everything else go. Rules that fail the checks
    // are not kept.
    let kept = super::read::metadata_of(&ins.text);
    let base = Metadata { extra: kept.as_ref().map(|m| m.extra.clone()).unwrap_or_default(), ..Metadata::default() };
    // The host's server rules region stays: it is not the user's to lose.
    let region = super::read::server_rules_region(&ins.text.replace("\r\n", "\n")).map(|(_, r)| r).unwrap_or_default();
    // So are the extensions the script required, as a save keeps them, for the region may need any
    // of them (`fileinto`, `imap4flags`, ...) and the app does not read Sieve to tell which.
    // `include` is written when something needs it, and one the server no longer lists would be
    // refused.
    let requires: Vec<String> = match region.is_empty() {
        true => Vec::new(),
        false => leading_requires(&ins.text)
            .into_iter()
            .filter(|t| t != "include" && (ins.extensions.is_empty() || ins.has(t)))
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect(),
    };
    let how = Include::now(conn, &ins, activate_after(&ins)).await;
    let meta = match kept.map(|m| prepared(&ins, base.clone(), m.rules, &requires, &how, &region)) {
        Some(Ok(meta)) => meta,
        _ => prepared(&ins, base, Vec::new(), &requires, &how, &region)?,
    };
    write_meta(conn, &ins, &meta, "", &requires, &how, &region, activate_after(&ins)).await
}

/// Deletes the old `kweb-filters` script once the rules live in the new one.
pub async fn migrate_old(conn: &Connection, base: Option<&str>) -> Result<Loaded> {
    let ins = inspect(conn).await?;
    check_state(base, &ins.list.state)?;
    let (old, _) = ins.old.as_ref().ok_or_else(|| Error::invalid("There is no earlier filter script to remove."))?;
    let Some(chosen) = ins.chosen.as_ref().filter(|_| !ins.locked()) else {
        return Err(Error::invalid("Save the filters first; the earlier script is removed after that."));
    };
    let new_ids: HashSet<&str> =
        ins.parsed().map(|p| p.meta.rules.iter().map(|r| r.id.as_str()).collect()).unwrap_or_default();
    let (old_has_rules, old_ids) = match ins.old.as_ref().map(|(_, text)| crate::filters::read(text)) {
        Some(crate::filters::Reading::Rules(entries)) => {
            (!entries.is_empty(), entries.iter().map(|e| e.rule.id.clone()).collect::<Vec<_>>())
        }
        Some(crate::filters::Reading::Edited) => (true, Vec::new()),
        None => (false, Vec::new()),
    };
    if new_ids.is_empty() && old_has_rules {
        return Err(Error::invalid(
            "The new filters have no rules and the earlier script has some: save them into the new filters first.",
        ));
    }
    // Removing the running script puts the new one in its place: only when it holds the old rules.
    let moved = old_has_rules && !old_ids.is_empty() && old_ids.iter().all(|id| new_ids.contains(id.as_str()));
    if old.is_active && !chosen.is_active && !moved {
        return Err(Error::invalid(
            "The earlier script is the one that runs, and the new filters do not hold its rules. Move the old \
             rules into the new filters, or switch the new filters on, first.",
        ));
    }
    let mut state = ins.list.state.clone();
    if old.is_active {
        // The filters go on running: the new script takes the old one's place.
        conn.sieve_activate(Some(&chosen.id), &state).await?;
        let list = conn.sieve_scripts().await?;
        let ok = list.scripts.iter().any(|s| s.id == chosen.id && s.is_active)
            && list.scripts.iter().any(|s| s.id == old.id && !s.is_active);
        if !ok {
            return Err(Error::invalid("The filters changed elsewhere; read them again."));
        }
        state = list.state;
    }
    conn.sieve_destroy(&old.id, &state).await?;
    read_back(conn).await
}

/// Said when the away message would stop filters that cannot run beside it.
pub const AWAY_STOPS_FILTERS: &str = "The away message and the filters cannot run together on this server. Change the \
                                      away message in Settings.";
/// Said when the away message was saved and the filters could not be switched on again.
pub const FILTERS_NOT_BACK: &str = "The away message was saved, but the filters could not be switched on again. \
                                    Switch them on in Settings > Filters.";

/// Said when the away message was switched off but the filters still include it.
pub const AWAY_NOT_ENDED: &str = "The away message was switched off, but the filters still run it. Switch it off in \
                                  Settings > Filters.";

/// Whether the away message answers: on in its record, or run by filters that run and include it
/// (Stalwart then reports the record off), or by a "vacation" script left from before Stalwart 1.2
/// that still runs (1.2 reports the record off for it too); a script of that name on 1.2 counts
/// only when it is what 1.1 wrote ([`ordinary_vacation`]). An include of 1.2's "managed" says
/// nothing: it stays while the away message is off, and 1.2 reports that one right. Lists the
/// scripts and reads the one of the filters; a failed read is an error, never "off".
pub async fn away_answers(conn: &Connection, record_on: bool) -> Result<bool> {
    if record_on {
        return Ok(true);
    }
    let ins = match inspect(conn).await {
        Ok(ins) => ins,
        Err(Error::Invalid { msg }) if msg == NO_FILTERS => return Ok(false),
        Err(e) => return Err(e),
    };
    let scripts = &ins.list.scripts;
    let runs = ins.chosen.as_ref().is_some_and(|c| c.is_active);
    let included = ins.included_name().filter(|n| !is_managed_script_name(n));
    let included_there =
        included.is_some_and(|n| scripts.iter().any(|s| s.name.eq_ignore_ascii_case(&n) && !ins.is_ordinary(s)));
    Ok(ins.stale_vacation_runs() || (runs && included_there))
}

/// The away message with `is_enabled` as it answers ([`away_answers`]).
pub async fn away_as_it_answers(conn: &Connection) -> Result<crate::model::AwayMessage> {
    let mut away = conn.away_message().await?;
    away.is_enabled = away_answers(conn, away.is_enabled).await?;
    Ok(away)
}

/// A period boundary from Unix seconds, as the server hands the away message's dates back.
fn boundary(at: i64) -> Option<String> {
    chrono::DateTime::from_timestamp(at, 0).map(|t| t.format("%Y-%m-%dT%H:%M:%SZ").to_string())
}

/// Writes the filters with `meta` and the include as `include` (named and narrowed as a write now
/// does), or only makes them run when `activate` and that is all that differs.
async fn align_include(
    conn: &Connection,
    ins: &Inspect,
    mut meta: Metadata,
    include: bool,
    activate: bool,
) -> Result<()> {
    let Some(p) = ins.parsed() else { return Ok(()) };
    meta.include_vacation = include;
    let how = Include::now(conn, ins, activate).await;
    let same_include = !include
        || (ins.included_name().as_deref() == Some(how.name.as_str())
            && (meta.vacation_audience.is_none() || p.vacation_audience_idle == how.idle));
    if meta == p.meta && same_include {
        if let Some(c) = ins.chosen.as_ref().filter(|c| activate && !c.is_active) {
            conn.sieve_activate(Some(&c.id), &ins.list.state).await?;
        }
        return Ok(());
    }
    let (external, ext_requires) = (p.external.clone(), p.external_requires.clone());
    write_meta(conn, ins, &meta, &external, &ext_requires, &how, &p.server_rules, activate).await.map(|_| ())
}

/// The filters after the away message was written (Bulwark's `syncVacationWithFilters`, without
/// changes to forwarding or to whom the away message answers). `ran` says whether the filters ran
/// before; whether they run stays as it was, except where an away script took their place.
async fn filters_after_away(conn: &Connection, message: &crate::model::AwayMessage, ran: bool) -> Result<()> {
    let mut ins = inspect(conn).await?;
    if !message.is_enabled && ins.has_managed() {
        // A "vacation" script left from before Stalwart 1.2 answers while it runs: the server
        // switches only "managed" off. The filters take its place where they have something to run.
        // A script of that name that 1.1 did not write is someone's own and is left running.
        if ins.stale_vacation_runs() {
            let something = ins.parsed().is_some_and(|p| {
                !p.meta.rules.is_empty()
                    || p.meta.vacation_forward.as_ref().is_some_and(|f| f.enabled)
                    || !p.server_rules.is_empty()
            });
            match ins.chosen.as_ref().filter(|_| something) {
                Some(c) => conn.sieve_activate(Some(&c.id), &ins.list.state).await?,
                None => conn.sieve_activate(None, &ins.list.state).await?,
            }
            ins = inspect(conn).await?;
        }
    }
    let Some(p) = ins.parsed() else { return Ok(()) };
    let mut meta = p.meta.clone();
    if ins.has_managed() {
        // Around "managed" an audience keeps to the away message's period: outside it that script
        // answers nobody, and the include runs for every sender (Bulwark fb36e2c).
        if let Some(a) = meta.vacation_audience.as_mut() {
            a.active_from = message.from.and_then(boundary);
            a.active_until = message.until.and_then(boundary);
        }
    }
    let runs = ins.chosen.as_ref().is_some_and(|c| c.is_active);
    if message.is_enabled {
        if ran || runs {
            align_include(conn, &ins, meta, ins.include_now(), true).await?;
        }
        return Ok(());
    }
    // The include of "managed" stays: that script also runs the server's own mail rules and sender
    // lists, and answers nobody while the away message is off. An include of "vacation" goes.
    let keep =
        ins.has("include") && ins.has_managed() && ins.included_name().is_some_and(|n| is_managed_script_name(&n));
    align_include(conn, &ins, meta, keep, runs).await
}

/// Writes the away message and keeps the filters running beside it. On Stalwart switching the away
/// message on stops the filter script that runs (up to 1.1 for "vacation", on 1.2 for "managed"
/// unless the filters include it); when the filters ran before, they are switched on again with the
/// away message included (as Bulwark does). Switching it off drops an include of "vacation" and keeps
/// one of "managed". `strict`: refuse before writing when the filters ran and cannot run beside an
/// away message that is on, and fail when they could not be put right; otherwise that is best
/// effort. Returns whether the filters ran before.
pub async fn away_keeping_filters(
    conn: &Connection,
    message: &crate::model::AwayMessage,
    strict: bool,
) -> Result<bool> {
    let before = match load(conn).await {
        Ok(loaded) => Some(loaded),
        Err(Error::Invalid { msg }) if msg == NO_FILTERS => None,
        Err(e) if strict => return Err(e),
        Err(_) => None,
    };
    // A script without rules is not put back over the away message: there is nothing to keep.
    let active = before.as_ref().is_some_and(|l| l.view.active && l.view.kind != Kind::Empty);
    let can_run = before.as_ref().is_some_and(|l| l.view.caps.include && l.view.kind == Kind::Rules);
    if strict && active && message.is_enabled && !can_run {
        return Err(Error::invalid(AWAY_STOPS_FILTERS));
    }
    conn.set_away_message(message).await?;
    if before.is_none() {
        return Ok(active);
    }
    if filters_after_away(conn, message, active).await.is_err() && strict {
        return Err(Error::temporary(if message.is_enabled { FILTERS_NOT_BACK } else { AWAY_NOT_ENDED }));
    }
    Ok(active)
}
