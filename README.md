<p align="center"><img src="branding/ward/png/ward-128.png" width="96" alt=""></p>

<h1 align="center">kweb mail for Stalwart</h1>

<p align="center">A native Android client for <b>Stalwart</b>: mail, calendar, contacts and files in one app.<br>
Simple to use, with everything there when you need it.</p>

<p align="center"><a href="https://github.com/Kaan88/kweb-mail-for-stalwart/releases/latest"><b>Download the latest release</b></a></p>

<p align="center">
<img src="fastlane/metadata/android/en-US/images/phoneScreenshots/1.png" width="200" alt="Mail list">
<img src="fastlane/metadata/android/en-US/images/phoneScreenshots/2.png" width="200" alt="A conversation">
<img src="fastlane/metadata/android/en-US/images/phoneScreenshots/3.png" width="200" alt="Folders and labels">
<img src="fastlane/metadata/android/en-US/images/phoneScreenshots/4.png" width="200" alt="Search with highlights">
<img src="fastlane/metadata/android/en-US/images/phoneScreenshots/5.png" width="200" alt="Writing a mail">
</p>
<p align="center">
<img src="fastlane/metadata/android/en-US/images/phoneScreenshots/6.png" width="200" alt="Calendar agenda">
<img src="fastlane/metadata/android/en-US/images/phoneScreenshots/7.png" width="200" alt="Home">
<img src="fastlane/metadata/android/en-US/images/phoneScreenshots/8.png" width="200" alt="Files">
<img src="fastlane/metadata/android/en-US/images/phoneScreenshots/9.png" width="200" alt="Assistant chat">
<img src="fastlane/metadata/android/en-US/images/phoneScreenshots/10.png" width="200" alt="Settings">
</p>
<p align="center">
<img src="fastlane/metadata/android/en-US/images/phoneScreenshots/11.png" width="200" alt="Server administration">
<img src="fastlane/metadata/android/en-US/images/phoneScreenshots/12.png" width="200" alt="Mail list, dark">
<img src="fastlane/metadata/android/en-US/images/phoneScreenshots/13.png" width="200" alt="Home, dark">
<img src="fastlane/metadata/android/en-US/images/phoneScreenshots/14.png" width="200" alt="Calendar, dark">
</p>

<p align="center"><sub>Screenshots use made-up test data on a local server.</sub></p>

---

Made for Stalwart 1.1 and later. It speaks JMAP only: no IMAP, POP3 or SMTP. Android 10 or later.

## Why a Stalwart-first client

Stalwart is built around JMAP, and this app speaks nothing else. That is what sets it apart from a general mail app:

- **One connection, one sign-in.** Mail, calendar, contacts, files, filters and the away message all come over the same JMAP connection and the same sign-in, with no extra accounts to set up for each part.
- **Notifications that follow the server.** A new mail shows within seconds, and the notification is gone within seconds when you read, archive or delete the mail anywhere else.
- **Stalwart's own features, in the app.** Files (JMAP FileNode); sharing of mail folders, calendars and address books; mail filters as Sieve, in the same format as Bulwark webmail; masked addresses; account security (password, two-step codes, app passwords, API keys, passkeys); server administration with an API key (accounts, mail queue, logs and more); and the Enterprise areas on a licensed server.
- **Google push straight from the server.** An option per account, with no relay and no Firebase of ours in between.

## What it does

**Mail**
- Conversations, folders and labels, search with highlights, star, move, swipes you choose.
- Send with Undo, send later, drafts, reply and forward, attachments, signatures and several senders.
- Unsubscribe, report spam, block a sender, a check of who really sent a mail.
- Pictures off until you allow them, per mail or per sender.
- Signed and encrypted mail with OpenPGP and S/MIME (off until you turn it on).

**Notifications that stay true**
- New mail shows within seconds and disappears when you read, archive or delete it anywhere else.
- Through a permanent connection, or through Google push with no relay in between.
- Per account, per folder and per receiving address, with its own sound.

**Calendar, tasks, contacts, files**
- Agenda with repeating events, invitations and tasks; your calendars can also appear in the phone's own calendar.
- Contacts and the away message.
- Your files on the server, folders shared with you, and public links on servers that offer them.
- Shared mail folders, calendars and address books from other users.

**Organised for you**
- Mail filters with a visual editor (the same format as Bulwark webmail) and a raw editor.
- An optional Home tab that points out overlapping events, open invitations, overdue tasks and dates in mail, without any AI.

**An assistant, if you want one**
- Bring your own AI service: any that speaks the OpenAI protocol (OpenAI, OpenRouter, Gemini, Mistral, DeepSeek, Groq, or a model on your own machine), several side by side. Off by default.
- Summaries, reply ideas, to-dos and dates, a chat that can look things up in your mail, and Summarize mail with AI.
- Nothing is sent without your agreement to that service and model, and no change is made without your tap unless you switch that on for one chat.

**Also**
- Several accounts, themes and colours.
- Server administration, if you are the administrator and bring an API key: accounts, mail queue, logs, blocked addresses and more. Masked addresses and account security for every user. Enterprise features on a licensed server.
- Updates: a weekly check against this page, a download on Wi-Fi, and Android's own prompt to install. You see what changed first.

## Privacy

No tracking, no analytics, no servers of ours. The app talks to your Stalwart server, to GitHub for the update check (which sends nothing about you) and, only if you set one up, to your AI service. Keys and passwords live in Android's keystore.

## Building

```
cargo test --workspace                                  # core and cli
cd android && ./gradlew assembleDebug                   # needs the Android NDK and cargo-ndk
cd android && ./gradlew assembleDebug -PskipNative      # Kotlin side only
```

A Rust core (`core/`) does all the work: sign-in, sync, push, notifications, sending, calendar, filters, encryption. The Kotlin and Compose app (`android/`) shows it and never talks to the server itself. `cli/` drives the core from a desktop.

- [PLAN.md](PLAN.md): decisions, architecture and what is open. [docs/history/](docs/history/) has how each part was built, [docs/rules/](docs/rules/) the rules the code keeps.
- [CHANGELOG.md](CHANGELOG.md): what changed in each release.
- [dev/README.md](dev/README.md): the local test server, the emulator and releases.

## Credits

The filter format follows [Bulwark webmail](https://github.com/bulwarkmail/webmail) and the device calendar design follows Bulwark Mobile; no code was copied. The full list of libraries and licences is in the app under Settings > About.

This is an independent project. It is not made, endorsed or supported by Stalwart Labs or the Bulwark project.

Licensed under the [MIT licence](LICENSE).
