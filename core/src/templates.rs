//! Saved sentence templates: a short name and a text the user inserts into a mail while writing.
//!
//! Kept per account in the key/value table on this phone only, as JSON, in the order the user set.
//! Not synced to the server (Stalwart has no standard place for them). Plain text.

use crate::{store::Store, Error, Result};

/// Where the list is kept, as JSON.
pub const TEMPLATES_KEY: &str = "compose_templates";
/// The most templates an account keeps.
pub const TEMPLATES_MAX: usize = 100;
/// The longest name, in characters.
pub const NAME_MAX_CHARS: usize = 60;
/// The longest text, in characters.
pub const TEXT_MAX_CHARS: usize = 20_000;

/// One template.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, uniffi::Record)]
pub struct ComposeTemplate {
    /// Made by the app; empty for a new one, which the core gives an id when the list is saved.
    pub id: String,
    /// What the user reads in the list: one line.
    pub name: String,
    /// What is inserted; may have several lines.
    pub text: String,
}

/// The templates of an account, in order. A damaged value reads as no templates.
pub fn load(store: &Store, account_id: &str) -> Result<Vec<ComposeTemplate>> {
    Ok(store.kv_get(account_id, TEMPLATES_KEY)?.and_then(|v| serde_json::from_str(&v).ok()).unwrap_or_default())
}

/// Replaces the list with `list` (which sets the order too): names are trimmed to one line and must
/// not be blank or repeat (case ignored), texts must not be blank, new entries get an id.
pub fn save(store: &Store, account_id: &str, list: Vec<ComposeTemplate>) -> Result<Vec<ComposeTemplate>> {
    if list.len() > TEMPLATES_MAX {
        return Err(Error::invalid(format!("At most {TEMPLATES_MAX} templates.")));
    }
    let mut out: Vec<ComposeTemplate> = Vec::with_capacity(list.len());
    for t in list {
        let name = t.name.trim().to_string();
        if name.is_empty() {
            return Err(Error::invalid("A template needs a name."));
        }
        if name.contains('\n') || name.contains('\r') {
            return Err(Error::invalid("A template name is one line."));
        }
        if name.chars().count() > NAME_MAX_CHARS {
            return Err(Error::invalid(format!("A template name has at most {NAME_MAX_CHARS} characters.")));
        }
        let text = t.text.replace("\r\n", "\n");
        if text.trim().is_empty() {
            return Err(Error::invalid("A template needs a text."));
        }
        if text.chars().count() > TEXT_MAX_CHARS {
            return Err(Error::invalid(format!("A template text has at most {TEXT_MAX_CHARS} characters.")));
        }
        if out.iter().any(|o| o.name.to_lowercase() == name.to_lowercase()) {
            return Err(Error::invalid("Two templates have the same name."));
        }
        let mut id = t.id;
        if id.is_empty() || out.iter().any(|o| o.id == id) {
            id = new_id(&out);
        }
        out.push(ComposeTemplate { id, name, text });
    }
    if out.is_empty() {
        store.kv_delete(account_id, TEMPLATES_KEY)?;
    } else {
        let json = serde_json::to_string(&out).map_err(|e| Error::invalid(e.to_string()))?;
        store.kv_set(account_id, TEMPLATES_KEY, &json)?;
    }
    Ok(out)
}

fn new_id(taken: &[ComposeTemplate]) -> String {
    let mut n = taken.len() + 1;
    loop {
        let id = format!("t{n}");
        if !taken.iter().any(|t| t.id == id) {
            return id;
        }
        n += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Account;

    fn store() -> Store {
        let st = Store::open_in_memory().unwrap();
        for id in ["a", "b"] {
            st.save_account(&Account {
                id: id.into(),
                server_url: "https://mail.example.com".into(),
                username: id.into(),
                signed_in_at: 1,
            })
            .unwrap();
        }
        st
    }

    fn t(id: &str, name: &str, text: &str) -> ComposeTemplate {
        ComposeTemplate { id: id.into(), name: name.into(), text: text.into() }
    }

    #[test]
    fn a_list_is_kept_in_order_per_account() {
        let st = store();
        assert!(load(&st, "a").unwrap().is_empty());
        let saved =
            save(&st, "a", vec![t("", "Thanks", "Thank you.\nBest"), t("", " Later ", "I will reply soon.")]).unwrap();
        assert_eq!(saved[1].name, "Later");
        assert_ne!(saved[0].id, saved[1].id);
        assert_eq!(load(&st, "a").unwrap(), saved);
        assert!(load(&st, "b").unwrap().is_empty());
        let reordered = save(&st, "a", vec![saved[1].clone(), saved[0].clone()]).unwrap();
        assert_eq!(load(&st, "a").unwrap(), reordered);
        assert_eq!(reordered[0].id, saved[1].id);
        save(&st, "a", vec![]).unwrap();
        assert!(load(&st, "a").unwrap().is_empty());
    }

    #[test]
    fn bad_entries_are_refused_and_the_old_list_stays() {
        let st = store();
        let good = save(&st, "a", vec![t("", "One", "text")]).unwrap();
        for bad in [
            vec![t("", " ", "text")],
            vec![t("", "a\nb", "text")],
            vec![t("", "Name", "  \n ")],
            vec![t("", "Same", "x"), t("", "SAME", "y")],
            vec![t("", &"n".repeat(61), "x")],
        ] {
            assert!(save(&st, "a", bad).is_err());
        }
        assert_eq!(load(&st, "a").unwrap(), good);
    }

    #[test]
    fn a_damaged_value_reads_as_empty_and_ids_do_not_repeat() {
        let st = store();
        st.kv_set("a", TEMPLATES_KEY, "not json").unwrap();
        assert!(load(&st, "a").unwrap().is_empty());
        let saved = save(&st, "a", vec![t("x", "A", "1"), t("x", "B", "2")]).unwrap();
        assert_ne!(saved[0].id, saved[1].id);
    }
}
