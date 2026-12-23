# Security Policy

FFinder is pre-release and not yet suitable for production or enterprise deployment.

## Supported Versions

No released versions are currently supported. Security handling will formalize before public alpha.

## Reporting Security Issues

Report issues privately through GitHub private vulnerability reporting or GitHub Security Advisories when those repository features are enabled. If private reporting is unavailable, contact the project owner privately before public disclosure.

Do not disclose security issues publicly until the project has had a reasonable chance to assess and respond.

## Current Windows preview

- FFinder indexes selected locations for the current Windows account. The background process can start before setup. New locations are added when you confirm the selection or explicitly add folders.
- Any process running as that user can search indexed metadata, change locations or request shutdown. Run FFinder without elevation. The preview has no separate administrator role for folder management.
- FFinder does not recheck file permissions on each result. A file name or path can remain visible until the next scan. Keep sensitive locations excluded and review the cache location in Settings.
- Cached names and paths inherit directory permissions. Use **Disable and clear** to stop persistence and request deletion. Check cleanup errors before assuming deletion succeeded.
- Support bundles can include folder paths and the account SID. Review them before sharing. There is no remote search API, content indexing or telemetry in this preview.
- Update checks are off until you turn them on. A check asks GitHub for the latest version, and sends no file names, searches or identifiers. GitHub can see your IP address. Installing updates needs a separate choice, and FFinder installs only files signed with the project's update key.

## Security Design References

- `docs/07_security_privacy_legal.md`
- `docs/12_phase_0_review.md`
- `docs/13_decision_log.md`
- `docs/16_unsafe_code_policy.md`
