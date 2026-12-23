//! The birthdays of the cached contact cards. They are a column of `contact_cards`, written with the
//! card (see `contacts.rs`) and gone with it.

use rusqlite::params;

use super::Store;
use crate::{
    birthdays::{Birthday, Person},
    model::ContactRow,
    Result,
};

impl Store {
    /// The contacts that have a birthday, in the order of the contact list.
    pub fn birthdays_list(&self, account_id: &str) -> Result<Vec<Person>> {
        self.read(|c| {
            let mut stmt = c.prepare(
                "SELECT row_json, birthday FROM contact_cards
                 WHERE account_id = ?1 AND birthday IS NOT NULL ORDER BY sort_key, id",
            )?;
            let rows = stmt.query_map([account_id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
            let mut out = Vec::new();
            for row in rows {
                let (row, birthday) = row?;
                // An unreadable row (written by another version of the app) is skipped.
                let (Ok(row), Ok(birthday)) =
                    (serde_json::from_str::<ContactRow>(&row), serde_json::from_str::<Birthday>(&birthday))
                else {
                    continue;
                };
                out.push(Person { contact_id: row.id, name: row.name, birthday });
            }
            Ok(out)
        })
    }

    /// The birthday of one cached contact; `None` when it has none or is not in the cache.
    pub fn birthday_get(&self, account_id: &str, contact_id: &str) -> Result<Option<Birthday>> {
        self.read(|c| {
            let mut stmt = c.prepare("SELECT birthday FROM contact_cards WHERE account_id = ?1 AND id = ?2")?;
            let mut rows = stmt.query_map(params![account_id, contact_id], |r| r.get::<_, Option<String>>(0))?;
            let json = rows.next().transpose()?.flatten();
            Ok(json.and_then(|j| serde_json::from_str(&j).ok()))
        })
    }
}
