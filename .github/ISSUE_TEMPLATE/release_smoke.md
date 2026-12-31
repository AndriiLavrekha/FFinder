---
name: Release smoke result
about: Record install, portable, or release artifact validation
title: "[release-smoke] "
labels: release
assignees: ""
---

## Artifact

- Version:
- Artifact name:
- SHA-256 verified: yes / no
- Signing status:
- MSI status:

## Smoke Checks

- [ ] Installed the MSI, or extracted the portable ZIP.
- [ ] Ran `bin\ffinder.exe status --output human`.
- [ ] Opened `bin\ffinder.exe` and searched for a known file.
- [ ] Confirmed service-unavailable messaging is actionable when no service is running.
- [ ] Confirmed package contains license, notice, security model, and known limitations.
- [ ] Confirmed release notes list unsigned/MSI status.

## Result

Pass / fail / blocked.

## Notes

Add failures, environment details, and scrubbed diagnostics.
