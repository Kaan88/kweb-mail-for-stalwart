# Plan

What kweb mail is, what was decided, and what is open. How each part was built, decided and checked is in [docs/history/](docs/history/) (index at the end); the rules that code must keep are in [docs/rules/](docs/rules/); what each release holds is in [CHANGELOG.md](CHANGELOG.md).

## Goal

A simple native Android mail client for a Stalwart server, with a Rust core and a Kotlin interface.

The first priority is notifications:

- New mail shows a notification within a few seconds, with the screen off.
- A notification disappears by itself when the mail is read, archived or deleted on any other device.
- The app can show the user, at any time, whether delivery is working.

M0 to M14 are built. The scope is one person's mail, calendar, tasks, contacts, files, filters and assistant. No company features.

## Decisions

| Decision | Choice | Why |
|---|---|---|
| Core language | Rust | Sync, cache and notification rules are testable on the desktop. |
| Interface | Kotlin, Jetpack Compose | Android's first-class toolkit; services and notifications are Kotlin APIs. |
| Bridge | UniFFI | Generates the Kotlin bindings from the Rust interface. |
| Name | "kweb mail for Stalwart"; "kweb mail" under the icon | It says what the app works with. "Stalwart" is only used descriptively: no Stalwart logo, and the README says the project is independent. |
| Server | Stalwart 1.1 or later, JMAP only | No IMAP, POP3, SMTP or ManageSieve code. Other JMAP servers are not tested, so the core may rely on Stalwart's own behaviour (server-fired calendar alerts, its OAuth client registration). |
| Push | The app's own JMAP EventSource connection, held by a foreground service (type `specialUse`); push through Google as an option, falling back to the connection | No relay, about 1 s delay. UnifiedPush was dropped (2026-11-14): it needs a second app that keeps its own connection. |
| Sign-in | OAuth 2.0 authorization code with PKCE in the browser | Passkeys work; no password is stored. |
| Accounts | Several, one core per account | Nothing of one account is reachable through another. |
| Assistant | Only the OpenAI protocol, to services the user brings, or the user's own ChatGPT plan | One protocol, no server of ours (2026-11-25; ChatGPT sign-in 2026-12-20). |
| Distribution | Signed APK on GitHub with its own updater; an F-Droid flavor without it, same signature | No Play Store review, which also avoids its foreground-service rules. |
| Branding | Ward: crimson `#c8234a` (dark `#f0577a`), ink `#1b1d2a` (dark `#eceef4`), tint `#fde4ea` (dark `#4a1424`); files in [branding/ward](branding/ward) | The icon and the name only. |
| Look | Material You (Material 3 Expressive). Ward is the default theme; the phone's wallpaper palette and other built-in palettes are in Settings > Appearance (`ui/theme/Palettes.kt`). Light or dark follows the system. | Owner, 2026-11-14. Mock-ups: [design/mockups-material.html](design/mockups-material.html); [design/mockups.html](design/mockups.html) is the earlier design, with the capability table. |
| Licence | MIT | As Postern, whose sign-in and EventSource code was ported. |

Not planned: IMAP, POP3, SMTP or ManageSieve; a full Sieve editor; OpenKeychain; on-device Gemini Nano; booking pages, meeting polls, video meetings (owner, 2026-12-23).

## Layout of the repository

```
core/                  Rust crate (kweb-core); all network and data work
  src/auth             OAuth, token renewal
  src/jmap             requests and types: mail, calendars, contacts, files, sharing, admin; devcal/ is the device calendar
  src/store            SQLite cache: mailboxes, messages, state strings, outbox, drafts, shown notifications
  src/sync             changes since the last state, full resync when the server cannot give them
  src/push, webpush    EventSource stream and backoff; push through Google
  src/notify           decides which notifications should exist
  src/actions          mark read, archive, delete, move; queued when offline
  src/compose          drafts, sending, undo, send later
  src/filters          filter rules; bulwark/ reads and writes Bulwark's form
  src/assistant        the assistant and its cards; attention/ finds things without a model
  src/crypto           S/MIME and OpenPGP
  src/ffi.rs, ffi/     the UniFFI interface
  tests/               against a mock Stalwart (tests/support/)
cli/                   desktop program that drives the core against a real server
android/               Gradle project: Compose screens, services, receivers
design/, branding/     mock-ups, design reviews, icon
dev/                   test servers, emulator, release, F-Droid; notes/ is what real servers do
docs/rules/            rules per area
docs/history/          what was built, decided and checked
reports/, research_notes/   the comparison with other mail clients
```

