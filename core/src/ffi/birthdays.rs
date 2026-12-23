//! Birthdays from the contacts of the signed-in account (see [`crate::birthdays`]). Both calls read
//! the cache alone: no network, offline or not, and never a shared address book, whose cards are
//! never kept.

use super::Core;
use crate::{
    birthdays::{self, AgendaBirthday, Birthday},
    Result,
};

#[uniffi::export]
impl Core {
    /// The birthdays of the user's own contacts from the day `from` up to but not including `to`
    /// (dates such as "2026-12-31" in the phone's own calendar days), by day, then by name. A span
    /// that ends before it starts or is longer than two years is `Error::Invalid`.
    pub fn birthdays(&self, from: String, to: String) -> Result<Vec<AgendaBirthday>> {
        birthdays::in_span(self.store.birthdays_list(&self.account_id()?)?, &from, &to)
    }

    /// The birthday of one of the user's own contacts as the cache has it: ask after
    /// [`Core::contact`], which keeps the card it read.
    pub fn contact_birthday(&self, contact_id: String) -> Result<Option<Birthday>> {
        self.store.birthday_get(&self.account_id()?, &contact_id)
    }
}
