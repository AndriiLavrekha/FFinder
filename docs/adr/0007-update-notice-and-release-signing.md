# ADR 0007: Update Notice And Release Signing

Status: accepted, 2026-12-23. Updated the same day to include installing updates, and on 2027-01-01 to check at each start instead of only once a day.

## Context

FFinder made no network requests before this decision. Users asked to learn about new GitHub releases and, later, to install them automatically. Release files and their checksums share one GitHub account, so a checksum cannot protect users if that account is taken over.

## Decision

### Update notice

- The GUI may ask GitHub for the latest release version only after the user agrees. The setting is off until then and can be changed in Settings. **Check now** is a single request made on demand.
- Automatic checks run at each start of FFinder and then once a day while it is running, also in the tray. If the check at the start fails, it is repeated up to four times, a minute apart, because the network is often not ready right after Windows starts. After that, failed attempts count as the check of the day.
- A Windows notification announces each new version once, as soon as Windows accepts notifications. It is not shown while the user is in the FFinder window, or while automatic installation handles the version. Selecting it opens the window.
- The request is one HTTPS `HEAD` to `https://github.com/AndriiLavrekha/FFinder/releases/latest`. FFinder reads the version from the redirect and does not follow it. It sends no version, identifier, path or query. GitHub still sees the IP address and the time.
- FFinder runs `curl.exe` from the Windows system directory with a fixed argument list. This keeps TLS and certificate checks in a component that Windows updates, and adds no HTTP library or unsafe code.
- The redirect must stay in this repository and end in a valid semantic version. **View release** opens a fixed address, never one received from the network.
- The background service makes no network requests.

### Release signing

- Updates that FFinder installs itself must be signed with a project-owned Ed25519 key in minisign format. The public key is built into the app.
- The signature covers the installer and a trusted comment that names the version and platform. FFinder refuses a missing or invalid signature, a comment for another version, and any version that is not newer.
- The private key stays offline with the publisher. It must never enter this repository, GitHub Actions secrets, command arguments or release files.
- Installing automatically needs its own opt-in, separate from the notice.
- Only the copy installed by the MSI can update itself. Portable copies link to the release page.
- The tray copies the program to `%LOCALAPPDATA%\FFinder\updates` and exits. The copy checks the signature again, keeps the installer file locked against changes, stops the background service, runs Windows Installer without elevation and restarts FFinder.
- An automatic update installs after the window closes, and is tried once per version. Windows Installer restores the previous version if installation fails.
- Windows code signing remains a separate requirement for public distribution.

## Consequences

- The notice works only when the repository and its releases are public. Before that GitHub answers 404.
- GitHub's latest release excludes drafts and prereleases, so those are never announced.
- Losing the private key means users must install one release by hand to receive a new public key.
- A program running under the same Windows account can already change per-user files, so this does not protect against malware on the computer.
