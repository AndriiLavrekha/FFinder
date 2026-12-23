# Update notice design

Approved 2026-12-23. Decision record: [ADR 0007](../../adr/0007-update-notice-and-release-signing.md). This covers the notice only, not installing updates.

## Behavior

1. A release build asks once: "Check GitHub for new versions?" with **Yes, check daily** and **No thanks**. It asks after the search privacy notice is accepted. No request is made before an answer.
2. When a newer version exists, the window shows it with **View release**, **Skip this version** and **Later**. **Later** hides it until the next daily check. **Skip this version** hides that version until **Check now** is used.
3. Settings has a checkbox, **Check now** and the result of the last check.
4. A build without a release version never checks and says so in Settings.

## Parts

- `crates/ffinder-gui/src/updates.rs` owns the setting, the check and the interface.
- `%LOCALAPPDATA%\FFinder\updates.txt` stores the choice, last attempt, skipped version and available version. It is separate from the profile because older versions reject unknown profile fields, and because loading someone else's profile must not turn on network access.
- Each change reads the file again first, so turning checks off in one window also stops another window.
- A missing or damaged file means no permission. If an attempt cannot be recorded, the request is not made.
- `scripts/package-release.ps1` passes `FFINDER_VERSION` to the build and rejects an executable built for another version.

## Tests

A local server stands in for GitHub. Tests cover no request before consent, one request a day, skip, later, opt-out from another window, foreign redirects, damaged files and accessible button names.
