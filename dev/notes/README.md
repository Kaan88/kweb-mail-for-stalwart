# What real servers do

Notes from probing real Stalwart servers and reading other projects. Read the matching one before writing code against that part. Most were probed on Stalwart 1.1.0; what changed since is in [docs/history/filters-and-upstream.md](../../docs/history/filters-and-upstream.md). Paths to scratch folders in them no longer exist.

| Part | Notes |
|---|---|
| Sending, undo, send later | [stalwart-sending.md](stalwart-sending.md) |
| Folders, labels, search marks, unsubscribe | [stalwart-mail-features.md](stalwart-mail-features.md) |
| Sender check | [stalwart-sender-check.md](stalwart-sender-check.md) |
| The content type of a message | [stalwart-content-type-header.md](stalwart-content-type-header.md) |
| Calendar: a deleted entry made again; a note with an answer to an invitation | [stalwart-calendar-recreate.md](stalwart-calendar-recreate.md), [stalwart-invitation-comment.md](stalwart-invitation-comment.md) |
| Contacts by uid | [stalwart-contact-uid.md](stalwart-contact-uid.md) |
| Device calendar (how Bulwark Mobile does it) | [device-sync-research.md](device-sync-research.md) |
| Files; shared accounts | [stalwart-files.md](stalwart-files.md); [stalwart-sharing.md](stalwart-sharing.md) |
| Calendar and share notices | [stalwart-notices.md](stalwart-notices.md) |
| Filters: the app's form, and Sieve on the server | [bulwark-filters.md](bulwark-filters.md) (current), [stalwart-sieve.md](stalwart-sieve.md), [stalwart-1.2.md](stalwart-1.2.md) (`managed`) |
| Push through Google | [google-push-contract.md](google-push-contract.md) (the design), [stalwart-fcm-experiment.md](stalwart-fcm-experiment.md) (what was seen), [stalwart-fcm.md](stalwart-fcm.md) (research), [google-push-device-check.md](google-push-device-check.md) (still to be done), [stalwart-webpush.md](stalwart-webpush.md) (the server's side) |
| Server administration | [stalwart-admin-access.md](stalwart-admin-access.md), [stalwart-admin-more.md](stalwart-admin-more.md), [stalwart-admin-api-local.md](stalwart-admin-api-local.md), [stalwart-admin-features.md](stalwart-admin-features.md) with its review [stalwart-admin-critic.md](stalwart-admin-critic.md), [stalwart-webui.md](stalwart-webui.md), [stalwart-enterprise-observed.md](stalwart-enterprise-observed.md) |
| What Bulwark uses from Stalwart | [bulwark-research.md](bulwark-research.md) |

Outdated, kept as a record: [m8-rule-model-draft.md](m8-rule-model-draft.md) and [m8-critic.md](m8-critic.md) (the first filter design, replaced by Bulwark's form), [audit-m12.md](audit-m12.md) (a brief for a review of 0.1.0 to M12).
