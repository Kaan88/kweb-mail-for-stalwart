# Rules: server administration and the updater

Binding for every change here. Short form of what was decided; why and how is in [m10-everyday.md](../history/m10-everyday.md), [m11-settings.md](../history/m11-settings.md), [m12.md](../history/m12.md). Replace what is outdated instead of adding.

## Server administration

- The admin key is bound to the server and account it was accepted for, sent nowhere else, never in an error or a log. Destructive actions are guarded in the core, not only in the UI.

## Updater

- Updater (`core/src/update.rs`): downloads only from the project's own `releases/download/` address, redirects only to GitHub's asset hosts, size and SHA-256 checked, agent `kweb-mail`, no credentials and nothing about the user. It installs only after the user's tap (`UpdateInstallActivity`, `PackageInstaller`), for this package, a higher version code and the same signing certificates, never silently. It opens only github.com pages of the project.
