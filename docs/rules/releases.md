# Rules: releases, F-Droid, upstream checks

Binding for every change here. Short form of what was decided; why and how is in [releases-and-reviews.md](../history/releases-and-reviews.md), [filters-and-upstream.md](../history/filters-and-upstream.md). Replace what is outdated instead of adding.

## Releases and F-Droid

The steps are in [dev/README.md](../../dev/README.md), "Release", and [dev/fdroid/README.md](../../dev/fdroid/README.md), "Each release".

- A release only after the owner's yes. Version code up by one each time, with a `CHANGELOG.md` entry. Do not rename `appVersionCode` and `appVersionName`: F-Droid reads them.
- Flavors: `github` (with updater), `fdroid` (without), one signature. The F-Droid APK is CI's Linux build (`reproducible` job) signed on this PC, attached only to the pre-release `vX.Y.Z-fdroid`, never to the normal release: old updaters take the first `.apk`.
- Rust, NDK and cargo-ndk are pinned and raised together (`rust-toolchain.toml`, `ndkVersion`, CI, the recipe). The Kotlin half of rustls-platform-verifier is a copy (`android/third_party/`); the build stops when the crate moves on.

## Checking a new Stalwart or Bulwark release

- Every release check of Stalwart, Bulwark or Bulwark Mobile has two parts: what could break the app, and what would be useful within its present scope (one person's mail, calendar, tasks, contacts, files, filters, assistant). Check the app's code first, then suggest a short ranked list to the owner; build nothing from it without their yes. Never suggest company features: booking pages, meeting polls, video meetings, rooms, team mailboxes, tenants, policies, plugins, Exchange.
- `.github/workflows/upstream-releases.yml` opens an issue per release. Write what was found in `docs/history/filters-and-upstream.md` (and `dev/notes/` where probed), put what is left to do in PLAN.md's open list, raise `checked_up_to` in `.github/upstream-releases.json`, then close the issue.
