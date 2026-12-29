# Rules: sending, notifications, accounts, reading

Binding for every change here. Short form of what was decided; why and how is in [m0-m8.md](../history/m0-m8.md), [m10-everyday.md](../history/m10-everyday.md), [m11-settings.md](../history/m11-settings.md), [files-sharing-push.md](../history/files-sharing-push.md), [compose-and-drafts.md](../history/compose-and-drafts.md). Replace what is outdated instead of adding.

## Sending

- A message is never sent twice and never lost (`core/src/compose/flush.rs`, `later.rs`). One handed to the server is "held" until its time; only a cancel the server confirmed makes it a draft again.
- A submit without an answer is not made again for 60 s; an Undo made meanwhile is kept (`drafts.take_back`) and carried out once the outcome is known.
- A send whose recipients were all refused stays a draft. A cancelled submission record stays on the server while a draft, a held or scheduled row or a restore note needs it: it stops an undone message from going out.

## Notifications and push

- What is on screen equals the unread mail, in the Inbox and every switched-on folder, that arrived after sign-in (for such a folder: after it was switched on) and was not already handled: swiped, or read at least once (`notifications_dismissed`, pruned 30 days after the mail left the cache). Mail marked unread again does not notify again.
- What is shown comes only from a pass over the cache, never from a push body. Mail notification ids come from the message id and are 1000 or more; lower ids are the app's own.
- An account is never left with no road: every failure of Google push falls back to the permanent connection, and the connection service carries a Google-mode account whose push does not stand. `ModeRules.mustRunService` alone decides whether that service and its entry run; the entry must not come back for accounts in Google mode.
- Push keys and message bodies never reach a log, an error or the cache. The push token is kept only to compare it (kv `web_push`, prefs `push_token`) and never reaches a log or an error.
- Server notices (`core/src/notices.rs`): showing one does not destroy it on the server. Only a notice this device showed that is over 7 days old is destroyed; "handled" only when every notice reached the screen.

## Accounts and shared data

- One core per account. Background code asks for the session of a named account, never "the" core; a notification carries its account in its tag and intent; nothing of one account (secrets, cache, settings, blob cache) is reachable through another.
- Nothing of a shared account goes into the cache, a notification, the suggestions, the device calendar or the attention rules. Every call into one names the account, because ids repeat between accounts (`core/src/jmap/shared.rs`).

## Sender check and pictures

- Sender check (`core/src/sender_check.rs`, `dev/notes/stalwart-sender-check.md`): believe only the topmost `Authentication-Results` whose authserv-id equals the `by` host of the topmost `Received`, inside the server's delivery block (starts with `Delivered-To`, only server headers, ends on the first `Return-Path`, a `Received-SPF` whose `receiver=` is that host). Stalwart does not strip a forged copy. The check is live, never cached, never for shared mail; an unchecked message shows no mark.
- "Always show pictures" (`core/src/reading.rs`) never applies to a shared account or S/MIME.
