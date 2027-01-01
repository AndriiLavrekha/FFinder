# FFinder Security Model

This page explains what FFinder protects, and what it does not. It describes FFinder 0.8.6, an early preview for personal use on a trusted PC. It is not built for company-wide deployment.

**In short**

- FFinder works under your Windows account and keeps everything on your PC.
- Any program under your account can ask FFinder for indexed names and paths.
- The index, settings, tags and histories are not encrypted.
- File contents are read only when you ask, or by an AI client that you allowed.
- FFinder contacts the internet only for update checks and updates that you allow.

## Local metadata visibility

Run the portable tray and clients as a standard Windows user. Any process under that account can search indexed metadata or manage roots. File permissions are not rechecked per result. Names can remain visible after permissions change until a scan replaces the data. Avoid elevation and do not add sensitive locations unless this scope is acceptable.

## IPC

Default clients use `ffinder-user-<Windows user SID>`. Windows restricts the local pipe to that SID and rejects remote clients. The client checks the pipe owner before sending requests. The server verifies the operating-system identity of the caller independently of the message. Watcher events originate inside the service. Shutdown requires the owner's SID.

This policy does not isolate applications within an account or protect against privileged administrators. The pipe check authenticates account ownership, not the executable. Settings inherit filesystem permissions under the user profile. Protect exported files and any explicit configuration paths separately.

Older machine services are outside this policy. No shared configuration is migrated or removed automatically.

## Updates and distribution

The program and the installer have no Windows code-signing certificate, so Windows may warn about them. Every release has SHA-256 checksums. The MSI also has a detached signature made with the project's offline update key. FFinder checks that signature before it installs an update, and [you can check it too](21_user_guide.md#verify-a-download). The ZIP has checksums only, which do not prove who published it.

The PowerShell install script compares the installer with the checksum in the same release. It does not check the signature.

FFinder has no telemetry and no remote API.

### Update notice

FFinder makes no network request unless the user turns on update checks or selects **Check now**. A check is one HTTPS request to the project's GitHub releases page, made automatically at each start of FFinder and once a day while it runs. A failed check at the start is repeated up to four times, a minute apart. The request contains no file names, searches, version or identifiers. GitHub can see the IP address. Nothing is downloaded unless the user chooses to install, or turns on automatic installation separately. Updates must carry a valid signature from the project's offline key for that exact version. The choice is stored in `%LOCALAPPDATA%\FFinder\updates.txt`. See [ADR 0007](https://github.com/AndriiLavrekha/FFinder/blob/main/docs/adr/0007-update-notice-and-release-signing.md).

## Settings file and opened files

The settings file `%LOCALAPPDATA%\FFinder\profile.ffprofile` holds preferences, saved searches, pins and bookmarks. The window does not record searches. The `profile record-search` command does, but only in a file that you name.

The GUI uses an absolute local application-data directory for automatic profile storage. Relative default profile locations are rejected on Windows. CLI profile commands and custom GUI profile operations use the selected path. Keep profile files in a private location.

Since 0.6.0, the profile also holds the paths of the last 200 files that the user opened with FFinder, so that they come first in later searches. The window sends them with a search to the service of the same account, which does not store them. **Settings → Opened files** turns this off and clears the list. The file is not encrypted.

## File tools

File tools run in the window under the user's account, never in the background service. They read or change files only after an explicit action, refuse to overwrite and recheck each file's identity before a change. Collections, tags and recovery records are in `%LOCALAPPDATA%\FFinder\Tools`. They contain full paths and are not encrypted.

Documents, pictures, archives and shortcuts are parsed in a separate `extract-worker` process with low integrity, one process, a memory limit and a deadline. It cannot write to the user's normal files. It is not isolated from the network and can read what the account can read. See [ADR 0015](https://github.com/AndriiLavrekha/FFinder/blob/main/docs/adr/0015-isolated-extraction-and-local-search.md).

## AI clients and the local API

`ffinder mcp` is a read-only server over standard input and output. It opens no port, starts only when a client runs it and does not start the background service. Without options, the client can search every indexed name and path. `--root` limits it to chosen folders. File contents, archive listings and tags each need a separate switch. FFinder's own data folders are always excluded.

FFinder does not control what the client does with the results. A client that uses an online model can send names, paths and text to its provider. Grant the smallest folder that works. See [ADR 0018](https://github.com/AndriiLavrekha/FFinder/blob/main/docs/adr/0018-read-only-api-and-mcp-server.md).

## Persistent search data

The default cache is enabled only for the conventional local Windows profile location verified through the Known Folder API and a check for redirected directories. Other configuration locations must opt in. Settings discloses the actual directory. The cache inherits filesystem access protection. Opting in under a shared directory can grant other accounts access to snapshots. Check inherited permissions first. It is not encrypted by FFinder. Anyone able to read it can learn indexed names and paths. Drives where FFinder could not read every folder are saved too, with the names it could read. No file contents, queries, bookmarks or search history are stored in the snapshots.

The snapshot checksum detects accidental damage. It does not authenticate the writer. Restored rows are used without a full scan if the change journal covers the time since they were saved. Someone who can write to the cache directory could therefore show wrong names until the next full scan, at most about a day later. That person already has the rights of the account. Without a journal, a background scan replaces the restored rows. Disabling caching requests deletion of managed snapshots and keeps the disabled policy outside the cache directory. Clearing is ordinary filesystem deletion, with no promise of secure erasure or backup removal.

A blocked deletion can leave metadata on disk. A recorded clear or disable prevents restoration during cleanup. Individual invalidation markers prevent restoration of superseded snapshots. If Windows refuses both recording and deletion, an older snapshot may survive. Retry failed operations.

## Diagnostics

Diagnostics reports and support bundles include the configured paths and the ID of the Windows account. FFinder creates them only when you ask. Check them before you share them.

## Explorer

The GUI passes absolute filesystem paths as arguments to the Windows Explorer executable in the Windows system root. It does not construct command strings. The optional **Search with FFinder** entry in the folder menu starts `ffinder.exe` with the folder as an argument. It is a per-user registry entry, and FFinder loads no code into Explorer. See [ADR 0004](https://github.com/AndriiLavrekha/FFinder/blob/main/docs/adr/0004-shell-integration-security.md).
