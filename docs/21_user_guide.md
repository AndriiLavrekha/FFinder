# FFinder User Guide

Status: pre-alpha packaging guide

FFinder is a local Windows file metadata search project. Current builds are preview artifacts for testing the CLI, GUI, IPC, and metadata-indexing boundaries. They are not production or enterprise releases.

## Portable ZIP

The Phase 09 portable package contains:

- `bin/ffinder.exe` for CLI diagnostics and automation;
- `bin/ffinder-gui.exe` for the desktop GUI;
- license, notice, security, release notes, and operational documentation.

To try a portable build:

1. Extract `FFinder-<version>-windows-x64.zip` to a local folder.
2. Open PowerShell in the extracted folder.
3. Run `.\bin\ffinder.exe status --output human`.
4. Run `.\bin\ffinder-gui.exe` for the GUI client.

The portable ZIP does not install or start a production Windows service. Service-backed commands require a compatible FFinder service endpoint to be running separately.

## Searching

The CLI search command is:

```powershell
.\bin\ffinder.exe search "src ext:rs" --limit 50 --output human
```

The GUI provides a search box, result table, status display, settings/diagnostics surface, and explicit local system-wide metadata warning. If the service is not available, CLI and GUI clients show service-unavailable messaging rather than indexing directly.

## Folder Roots

Folder fallback state can be inspected with:

```powershell
.\bin\ffinder.exe folders --output human
```

The current Phase 08 foundation lists service-reported folder roots. Persistent add/remove root commands are not part of the current package.

## Local Profile Data

Phase 10 adds a project-owned data boundary for optional local history, saved filters, bookmarks, and file-list export/import. This foundation is not yet wired into persistent GUI or CLI user workflows.

Until profile persistence is exposed in the clients, preview packages should treat history/bookmark behavior as internal foundation work rather than a user-facing feature.

## Checksums

Every package should ship with `SHA256SUMS.txt`. Verify the portable ZIP before use:

```powershell
Get-FileHash .\FFinder-<version>-windows-x64.zip -Algorithm SHA256
Get-Content .\SHA256SUMS.txt
```

The hash from `Get-FileHash` should match the corresponding line in `SHA256SUMS.txt`.
