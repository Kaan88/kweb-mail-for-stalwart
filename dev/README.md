# Development environment

Test servers, the emulator and releases on the Windows development PC, so the app can be tried without the owner's real mailbox or phone. Nothing here is part of the app. The earlier Linux set-up, and how a test server is made from nothing, is in [linux-setup.md](linux-setup.md); the `dev/*.sh` scripts belong to it.

What it cannot replace: the real phone. Doze, the maker's battery handling, reboot and overnight behaviour, and real notification timing are checked there only (the M2 table in [docs/history/m0-m8.md](../docs/history/m0-m8.md)).

## Known traps on this PC

- Java is in `~/tools/jdk/`; the folder's name changes with updates, so look instead of typing a version. A program started before an update can still hold the old `JAVA_HOME`.
- `windows-ci` replaces `LOCALAPPDATA` with a temporary folder: scripts it runs find the Android SDK at `$env:USERPROFILE\AppData\Local\Android\Sdk`.
- `linux-ci` refuses this repository over a false alarm in `core/src/push/run.rs` (seen 2026-12): the Linux suite runs on GitHub.
- Windows reserves the emulator's usual ports (5553 to 6052). Start it on others and connect by hand: see "The emulator".
- After switching between `-PskipNative` and a full build, Kotlin may fail with "Conflicting declarations" in the generated bindings; `gradlew clean` cures it.

## The test servers

All under `~/tools`, plain HTTP on 127.0.0.1, stopped between sessions. Start with `run.sh` in Git Bash, stop with `stop.ps1` (1.1.0: end its `stalwart.exe`). Only one server at a time can use port 18081.

| Folder | Stalwart | Port | Data |
|---|---|---|---|
| `stalwart-test/` | 1.1.0 | 18080 | the original test accounts |
| `stalwart-12/` | 1.2.4 | 18081 | `dev/notes/stalwart-1.2.md` says how it was set up |
| `stalwart-13/` | 1.3.2 (1.3.1 beside it) | 18081 | a copy of the 1.2.4 data |
| `stalwart-14/` | 1.4.0 | 18081 | a copy of the 1.3 data |

Each has the same files; the credentials are generated and not in the repository:

