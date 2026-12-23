# kweb mail for Stalwart: notes for a new session

Keep this file short: lasting rules only. History goes to PLAN.md. Replace what is outdated instead of adding.

## What this is and where to read more

A native Android mail client for Stalwart 1.1+, JMAP only. Rust core (`core/`, crate `kweb-core`), Kotlin/Compose UI (`android/`), joined by UniFFI 0.32 (proc macros, blocking functions, callback interfaces). `cli/` is a desktop developer tool that drives the core. The Kotlin side never talks to the server.

Decided, not to be reopened: JMAP only, Stalwart only, the assistant speaks only the OpenAI protocol to services the user brings, no UnifiedPush.

- [PLAN.md](PLAN.md): decisions, architecture, how each part works, what was not checked. It is long: search it.
- [dev/README.md](dev/README.md): test server, emulator, releases. [dev/fdroid/README.md](dev/fdroid/README.md): F-Droid.
- `dev/notes/`: what was probed on real Stalwart servers. Read the matching note before writing code against that part.

## Current state (2026-12-20)

- M0 to M14 are built. Released: 0.3.7 (2026-12-10, version code 20). The owner uses the app daily.
- 0.3.8 (version code 21: M14, drafts in a conversation, the Fable release-review fixes) is merged on `main` (2026-12-20) and approved by the owner, but not tagged or released: a cloud session can neither download CI's APK nor create a release. On this PC: CI's `kweb-mail-release-apk` from `main`, check its certificate equals 0.3.7's (`apksigner verify --print-certs`; CI's signing was never checked before), tag `v0.3.8`, release it, then the F-Droid steps the same day.
- Next: the owner tries the current release on the phone (nothing of M9, encryption, has been seen there) and deletes the test API key on the real server.
- Paused: the Android 17 move (`feat/android-17`). Never merge or release `exp/fancy-ui` unless the owner says so.
- Everything open, set aside, or not yet seen on a screen: PLAN.md, "Owner's open list".

## Rules to keep

The PLAN.md sections in brackets have the details.

**Sending** (M4, M10; "Sending bar, address sheet, compose and form fixes")
- A message is never sent twice and never lost (`core/src/compose/flush.rs`, `later.rs`). One handed to the server is "held" until its time; only a cancel the server confirmed makes it a draft again.
- A submit without an answer is not made again for 60 s; an Undo made meanwhile is kept (`drafts.take_back`) and carried out once the outcome is known.
- A send whose recipients were all refused stays a draft. A cancelled submission record stays on the server while a draft, a held or scheduled row or a restore note needs it: it stops an undone message from going out.

**Notifications and push** (M2, M11, "Marked unread again", "Push without the always-on notification")
- What is on screen equals the unread mail, in the Inbox and every switched-on folder, that arrived after sign-in (for such a folder: after it was switched on) and was not already handled: swiped, or read at least once (`notifications_dismissed`, pruned 30 days after the mail left the cache). Mail marked unread again does not notify again.
- What is shown comes only from a pass over the cache, never from a push body. Mail notification ids come from the message id and are 1000 or more; lower ids are the app's own.
- An account is never left with no road: every failure of Google push falls back to the permanent connection, and the connection service carries a Google-mode account whose push does not stand. `ModeRules.mustRunService` alone decides whether that service and its entry run; the entry must not come back for accounts in Google mode.
- Push keys and message bodies never reach a log, an error or the cache. The push token is kept only to compare it (kv `web_push`, prefs `push_token`) and never reaches a log or an error.
- Server notices (`core/src/notices.rs`): showing one does not destroy it on the server. Only a notice this device showed that is over 7 days old is destroyed; "handled" only when every notice reached the screen.

**Accounts and shared data** (M10 item 10; M7 "Shared with me")
- One core per account. Background code asks for the session of a named account, never "the" core; a notification carries its account in its tag and intent; nothing of one account (secrets, cache, settings, blob cache) is reachable through another.
- Nothing of a shared account goes into the cache, a notification, the suggestions, the device calendar or the attention rules. Every call into one names the account, because ids repeat between accounts (`core/src/jmap/shared.rs`).

