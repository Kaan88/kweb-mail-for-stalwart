# Rules: calendar, tasks, contacts, device calendar

Binding for every change here. Short form of what was decided; why and how is in [m0-m8.md](../history/m0-m8.md), [m12.md](../history/m12.md), [decisions-and-feedback.md](../history/decisions-and-feedback.md), [filters-and-upstream.md](../history/filters-and-upstream.md). Replace what is outdated instead of adding.

## Calendar and contacts

- A save patches only what the app owns and leaves the rest of the entry on the server untouched.
- Who organises a meeting is decided only in `jscal::owns`: Stalwart marks it with `roles.owner` up to 1.3 and with `isOwner` from 1.4.
- The guests of a meeting the user organises are told only after a confirm that names them (`save_event_telling`, `event_update_guests`). An invitation is never changed that way.
- Repeat rules are written as the singular `recurrenceRule`; the plural is only read, and repaired on save.

## Device calendar

- Device calendar (`core/src/jmap/devcal/`): the core drives the provider and the adapter asks the named account's core. Own calendars only, sync ids `<app account id>/<id>`, no secret in the Android account. A save patches only the changed units with `ifInState`, never what the phone does not show. In a same-unit conflict the server wins; a server delete beats a phone edit, a phone delete beats a server edit. A series is read-only on the phone. A new event is claimed with a pending id and uid first and never made twice. The guard (over 50 and over a fifth, or an empty server) holds back every deletion. Titles, descriptions and places never reach a log or an error.
