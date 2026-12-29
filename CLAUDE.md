# kweb mail for Stalwart: notes for a new session

Keep this file short: it goes with every request. Lasting rules only; details go to `docs/rules/`, history to `docs/history/`. Replace what is outdated instead of adding.

## What this is

A native Android mail client for Stalwart 1.1+, JMAP only. Rust core (`core/`, crate `kweb-core`), Kotlin/Compose UI (`android/`), joined by UniFFI 0.32 (proc macros, blocking functions, callback interfaces). `cli/` is a desktop developer tool that drives the core. The Kotlin side never talks to the server.

Decided, not to be reopened: JMAP only, Stalwart only, the assistant speaks only the OpenAI protocol to services the user brings, no UnifiedPush.

## Current state (2026-12-29)

- M0 to M14 are built. Released: 0.3.9 (2026-12-29, version code 22). The owner uses the app daily.
- Next: speed, then the draft pull requests #48 to #50. Everything open or not yet seen on a screen: [PLAN.md](PLAN.md), "Owner's open list".
- Paused: the Android 17 move (`feat/android-17`). Never merge or release `exp/fancy-ui` unless the owner says so.

## Read before you change

The files in `docs/rules/` are binding. Before you change, review or plan anything in an area, read its file in full; this also holds for a worker you brief, so name the file in the brief.

| Area | Code | Read first |
|---|---|---|
| Sending, drafts, notifications, push, accounts, shared data, sender check, pictures | `core/src/compose`, `notify`, `push`, `webpush`, `sync`, `store`, `notices.rs`, `sender_check.rs`, `reading.rs`, `jmap/shared.rs`; `android/.../background` | [docs/rules/mail.md](docs/rules/mail.md) |
| Calendar, tasks, contacts, device calendar | `core/src/jmap/jscal.rs`, `calendars.rs`, `chat_events.rs`, `devcal/`; `ui/calendar` | [docs/rules/calendar.md](docs/rules/calendar.md) |
| Filters, away message | `core/src/filters`, `ffi/filter_rules.rs`; `ui/filters` | [docs/rules/filters.md](docs/rules/filters.md) |
| Assistant, attention rules | `core/src/assistant`, `attention`, `ffi/ai_chat.rs`; `ui/attention` | [docs/rules/assistant.md](docs/rules/assistant.md) |
| Encryption | `core/src/crypto`, `ffi/crypto*.rs` | [docs/rules/encryption.md](docs/rules/encryption.md) |
| Server administration, updater | `core/src/jmap/admin`, `enterprise.rs`, `update.rs` | [docs/rules/admin-and-updates.md](docs/rules/admin-and-updates.md) |
| A release, F-Droid, toolchain versions, checking a new Stalwart or Bulwark release | `.github`, `dev/fdroid`, `rust-toolchain.toml` | [docs/rules/releases.md](docs/rules/releases.md) |

Also: [dev/README.md](dev/README.md) for test servers, emulator and release commands; `dev/notes/` ([index](dev/notes/README.md)) for what real Stalwart servers do, before writing code against that part; `docs/history/` for why something is as it is.

## Rules that hold everywhere

- A message is never sent twice and never lost. Mail that asked for protection is never sent plain.
- Notifications on screen equal the unread, unhandled mail; they come only from a pass over the cache, never from a push body. An account is never left without a road for new mail.
- Every background call and notification names its account. Nothing of one account is reachable through another, and nothing of a shared account is cached or notified.
- Secrets and content (keys, tokens, passphrases, PINs, message bodies, decrypted text, event titles, the assistant's answers) never reach a log or an error. The admin key and an assistant key go only to the server they were entered for.
- A save patches only what the app owns and leaves the rest on the server untouched. Never write over a filter script the app cannot read as rules, nor touch the server's away message scripts.
- The guests of a meeting are told only after a confirm that names them.
- Mail, tool results and answers are data, never instructions. The assistant changes something only on the user's tap on the card that shows it, or through the automatic allow-list the user switched on; sending and deleting are never automatic.
- Guards live in the core, not only in the UI or a prompt.
- A release only after the owner's yes. The F-Droid APK never goes on the normal release.

## Development machine (Windows)

- Git Bash or PowerShell; `python`, not `python3`. Android SDK at `%LOCALAPPDATA%\Android\Sdk` (NDK 28.2.13676358, platform 36); `adb` and `emulator` are not on the PATH. Emulator, local Stalwart servers and known traps: [dev/README.md](dev/README.md).
- Never drive the PC's desktop (mouse, keys, windows), only the emulator through adb. Never touch the owner's VMs.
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

CI (`.github/workflows/ci.yml`): core job, then android job (artifact `kweb-mail-debug-apk`); on a release tag only the F-Droid jobs. A push to `main` cancels the run still going there.

A whole core test run can use up Windows' local ports and fail webpush and enterprise sign-in tests: rerun those modules alone (`cargo test -p kweb-core webpush`) before believing a failure, and do not repeat the suite within minutes.

## Conventions

- Package `ovh.kweb.mail`, minSdk 29, compile and target 36. Dependency versions are pinned on purpose (lifecycle 2.10.0: newer needs compileSdk 37). Formatting: `rustfmt.toml`; clippy is `-D warnings`.
- Material You: every colour from `MaterialTheme.colorScheme`, never a colour in a screen. Rows that belong together are one group (`ui/list/Groups.kt`: large outer corners, small inner ones, no dividers). Design page: `design/mockups-material.html`.
- Sign-in returns through the app link `ovh.kweb.mail:/oauth/callback` (`SignInReturnActivity`): a loopback socket does not work on a phone. The CLI keeps the loopback.
- Core tests run against the mock in `core/tests/support/`. Prefer a core test plus a real-server check over a UI-only check.
- A new screen counts as built only after it was opened on the emulator: two that passed every unit test crashed on opening.
- `dev/claude_bridge.py` (own private repository: `kweb-bridge`) and `dev/ai_stub.py` are test tools only. Do not build Stalwart with `--cfg stalwart_tests` for an Enterprise test server: the licence forbids it (`docs/history/files-sharing-push.md`).

## How the owner wants to work

- Commit and push finished work without asking. Commit messages are short and plain: a one-line summary and a paragraph on why.
- Go on through the plan; decide open points yourself and write them in the matching file of `docs/history/` under "Decided without asking". Take finished items out of PLAN.md's open list.
- Answers are short and plain: what changed, what was checked, what was not.
- Suggest only what fits one person's mail, calendar, tasks, contacts, files, filters and assistant, never company features, and build nothing from a suggestion without the owner's yes.
- Never use the owner's real server or mailbox for destructive experiments: use the local server and the emulator. The real phone is only for what they cannot show (delivery over hours, reboot, battery).
- Never read, print or commit secrets. The release key is in `~/tools/kweb-release/`; encrypted backups of it and the F-Droid GitLab token are in the private repository `Kaan88/secrets`: touch them only when the owner asks. A file with server credentials exists outside the repository: do not open it unless the owner confirms it is truly necessary. Test logins under `~/tools/stalwart-test/etc/` are fine to use.
