# Making a deleted task again on Stalwart (probed 2026-12-06, local test server)

Why: the assistant's Undo of a deleted task makes it again from the server's own copy, so that
nothing the app does not edit is lost.

What was done (JMAP, `urn:ietf:params:jmap:calendars`, user `tester`):

1. `CalendarEvent/set` create of a Task with `uid`, `due`, `timeZone`, `priority`, `keywords`,
   an alert, a custom property `x-custom:thing` and `progress: completed`.
2. `CalendarEvent/get` of it, then `destroy`.
3. `create` again from the object `get` gave, without `id`, `blobId`, `baseEventId`, `isDraft`,
   `isOrigin`, `utcStart`, `utcEnd`, `mayInviteSelf`, `mayInviteOthers`, `hideAttendees`.

What came back:

- The create with the same `uid` is accepted; the new object differs from the old one only in `id`.
  `uid`, `progress`, `priority`, `keywords`, the custom property, `created` and `updated` are kept.
- Stalwart does not keep `alerts` on a create at all (not in the first `get` either), so there was
  nothing to lose there.
- The server sets `isOrigin`, `isDraft`, `version`, `useDefaultAlerts` and the `mayInvite*` and
  `hideAttendees` flags itself; the ones listed in step 3 are left out of a create
  (`jmap::calendars::SERVER_SET`).
