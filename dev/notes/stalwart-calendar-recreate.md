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
- Alerts: a Task alert sent on the create without `relativeTo` was not kept (the first probe), but
  an alert added later by an update (`"trigger": {"@type": "OffsetTrigger", "offset": "-PT15M",
  "relativeTo": "end"}`, `useDefaultAlerts: false`) is in the `get`, and making the task again from
  that copy keeps it whole (second probe, same day). So no patch after the create is needed.
- A second create with a `uid` the account has is refused: `notCreated` with `invalidProperties`,
  "An event with UID … already exists.", `properties: ["uid"]`. `CalendarEvent/query` with the
  filter `{"uid": …}` finds the entry, which is how a lost answer to the re-make is recognised
  (`Connection::recreate_event`).
- The server sets `isOrigin`, `isDraft`, `version`, `useDefaultAlerts` and the `mayInvite*` and
  `hideAttendees` flags itself; the ones listed in step 3 are left out of a create
  (`jmap::calendars::SERVER_SET`).