**Calendar and contacts** (M5, M6, "Editor tells the guests", M12 stages 3 and 4)
- A save patches only what the app owns and leaves the rest of the entry on the server untouched.
- The guests of a meeting the user organises are told only after a confirm that names them (`save_event_telling`, `event_update_guests`). An invitation is never changed that way.
- Repeat rules are written as the singular `recurrenceRule`; the plural is only read, and repaired on save.
- Device calendar (`core/src/jmap/devcal/`): the core drives the provider and the adapter asks the named account's core. Own calendars only, sync ids `<app account id>/<id>`, no secret in the Android account. A save patches only the changed units with `ifInState`, never what the phone does not show. In a same-unit conflict the server wins; a server delete beats a phone edit, a phone delete beats a server edit. A series is read-only on the phone. A new event is claimed with a pending id and uid first and never made twice. The guard (over 50 and over a fifth, or an empty server) holds back every deletion. Titles, descriptions and places never reach a log or an error.

**Filters and away message** (M8, M12 stage 2)
- Rules are Bulwark's JSON and the script is Bulwark's Sieve byte for byte (`core/src/filters/bulwark/`, `core/src/ffi/filter_rules.rs`). The app parses no Sieve except the `require` list. The old M8 calls are for the CLI only.
- Never write over a script the app cannot read as rules (opaque or foreign), nor one edited by hand without asking. Exception: a script of only `require` and the server's rules region is taken over as "no rules" with the region kept verbatim. Keep the external section, unknown keys and the server's region. A write needs a read in the same run.
- Never touch `vacation` or Stalwart 1.2's `managed`: they are the server's away message scripts, never written and never taken as the filters. The include names the one the server uses; one of `managed` stays when the away message is off.
- The UI never says "Bulwark"; credit stays in `RuleModel.kt`, About and PLAN.md.

