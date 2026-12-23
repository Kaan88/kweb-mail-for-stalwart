//! Changing one occurrence of a repeating event from the calendar's editor.

use super::Core;
use crate::{
    model::{EventInput, UpdateGuest},
    Result,
};

#[uniffi::export]
impl Core {
    /// Who an update goes to if the user saves `after` for one occurrence of this event (network): empty unless the
    /// user organises it with guests and the change is one they see. `before` is the occurrence as the form was
    /// opened with it ([`Core::event`] with its `recurrence_id`); fails like [`Core::save_occurrence`].
    pub fn occurrence_update_guests(
        &self,
        event_id: String,
        recurrence_id: String,
        before: EventInput,
        after: EventInput,
    ) -> Result<Vec<UpdateGuest>> {
        let (id, rid, before, after) = (&event_id, &recurrence_id, &before, &after);
        self.with_connection(|conn| async move { conn.occurrence_update_guests(id, rid, before, after).await })
    }

    /// Changes one occurrence of a repeating event from `before` to `after`: title, start, length, place and
    /// description (network). Everything else belongs to the series; a difference there is `Error::Invalid`, and so
    /// is an event someone else organises, and an occurrence that is no longer `before` or is gone. `told` (the
    /// addresses from [`Core::occurrence_update_guests`] the user agreed to) are sent an update; when they are not
    /// exactly the guests it goes to, nothing is written and the error is `Error::Invalid`: ask again.
    pub fn save_occurrence(
        &self,
        event_id: String,
        recurrence_id: String,
        before: EventInput,
        after: EventInput,
        told: Vec<String>,
    ) -> Result<()> {
        let account_id = self.account_id()?;
        let (id, rid, before, after, told) = (&event_id, &recurrence_id, &before, &after, &told);
        self.with_connection(|conn| async move { conn.save_occurrence(id, rid, before, after, told).await })?;
        self.store.agenda_forget_event(&account_id, &event_id)
    }
}