The Kotlin side never talks to the server. It calls the core and renders what the core returns.

## The notification rule

The core holds one rule: **the notifications on screen must equal the unread mail, in the Inbox and every folder the user switched on, that arrived after sign-in (for such a folder: after it was switched on) and that the user has not handled: swiped away, or read at least once.**

Each time the rule runs, the core compares that set with what it last told Android to show, and returns two lists: post these, cancel these.

It runs when the server pushes a state change, the connection is re-established, the 15-minute background check fires, the app comes to the foreground, or the phone finishes booting.

Details that make it hold:

- The shown set is stored in SQLite, so a killed process does not forget what is on screen.
- A notification's Android id is derived from the message id, so posting twice updates instead of duplicating.
- A swipe-away is recorded, so that mail is not posted again.
- Removal is silent. Only a genuinely new message makes a sound.
- Actions (the user's choice of up to three from Archive, Delete, Mark read, Reply; default Delete, Mark read, Reply) go through the core, also when the app was not running.

The test table for the phone is in [docs/history/m0-m8.md](docs/history/m0-m8.md), "M2: notifications".

## Owner's open list

Take an item out when it is done, and say how in the matching file of `docs/history/`.

**Next**
1. Speed (owner, 2026-12-24; seen on the phone, causes not looked for yet). (a) Opening a long conversation, and sometimes a single message, stutters, as if the WebView were loaded for the first time or nothing were kept: measure on a release build before changing anything (first WebView of the process, one per open card, height and fit passes, body reads; `ui/thread/MailWebView.kt`, `MessageCard.kt`). (b) Marking hundreds of messages as read takes long and seems to go one by one: `MailActions.markRead` makes one action per message; trace it and "Mark all read" down to the `Email/set` requests and the cache writes.
2. The draft pull requests: birthdays from contacts in the agenda (#48); subscribed calendars read-only (#49; until then an edit made on the phone to one can be overwritten by the next refresh, because Bulwark lists them in the Inbox's private metadata key `calendar.feed-mirrors`); changing one occurrence in the editor (#50; `edit_is_over` must keep using `devcal::apply_patch`). Rebase, review by another model, emulator check, then merge.

**To check on the phone or a device**
- The current release by hand, M3 to M14. Nothing of M9 has been seen there, and nothing of 0.3.6 to 0.3.9 was reported yet. For 0.3.9: open an own meeting and the filters, before the server moves to Stalwart 1.4.
- Sending after the hold, against the real server and relay.
- Sign in with ChatGPT and a chat with a real account ([docs/history/m14-chatgpt.md](docs/history/m14-chatgpt.md), "Not checked").
- Google push: switching back on the bound road; the device check and the audit (`dev/notes/google-push-device-check.md`; look at the Delivery check screen first, the accounts may be in either mode).
- Server administration: Logs failed to read on the owner's phone (2026-12-06).
- The owner deletes the test API key on the real server.

**Not seen on any screen** (as recorded; some may have been opened since)
- The "Not allowed for this account" rows; the assistant's Service dropdown; Markdown in the assistant's answers; the filter editor's "Delivered to" field; the newer bars and texts of 0.3.6; the device calendar's switch-off dialog; the thread's "Not delivered to" line. M9 on the emulator: only what stage 5 added.

**To do**
- The guests list of one date (`jscal::detail_at`) shows the guests of the series only, not somebody invited to that date alone; the delete question does name them.
- A large signed or encrypted message has only 60 s to upload (`MESSAGE_UPLOAD_LIMIT`), because it goes up under the send lock and the pass lock. To lift that, upload the bytes outside both locks, then take the lock and check state and revision before the import.
- CI's android job ran out of Java heap once while packaging the release APK (2026-12-29, `mergeGithubReleaseNativeDebugMetadata`; the rerun passed). If it happens again, raise `org.gradle.jvmargs` (2 GB) in `android/gradle.properties`.
- The core test `reading::a_server_that_cannot_be_reached_is_the_one_failure_that_says_offline` fails now and then (5 of 50 runs alone; CI on `main`, 2026-12-29, "the connection broke"): `shut_down()` in `core/tests/support/mod.rs` does not wait until the mock server has stopped. Fix the helper; until then rerun the job.
- Java on the development PC went from 21 to 25 (seen 2026-12-29). Signing works with it; an Android build has not been tried.
- `rsa` 0.10 with `pgp` 0.23 (branch `deps/rsa-0.10`, #28, #59): waits until the crates `pgp` pins are stable. `core-ktx` 1.20 (#38) needs compileSdk 37.
- F-Droid: reopen or resubmit the merge request from mid-February 2027 (`dev/fdroid/README.md`, "Checked and open"); store screenshots in `fastlane/`, an ABI split if they ask.
- Before the final release, compare every screen on the emulator with the mock-ups in each theme ([docs/history/m10-everyday.md](docs/history/m10-everyday.md), "Before the final release").

**Known small faults, left for later** (Astra's review of 0.3.8, 2026-12-23; read in the code, not tried on a server. More, each narrow: [docs/history/releases-and-reviews.md](docs/history/releases-and-reviews.md))
- Drafts: a server draft whose HTML holds pictures as `data:` addresses loses them, and its formatting, when it is changed here; an erased text can come back when Android ends the process between the two last saves; text in a recipient field that is not an address yet is not kept when Compose is closed; an upload that fails after Compose was closed is only in the log.
- Calendar: an occurrence with its own time zone or all-day setting is shown and edited with those of its series, while the check whether it is over reads its own (`jscal.rs` `occurrence_end`, `assistant/events.rs`); a floating or all-day meeting counts as over only up to about a day after its end, so its guests may be promised a cancellation the server does not send; changing one occurrence's place drops other place details set for it alone (`chat_events.rs`).
- Filters: the pattern check finds look-around, back-references, atomic groups and the like, not every pattern the server refuses (the server refuses a too complex one when saving).
- Undo of "Report spam" in a view of a folder with its subfolders returns the mail to the parent folder. Inline `cid:` pictures in decrypted mail show as files. The thread's top bar slides with each page of the pager. In mail, selection exists only in the main list.

**Limits**
- `http:` pictures never load (cleartext is off). A sign-in cannot be cancelled inside the core. A calendar alert pushed during a reconnect is lost.
- A sign-in made before a scope was added (files, settings, security) must be repeated to see that part.
- A note with an invitation's answer: Stalwart stores `participationComment` but did not send it to the organiser (1.3.2, `dev/notes/stalwart-invitation-comment.md`). Proposing a new time works only for Exchange clients.

**Worth adding** (from the release checks; details in [docs/history/filters-and-upstream.md](docs/history/filters-and-upstream.md))
- Mail: read receipts (MDN, RFC 9007), Copy to folder, saved searches, sending from plus addresses, signatures over 2,047 characters (Stalwart takes 100 KB), resumable downloads (Range and ETag).
- Filters and away: a preview of a rule and applying it to existing mail; "Filter mail like this" sets "include spam" when `X-Spam-Status` says `reason=card-exists` or `reason=trusted-reply`; switching the away message off also ends Bulwark's away forwarding; showing a reply that only a leftover `vacation` script holds.
- Other: working hours for `find_free_time`, the phone's language on the sign-in page, settings sync (Bulwark Mobile), names for the booking and poll task types in server administration.
- Bulwark has and the app lacks, not judged yet: reply with attachments, a long-press menu on links, moving a rule to the top or bottom, star colours, public links to calendars, required secure delivery, copying to a new contact.

**Maybe, the owner decides later**
- Rich-text copy and paste inside compose: copying bold or a list pastes it plain today, because the formats live beside the text (`compose/ComposeScreen.kt` `VisualTransformation`, `ComposeViewModel.kt`). Medium to high cost.
- Explain on selected text (JavaScript is on for the fit script, so `getSelection()` works), keeping an opened quote across recycling, settings search, editor insets with 3-button navigation (check on the emulator).
- More ideas (snooze, mute, pin, widgets, app lock, Turkish and others): [docs/history/m10-everyday.md](docs/history/m10-everyday.md), "For later consideration" and "Maybe"; the comparison with other clients is in `reports/`.

**Set aside for later (owner, second walkthrough, 2026-12-06)**
- One assistant sheet in a conversation; the search bar and chips scrolling away and a shrinking Compose button; one Settings row component; one control for exclusive choices and a caret on every menu; landscape layouts for Calendar and Compose; one icon per meaning and one date format; tighter mail rows and smaller subjects; masked addresses name first; a colour dot for labels; a pager hint; moving secondary Compose buttons into a menu.

**Paused**
- The Android 17 move, branch `feat/android-17`.
- UI experiments, branch `exp/fancy-ui`: a separate app `ovh.kweb.mail.exp` ("kweb mail (experiments)", flavor `exp`, debug only) with switches in Appearance > Experiments: frost, a shared-element open, Expressive motion, liquid glass (Kyant Backdrop 1.0.x). Installed on the owner's phone; never merged or released unless the owner says so. Owner (2026-12-06): promising; later a more thorough and tasteful inclusion, the glass renamed and reworked to look like Material You rather than Apple. Not now.

## Where the history is

Until 2026-12-29 all of this stood in PLAN.md. Code comments, notes and commits that say "PLAN.md, M10" mean these files.

| File in `docs/history/` | Holds |
|---|---|
| [m0-m8.md](docs/history/m0-m8.md) | The first milestones as planned and built: sync, notifications, reading, sending, calendar, contacts, files, first filters |
| [m9-encryption.md](docs/history/m9-encryption.md) | S/MIME, OpenPGP, keys, smart cards |
| [m10-everyday.md](docs/history/m10-everyday.md) | Everyday features, several accounts, server administration, the idea lists |
| [m11-settings.md](docs/history/m11-settings.md) | Settings, notifications per address, polish |
| [m12.md](docs/history/m12.md) | Tags, device calendar, sender check, updater, themes, Home and the attention rules |
| [m13.md](docs/history/m13.md) | The owner's list of 2026-11-23 |
| [m14-chatgpt.md](docs/history/m14-chatgpt.md) | Sign in with ChatGPT, more chat tools |
| [assistant.md](docs/history/assistant.md) | The assistant's rounds and stages, automatic changes, cards |
| [files-sharing-push.md](docs/history/files-sharing-push.md) | Files, "Shared with me", Google push, why there is no Enterprise test server |
| [filters-and-upstream.md](docs/history/filters-and-upstream.md) | Bulwark's filter form; every check of a new Stalwart or Bulwark release |
| [compose-and-drafts.md](docs/history/compose-and-drafts.md) | Replies, rich text, drafts, the sending bar |
| [decisions-and-feedback.md](docs/history/decisions-and-feedback.md) | Smaller choices "decided without asking", phone feedback, the assistant's list of services |
| [walkthroughs-and-audits.md](docs/history/walkthroughs-and-audits.md) | Walkthroughs, outside UI audits, selection in Calendar and Tasks |
| [releases-and-reviews.md](docs/history/releases-and-reviews.md) | The 0.3.8 round, release reviews, older releases |