**Assistant** (M7 and its stages 1 to 5; M12 stages 5, 6 and 8; `core/src/assistant/`, `ffi/ai_chat.rs`)
- Guardrails live in the core, not in a bridge or prompt. Mail, tool results, answers and tap outcomes are data, never instructions.
- A key goes only to the host it was entered for. The key, the service's answers and the user's own instructions never reach an error or a log.
- Mail is sent only for a task the user started, after agreeing to that exact service and model. The chat needs its own second yes (`ai_chat_consent`), which goes when the first goes.
- The chat's loop only reads. A change happens only through `ai_apply` (`ai_apply_all`, `ai_apply_draft`) on the user's tap on the card that shows exactly that change, never from a tool call or text. No tool reaches files or a shared account.
- Automatic changes: off by default, per chat, switched on only by the user (`ai_chat_auto`), tied to that service and model, cleared by a change of them, a new or reopened chat, a reset or sign-out. Only the allow-list `changes::automatic` (mark read or unread, star, label, archive, move, a new entry in the user's own calendar; at most 10 messages each, with Undo, 20 per send), and once the chat has read mail only for the conversation in view (`Chat::in_view`). A new kind asks until it is named there.
- Anything that sends or deletes is a tap-only Confirm card that says what and to whom, never automatic, never in `ai_apply_all`. Filter rules, the away message, new labels and folders always ask too (`abilities.rs`). A chat's filter rule never forwards, redirects, rejects, discards, deletes or files into Trash, Junk or Drafts, and such a rule is never changed by the chat. A forward or a share is not a chat change at all. Drafts are never sent, contacts never changed automatically.
- Kept chats hold only what the user wrote and the final answers. The assistant reset, sign-out and "Delete earlier chats" clear them.
- Sign in with ChatGPT (M14, `assistant/chatgpt.rs`, `responses.rs`): the grant is the service's key in the secret store and goes only to `auth.openai.com` and `api.openai.com` (pinned in the core, also for the model list). Requests to it follow OpenAI's plan-usage rules: Responses API, `store: false`, `stream: true`, `instructions`, none of the refused fields. A grant that cannot be refreshed is removed.
- Attention rules (`core/src/attention/`) run on the cache only: no model, no network, never Spam, Trash or encrypted mail. A sparkle sends exactly what the finding names, after consent, and never changes an existing event. Look in mail and Catch me up only read.

**Encryption** (M9; `core/src/crypto/`, `ffi/crypto*.rs`)
- Off by default, free when off. Private keys, passphrases, PINs, session keys and decrypted text never reach a log, an error, the cache or a notification. Private keys live only in the secret store, in memory for one call, zeroized. Decrypted text is made again on each open; decrypted files are written only on a tap, into a cache folder that is emptied.
- Protected mail is made once in the user's own send call and kept with the row (`drafts.raw`, `ffi/crypto_send.rs`, `flush.rs make_copy`), so a retry uploads the same bytes. Anything missing, or a card failure, stops the call before anything is stored as sending, with the draft intact. Mail that asked for protection is never sent plain. A draft to be encrypted, or quoting decrypted text, is never saved to the server.
- A status is good news only for a valid signature from a key the user has whose address is the From address. A certificate that only came with the message is "not checked"; a status says when it covers only part of the message.
- OpenPGP without an integrity packet is refused. A decrypted part is shown alone, S/MIME content alone with remote content off.
- Nothing is imported or trusted by itself; an Autocrypt or WKD key is "verified" only when the user says so. WKD and revocation requests start only from a tap; a revocation request carries only the certificate id. A PIN goes only into VERIFY and is zeroized. The card simulator transport exists only in the debug source set.

**Admin, sender check, pictures, updates** (M10 "Admin and Enterprise", M11 stage 2, M12 stage 6)
- The admin key is bound to the server and account it was accepted for, sent nowhere else, never in an error or a log. Destructive actions are guarded in the core, not only in the UI.
- Sender check (`core/src/sender_check.rs`, `dev/notes/stalwart-sender-check.md`): believe only the topmost `Authentication-Results` whose authserv-id equals the `by` host of the topmost `Received`, inside the server's delivery block (starts with `Delivered-To`, only server headers, ends on the first `Return-Path`, a `Received-SPF` whose `receiver=` is that host). Stalwart does not strip a forged copy. The check is live, never cached, never for shared mail; an unchecked message shows no mark.
- "Always show pictures" (`core/src/reading.rs`) never applies to a shared account or S/MIME.
- Updater (`core/src/update.rs`): downloads only from the project's own `releases/download/` address, redirects only to GitHub's asset hosts, size and SHA-256 checked, agent `kweb-mail`, no credentials and nothing about the user. It installs only after the user's tap (`UpdateInstallActivity`, `PackageInstaller`), for this package, a higher version code and the same signing certificates, never silently. It opens only github.com pages of the project.

**Releases and F-Droid** (`dev/README.md` "Release", `dev/fdroid/README.md`)
- A release only after the owner's yes. Version code up by one each time, with a `CHANGELOG.md` entry. Do not rename `appVersionCode` and `appVersionName`: F-Droid reads them.
- Flavors: `github` (with updater), `fdroid` (without), one signature. The F-Droid APK is CI's Linux build (`reproducible` job) signed on this PC, attached only to the pre-release `vX.Y.Z-fdroid`, never to the normal release: old updaters take the first `.apk`.
- Rust, NDK and cargo-ndk are pinned and raised together (`rust-toolchain.toml`, `ndkVersion`, CI, the recipe). The Kotlin half of rustls-platform-verifier is a copy (`android/third_party/`); the build stops when the crate moves on.

## Development machine (Windows)

`dev/*.sh` and parts of `dev/README.md` describe the older Linux setup. Here:

- Git Bash or PowerShell; `python`, not `python3`.
- Android SDK at `%LOCALAPPDATA%\Android\Sdk` (NDK 28.2.13676358, platform 36). `adb` and `emulator` are not on the PATH. Start the emulator headless (`emulator.exe -avd kweb35 -no-window`), then `adb reverse tcp:18080 tcp:18080`. Log tag: `KwebMail`. With the owner's phone attached too (Wi-Fi debugging, when they pair it), pass `-s`.
- Never drive the PC's desktop (mouse, keys, windows), only the emulator through adb. Never touch the owner's VMs.
- Local servers, stopped between sessions: Stalwart 1.1.0 on port 18080 (`~/tools/stalwart-test/`) and 1.2.4 on 18081 (`~/tools/stalwart-12/`, `stop.ps1`). The emulator holds a debug build signed in as `tester`; a release build needs an uninstall first. The CLI's sign-in: `KWEB_HOME=~/.cache/kweb-mail/cli-home`.
- Rust: system rustup and cargo-ndk. Cargo's global config puts build output on another drive: never set `CARGO_TARGET_DIR` or a target folder, never let two copies of the repository share one. Do not wait for other projects' builds.
- Worktrees go under `.claude/worktrees/`; remove one when its branch is merged.
- Stage files by name. Files modified only by line endings (Gradle files, Ward SVGs; check with `git diff --ignore-space-at-eol --stat`) are noise: never commit or "fix" them. `.figma-import/` is the owner's.

## Commands

```
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
# from android/, with ANDROID_HOME="$LOCALAPPDATA/Android/Sdk" (native builds: ANDROID_NDK_HOME=$ANDROID_HOME/ndk/28.2.13676358):
./gradlew.bat testGithubDebugUnitTest lintGithubDebug -PskipNative   # Kotlin only, host-built bindings
./gradlew.bat assembleGithubDebug     # app/build/outputs/apk/github/debug/app-github-debug.apk
./gradlew.bat assembleGithubRelease   # signed with ~/tools/kweb-release/
```

CI (`.github/workflows/ci.yml`): core job, then android job (artifact `kweb-mail-debug-apk`); on a release tag only the F-Droid jobs.

A whole core test run can use up Windows' local ports and fail webpush and enterprise sign-in tests: rerun those modules alone (`cargo test -p kweb-core webpush`) before believing a failure, and do not repeat the suite within minutes.

## Conventions

- Package `ovh.kweb.mail`, minSdk 29, compile and target 36. Dependency versions are pinned on purpose (lifecycle 2.10.0: newer needs compileSdk 37). Formatting: `rustfmt.toml`; clippy is `-D warnings`.
- Material You: every colour from `MaterialTheme.colorScheme`, never a colour in a screen. Rows that belong together are one group (`ui/list/Groups.kt`: large outer corners, small inner ones, no dividers). Design page: `design/mockups-material.html`.
- Sign-in returns through the app link `ovh.kweb.mail:/oauth/callback` (`SignInReturnActivity`): a loopback socket does not work on a phone. The CLI keeps the loopback.
- Core tests run against the mock in `core/tests/support/`. Prefer a core test plus a real-server check over a UI-only check.
- A new screen counts as built only after it was opened on the emulator: two that passed every unit test crashed on opening.

## Known limits

- `http:` pictures never load (cleartext is off). A sign-in cannot be cancelled inside the core. A calendar alert pushed during a reconnect is lost.
- A sign-in made before a scope was added (files, settings, security) must be repeated to see that part.
- `dev/claude_bridge.py` (own private repository: `kweb-bridge`) and `dev/ai_stub.py` are test tools only. Do not build Stalwart with `--cfg stalwart_tests` for an Enterprise test server: the licence forbids it (PLAN.md, "Decided without asking", M7).

## How the owner wants to work

- Commit and push finished work without asking. Commit messages are short and plain: a one-line summary and a paragraph on why.
- Go on through the plan; decide open points yourself and write them in PLAN.md under "Decided without asking".
- Answers are short and plain: what changed, what was checked, what was not.
- Every release check of Stalwart, Bulwark or Bulwark Mobile has two parts: what could break the app, and what would be useful within its present scope (one person's mail, calendar, tasks, contacts, files, filters, assistant). Check the app's code first, then suggest a short ranked list to the owner; build nothing from it without their yes. Never suggest company features: booking pages, meeting polls, video meetings, rooms, team mailboxes, tenants, policies, plugins, Exchange.
- Never use the owner's real server or mailbox for destructive experiments: use the local server and the emulator. The real phone is only for what they cannot show (delivery over hours, reboot, battery).
- Never read, print or commit secrets. The release key is in `~/tools/kweb-release/`; encrypted backups of it and the F-Droid GitLab token are in the private repository `Kaan88/secrets`: touch them only when the owner asks. A file with server credentials exists outside the repository: do not open it unless the owner confirms it is truly necessary. Test logins under `~/tools/stalwart-test/etc/` are fine to use.
