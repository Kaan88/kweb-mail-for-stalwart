//! Entries of a calendar that is filled from a subscription can only be read: a finding offers no change of them.

use std::collections::HashSet;

use super::{Finding, PhoneAction};

/// Takes the changes of these entries (event and task ids) out of the findings; what only reads stays.
pub fn without_changes(findings: &mut [Finding], entries: &HashSet<&str>) {
    if entries.is_empty() {
        return;
    }
    for finding in findings {
        finding.phone.retain_mut(|action| match action {
            PhoneAction::MoveEvent { event_id, .. }
            | PhoneAction::FindSlot { event_id, .. }
            | PhoneAction::Respond { event_id, .. } => !entries.contains(event_id.as_str()),
            PhoneAction::MarkDone { task_id } => !entries.contains(task_id.as_str()),
            PhoneAction::MoveToday { task_ids } => {
                task_ids.retain(|id| !entries.contains(id.as_str()));
                !task_ids.is_empty()
            }
            _ => true,
        });
    }
}
