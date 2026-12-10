# Stalwart 1.2.4: what was checked against a real server

Probed 2026-12-10 on a second local test server, Stalwart 1.2.4 for Windows, beside the 1.1.0 one, with raw JMAP (basic auth) and the CLI. Everything below was seen on that server unless it says otherwise. The release notes quoted are those of `stalwartlabs/stalwart` v1.2.0 to v1.2.4.

## The second test server

- `~/tools/stalwart-12/`: `bin/stalwart.exe` (1.2.4, the release zip `stalwart-x86_64-pc-windows-msvc.zip`, SHA-256 checked against the release's `.sha256`), `etc/config.json`, `data/`, `logs/`, `run.sh` (port 18081, plain HTTP, 127.0.0.1) and `stop.ps1` (stops only this server, by path). Set up as `dev/stalwart-setup.sh` does, with port 18081: bootstrap, recovery mode, an `http` listener on 127.0.0.1:18081, the users `tester` and `second` (credentials in `etc/tester.txt`, `etc/second.txt`, `etc/admin.txt`, `etc/admin-account.txt`, generated, not in the repository), then an `smtp` listener on 127.0.0.1:18025 (it asks for authentication and offers none without TLS, so test mail goes in through JMAP submission from `second`).
- The 1.1.0 server in `~/tools/stalwart-test/` (port 18080) is untouched; both run side by side.
- CLI homes: `~/tools/stalwart-12/cli-home` (tester on 1.2.4), `~/tools/stalwart-12/cli-home-11` (second on 1.1.0). The CLI can now be signed in without a browser: `KWEB_NO_BROWSER=1 kweb sign-in <url>` only prints the address; a script then logs in through Stalwart's `POST /api/auth` (`authCode`, then `authConsent` if asked) and opens the `location` it gets, which is the CLI's loopback (as `dev/notes/stalwart-admin-access.md` describes for the app link).

## The away message and "managed"

- A new account has no Sieve script at all. The first `VacationResponse/set` with `isEnabled: true` makes the script `managed` and activates it. Its text: `require [...]; set "d" "$"; set "rule" "1 vacation 1"; if not spamtest ... { vacation :mime :subject "..." "<MIME>"; }`. Switched off, the body is wrapped in `if false { ... }` and the script stays.
- Activating another script that does not include `managed`: `managed` goes inactive and `VacationResponse/get` reads `isEnabled: false` (as 1.1 did with `vacation`). Switching the away message on again activates `managed` over it.
- A filters script with `include :personal :optional "managed";` that runs: `VacationResponse/set` (on, a new text, off) leaves it running and `managed` inactive, and `VacationResponse/get` reads the real switch (unlike 1.1, where an included `vacation` read as off).
- No script active and the away message on, then off: `managed` is deactivated.
- `SieveScript/set` on `managed`: update gives `forbidden` "The 'managed' script cannot be modified, use VacationResponse/set or x:MailRule/set instead."; create with the name `managed` or `MANAGED` gives `forbidden` "The 'managed' name is reserved, please use a different name."; **destroy works** (the away message's script is gone until the next `VacationResponse/set`). The app never destroys it.
- `vacation` is an ordinary name on 1.2: a script of that name can be made, and it is not the away message any more. Bulwark (and the app) still never write a script of that name. A script of that name made by hand runs like any other and `VacationResponse/get` reads off while it runs (checked 2026-12-10). The app counts a `vacation` script next to `managed` as the away message's leftover only when its text is exactly what 1.1 wrote (below); any other is left running when the away message goes off.
- What Stalwart up to 1.1 writes for the away message (`crates/jmap/src/vacation/set.rs`, `build_script`, unchanged from 0.5 to 1.1.1; the same bytes on the local 1.1.0 server, 2026-12-10), CRLF line ends:

  ```
  require ["vacation", "relational", "date"];

  if currentdate :value "ge" "iso8601" "2026-12-01T00:00:00Z" {   <- only with a start date
  if currentdate :value "le" "iso8601" "2027-01-02T00:00:00Z" {   <- only with an end date
  vacation :mime :subject "<subject, \ and \" escaped, no line breaks>" "<MIME body, \ and \" escaped>";
  }                                                                  <- one per date
  ```

  Without a subject `:subject "…" ` is left out; without text the body is "I am away.", an HTML-only message gets a text part made from it (`multipart/alternative`). The script is kept (inactive) when the away message is off.

## Filters through the app's CLI

With rules "No zebra" (body does not contain `zebra`, label `nozebra`), "Zebra start" (body starts with `zebra`, label `zebrastart`) and "Delivered" (delivered to `tester@kweb.test`, star), mail sent from `second`:

| Mail | Keywords |
|---|---|
| "hello there, nothing striped" | `$label:nozebra`, `$flagged` |
| "zebra crossing ahead" | `$label:zebrastart`, `$flagged` |
| "I saw a zebra today" | `$flagged` |

`kweb away on`: the filters stay the running script and include `managed`; a mail is filtered and `second` receives "Auto: …". `kweb away off`: the include of `managed` stays, the filters run, no reply. A script whose include names `vacation` (as written on 1.1) is rewritten to include `managed` when the away message is switched on. On 1.1.0 the same CLI adds `include … "vacation"` with the away message on (filtered and answered) and drops it when off.

## The other checks

- `Mailbox/get` without `properties` now returns `shareWith` (1.2.2), `null` for a mailbox that is not shared (1.1 gave `{}` when asked); a shared one gives every right, now with `maySetMetadata`. `core/src/jmap/sharing.rs` asks for it by name and reads null as no shares: unchanged.
- Uploads to another account: `{"status":403,"title":"Forbidden","detail":"Files can only be uploaded to your own account. Upload to your account and use the returned blobId in the shared account."}` for an account in the session (a folder shared with the user), 404 "Account Not Found" with the same detail for one that is not; 1.1.0 gave 400 "Invalid Parameters" for both. A blob uploaded to the own account works in `FileNode/set` of the shared account (checked). The app uploads only to the own account (`jmap/files.rs` `upload_file(&own, ...)`, `send.rs upload`).
- Refresh tokens (1.2.2): "A superseded OAuth refresh token is accepted as a retry of a lost refresh response only within 60 seconds of the rotation; presented later, it is treated as reuse and the grant is revoked." The core rotates under one lock per account and stores the new token at once, and there is one core per account (no second process). Changed: a refresh that fails without the server's word is asked again after 1 s and 3 s while under 25 s from the first try (`core/src/auth/tokens.rs`), so a lost answer is retried inside the window instead of at the next sync. Not tried against the server's timing.
- `archiveDeletedItemsFor` is `archiveDeletedEmailsFor` from 1.2.3; `x:DataRetention/get` silently leaves out a property it does not know (both servers), so the app asks for both names and reads either. Alerts: `emailAlert` is `channel` from 1.2.4, `{"@type": "Disabled" | "Email" | "Sms" | "Telegram" | "Matrix" | "Webhook" | "Ntfy" | "Gotify" | "PagerDuty" | "WhatsApp" | "Slack", ...}` with Email holding the old fields (`crates/registry/src/schema/structs.rs` at v1.2.4; the local servers have no licence and no alert). Both names are read.
- Sieve extensions on 1.2.4 add nothing the generator needs; `maxSizeScript` is 524288.