| Path | What |
|---|---|
| `etc/admin.txt` | `admin:<password>`, the recovery administrator, used for management with `stalwart-cli` |
| `etc/admin-account.txt` | `admin@kweb.test:<password>`, the account the set-up created |
| `etc/tester.txt` | `tester@kweb.test:<password>`, the user to sign in as |
| `etc/config.json` | the data store location, written by the first-time set-up |
| `data/`, `logs/` | the store and the log (`logs/stalwart.out` is the server's output) |

`stalwart-cli describe` lists every object and `describe <Object>` its fields; `get`, `query`, `create`, `update` work on them.

### Sample mail

```bash
python dev/seed_mail.py            # 12 mails: HTML with remote images and a script, HTML only,
                                    # inline image, attachments, a four-mail thread, no subject,
                                    # a very long subject, Turkish characters
python dev/seed_mail.py one        # one new plain mail, to watch a notification arrive
python dev/seed_mail.py bulk 200   # 200 short mails, for lists and search
```

It imports into the Inbox over JMAP with the credentials in `etc/tester.txt` (`KWEB_TEST_CREDS` overrides the path) and creates an Archive folder if there is none. SMTP is not used: the server only takes unauthenticated mail on port 25 and would run its spam checks.

### What the scouting left on the 1.1.0 server (2026-11-14)

- Extra users: `second@kweb.test` (password in `~/tools/stalwart-test/etc/second.txt`), `filesq@kweb.test` (small quotas) and `files2@kweb.test`. The tester shares mail folders, calendars, address books and a file folder with them at different levels; `dev/notes/stalwart-sharing.md` and `stalwart-files.md` list them.
- `Sharing.allowDirectoryQueries` is on (the default is off), so users can be looked up. To put it back: `stalwart-cli update Sharing --field allowDirectoryQueries=false`, then the `ReloadSettings` action (commands in the sharing note).
- The tester has a tree of test files (Docs, Photos, Shared).

## The CLI against a test server

The quickest real check of a core change: `kweb inbox`, `kweb files`, `kweb filters` and the rest run against the real local server. Build it with `cargo build -p kweb-cli`; a home folder (`KWEB_HOME`) holds one sign-in:

- `cli-home` in each server's folder: tester on that server (`KWEB_HOME=~/tools/stalwart-test/cli-home` for 1.1.0).
- `~/tools/stalwart-12/cli-home-11`: `second@kweb.test` on 1.1.0, the user the tester shares with, so `kweb shared` shows the shared area for real.

`kweb sign-in <url>` prints an address; open it in a browser on this machine and sign in as the tester (`KWEB_NO_BROWSER=1` keeps it from opening one).

## The emulator

AVD `kweb35`: Pixel 6, Android 15 (API 35), Google APIs image, x86_64. It has Chrome, which the app opens for sign-in. `adb` and `emulator` are in the SDK folder, not on the PATH.

1. `emulator.exe -avd kweb35 -no-window -no-audio -no-boot-anim -no-snapshot-save -ports 6100,6101`
2. Keep `adb nodaemon server` running in the background (started by single commands, adb's server ended between them and the connection was lost), then `adb connect 127.0.0.1:6101`. Use `-s 127.0.0.1:6101`, always when the owner's phone is attached too (Wi-Fi debugging, when they pair it).
3. `adb reverse tcp:18080 tcp:18080` (and `tcp:18081`). The core accepts plain `http` only for 127.0.0.1, `localhost` and `::1`, so `10.0.2.2` does not work.

The app installed there is 0.3.9 signed with this PC's debug key, with an account on 18080 and one on 18081. A release APK does not install over it (`INSTALL_FAILED_UPDATE_INCOMPATIBLE`): sign a copy with `~/.android/debug.keystore`, which keeps the sign-ins. The stored admin key is dead, so Server administration needs a new one.

Sign in as `tester@kweb.test`; the password is in `etc/tester.txt` of the server. The Allow page then returns to the app through `ovh.kweb.mail:/oauth/callback`, as on the phone. Log: `adb logcat -s KwebMail:V`.

## Driving the app on the emulator

`adb shell input` works for taps and text; the screen is 1080x2400. Screenshots: `adb exec-out screencap -p > shot.png`, then look at the PNG. Notes from doing the sign-in by hand:

- The keyboard changes the layout, so a tap computed before it opened can land in the wrong field. In the Stalwart login page use `Tab` (`adb shell input keyevent 61`) to go from the username to the password and `Enter` (`keyevent 66`) to submit; clear a field with `adb shell input keycombination 113 29` then `keyevent 67`.
- Chrome shows a first-run page once ("Use without an account"); the notification permission dialog appears after the first sign-in (`adb shell pm grant ovh.kweb.mail android.permission.POST_NOTIFICATIONS` avoids it, but `pm clear` revokes it again).
- List what the app has on screen: `adb shell dumpsys notification --noredact | grep -E "pkg=ovh.kweb.mail|android.title=|android.text="`. Ids: 1 summary, 2 the "Connected" service entry, 1000 and up the mails. Open the shade with `adb shell cmd statusbar expand-notifications`; a swipe is `adb shell input swipe 300 804 1050 804 200` on the first notification.
- `python dev/mail_ops.py read|unread|archive|delete|list` acts on the newest Inbox mail as another client would; `python dev/seed_mail.py one` delivers a new mail.
- To cut the app off from the server for a while: `adb reverse --remove tcp:18080`, and `adb reverse tcp:18080 tcp:18080` to restore it.
- `adb shell uiautomator dump /sdcard/u.xml` followed by `adb shell cat /sdcard/u.xml` gives the texts on screen with their positions, which beats guessing tap coordinates from a screenshot.

## Known differences from the real phone

- No battery optimisation, no maker's task killer: the foreground service is never killed by the system, so it proves the logic, not the delivery.
- The emulator's clock and time zone are UTC unless set: `adb shell service call alarm 3 s16 Europe/Istanbul` changes the zone.
- The server is plain HTTP here; the real one is HTTPS, so the TLS path (rustls with the platform verifier) is only exercised on the phone.

## Release

- The signing key is outside the repository: `~/tools/kweb-release/kweb-release.jks` (alias `kweb`), with its passwords in `~/tools/kweb-release/keystore.properties` (`storeFile`, `storePassword`, `keyAlias`, `keyPassword`). **Back both up somewhere safe.** The owner keeps an encrypted backup of both, and of the GitLab token for the F-Droid merge requests, in the private GitHub repository `Kaan88/secrets` (bundle `kweb-mail-release-signing.tar.gz.enc`, the folder `kweb-release/`, OpenSSL AES-256-CBC with PBKDF2; its README says how to open and renew it, the key to it is never in a repository); when one of them changes, the backup has to be renewed. Losing the key means a new app identity: nobody could update, they would have to uninstall.
- Gradle reads the properties file from `KWEB_KEYSTORE_PROPERTIES` if set, else from the path above. If the file is missing the release APK is unsigned and Gradle prints one line saying so.
- Version: `appVersionCode` and `appVersionName` at the top of `android/app/build.gradle.kts`. The code goes up by one per release (a new code makes the app register for push again after an update). Add an entry to `CHANGELOG.md` and `fastlane/metadata/android/en-US/changelogs/<versionCode>.txt`. `dev/fdroid/README.md`, "Each release", lists what F-Droid needs beside this.
- Build: `cd android && ./gradlew.bat assembleRelease` (shrinking on, arm64-v8a and x86_64 only); output `android/app/build/outputs/apk/github/release/` (and the F-Droid variant without the updater in `apk/fdroid/release/`, see `dev/fdroid/README.md`). Tag `vX.Y.Z` (pushing the tag starts CI's F-Droid jobs) and make a draft GitHub release with the signed APK of the `github` flavor only. The F-Droid APK goes to a pre-release of its own (`dev/fdroid/README.md`), never to this release. It is the unsigned APK from CI's `reproducible` job, signed here without changing its content: `apksigner sign --ks <keystore> --ks-key-alias kweb --ks-pass env:KS_PASS --key-pass env:KEY_PASS --alignment-preserved true --v4-signing-enabled false kweb-mail-fdroid-X.Y.Z.apk` (without `--alignment-preserved true` the signer moves the libraries and F-Droid's comparison fails).
- CI: the android job builds `assembleRelease` and uploads `kweb-mail-release-apk`. CI signs it with two repository secrets (the owner added them on 2026-11-23; the signed APKs of the run for 0.3.9 carry the release certificate): `KWEB_KEYSTORE_BASE64` (`base64 -w0 kweb-release.jks`) and `KWEB_KEYSTORE_PROPERTIES` (the contents of the properties file, with `storeFile` ignored: CI rewrites it to the decoded keystore). Without them the artifact is unsigned.
