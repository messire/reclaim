# ADR-0005: Update checks and channels

- **Status:** Accepted
- **Date:** 2026-12-14
- **Context documents:** PRODUCT §7, ARCHITECTURE §2 and §9, ADR-0001, ADR-0003
- **Supersedes:** "no network access at all: no update check" (ARCHITECTURE §2, before 0.4.0)

## Context

Updates were manual: the user downloaded a new installer from GitHub Releases. The owner wants two release channels, Stable and Preview, chosen in Settings, with the app offering the matching release and allowing a return from Preview to Stable without reinstalling.

## Decision

1. **Releases stay on GitHub Releases of `messire/reclaim`.** Stable is a release tagged `vX.Y.Z`; Preview is a release tagged `vX.Y.Z-preview.N`, which `release.yml` marks as *pre-release*. The tag must match the version in `Cargo.toml`. Releases are still drafts until the owner publishes them; drafts are invisible to the app.
2. **Channel rule.** Stable offers the newest published release that is not a pre-release (a `-preview` tag is never Stable, even without the mark). Preview offers the newest release of either kind, so a Stable that overtook the last preview is offered too. Versions compare by SemVer precedence (`0.4.0-preview.2 < 0.4.0-preview.10 < 0.4.0`).
3. **Rollback.** On Stable, a running preview that is newer than the newest Stable is offered *Back to Stable X.Y.Z*. This is the only case in which an older version is offered, and it needs an explicit confirmation in a dialog. The installer is installed over the current one (same AppId, same folder); it never blocks a downgrade.
4. **Network code: WinHTTP only.** HTTPS GET requests through WinHTTP, which ships with Windows and honours the system proxy. No HTTP or TLS crate is added; `deny.toml` keeps banning them. Requests go to `api.github.com` (release list) and GitHub's release download hosts (installer, `SHA256SUMS`). No identifiers are sent beyond the `Reclaim/<version>` user agent; nothing is uploaded.
5. **When it checks.** Right after the channel is switched, on *Check now*, and, while *Check for updates automatically* is on (default), once 20 s after start and then every hour while running (an automatic check is skipped while the rollback confirmation is open). A found update is shown in Settings and as a link in the status bar; nothing is installed without the user pressing the button.
6. **Install.** The installer is downloaded to `%TEMP%\Reclaim-update`, checked against the release's `SHA256SUMS` (SHA-256 by BCrypt), and started with `/SILENT /SUPPRESSMSGBOXES /NORESTART /MERGETASKS=[!]autostart /RELAUNCH=1`. Reclaim then exits; the installer closes any copy left, replaces the files, keeps *Start with Windows* as the app had it, and starts the new version (`/RELAUNCH=1`). A copy not installed by the installer (portable zip) gets *Open release page* instead.
7. **Settings.** The channel and the automatic-check switch live in `%LOCALAPPDATA%\Reclaim\update.toml`, a separate file: versions without channels neither read nor rewrite it, and it tolerates unknown and missing keys in both directions.
8. **Compatibility rule for previews.** A preview must not change the format of `settings.toml`, `storage.toml`, `history.jsonl` or `cleanup-history.jsonl` in a way the latest Stable cannot read (no `schema_version` bump, only new optional fields). A format change ships in a Stable release first.

## Consequences

- Reclaim is no longer network-free: privacy statements now say that the only network traffic is the update check, which can be turned off. Memory and disk features stay offline.
- GitHub allows 60 unauthenticated API requests per hour per address; one check is one request, and an hourly check uses one or two, so a check fails only when many machines share an address. The error says to try later.
- Silent relaunch needs an installer built from 0.4.0 or later; rolling back to an older Stable installs it but does not restart it.
- A rollback to a Stable without update channels loses the channel setting (that version ignores `update.toml`), which is the intended end state anyway.
