# Security, Privacy, and Legal Guidance

Status: [Inference-heavy; not legal advice]

## Legal positioning

This project should be legally and visually independent.

Do:

- Use public Windows APIs.
- Write original code.
- Write original documentation.
- Use original query examples.
- Use original UI assets.
- Use original data formats.
- State the project is independent.
- Keep a public source/research map.

Do not:

- Use the Everything name in product identity.
- Use Voidtools branding.
- Copy UI assets.
- Copy documentation wording.
- Copy installer text.
- Copy database formats.
- Reverse engineer private protocols.
- Claim official compatibility.
- Publish screenshots that make the product look confusable.

Suggested notice:

```text
This project is independent and is not affiliated with, endorsed by, or sponsored by Voidtools or Everything. All product names and trademarks belong to their respective owners.
```

## Licensing decision

FFinder uses dual MIT/Apache-2.0 licensing.

Rationale:

- MIT keeps adoption friction low.
- Apache-2.0 provides explicit patent language.
- Dual MIT/Apache-2.0 is common in the Rust ecosystem.

For plugins:

- Define plugin ABI/API licensing clearly.
- Avoid forcing unsafe in-process plugins early.
- Prefer out-of-process plugins to reduce stability/security risk.

## Privacy model

Default posture:

- Local index only.
- No telemetry by default.
- No cloud sync by default.
- No remote API by default.
- No content indexing by default.
- Search history opt-in.
- Run history configurable.
- Diagnostic bundle requires explicit user action.
- The bounded health timeline retains the most recent 256 fixed-shape events. `diagnostics collect` renders its safe timeline data, while an explicit diagnostics bundle request writes the separate local artifact.

Sensitive data:

- Filenames can reveal private information.
- Paths can reveal usernames, project names, clients, medical/legal/financial files, secrets, and internal code names.
- Content indexing greatly increases sensitivity.
- Remote query logs can become sensitive records.

### Diagnostics timeline privacy boundary

`ffinder diagnostics collect` renders a timeline component containing only event timestamps, fixed event kinds, fixed reasons, safe subject kinds with numeric folder-root slots, and authoritative per-root successful-reconcile timestamps. `ffinder diagnostics bundle <output-dir>` writes the same timeline data to `health-timeline.json` only after an explicit operator request. Timeline data does not include paths, queries or search results, profiles, SIDs, raw errors, command lines, or log content.

Logs remain opt-in: a bundle copies a log only when the operator supplies `--include-log <log-file>`. Timeline failures are diagnostic evidence only; `diagnostics repair-plan` remains read-only and never starts a rebuild, scan, repair, or other mutation.

## Service privilege model

Recommended design:

- Windows service performs volume-level indexing.
- GUI/CLI run as normal user.
- IPC boundary handles authorization.
- Service exposes narrow commands.
- File operations use least privileged path where possible.
- Dangerous operations require clear user intent.

## Local IPC security

Requirements:

- Named pipe with explicit ACL.
- Protocol versioning.
- Client identity capture.
- Request size limits.
- Query cancellation.
- Structured error responses.
- No raw filesystem mutation command without policy check.
- Audit privileged/admin commands.

## ACL-aware search

Problem:

A system-wide index may know about files hidden from a normal user. Returning those paths can leak information.

Modes:

1. Personal index mode: current-user scope only.
2. System index mode: all metadata, no ACL filtering. Suitable only for trusted single-user machines.
3. ACL-aware mode: service filters results according to requesting user.
4. Enterprise policy mode: centrally configured result visibility.

Recommended default:

- MVP uses explicit local system-wide metadata mode with an explicit warning during setup/first run. This mode is suitable for trusted single-user or developer machines, not enterprise multi-user claims.
- ACL-aware mode as a major security feature before enterprise claims.

MVP requirements:

- The first-run flow must state that indexed filenames and paths can be visible to local clients authorized to query the service.
- The Phase 07 GUI shows this warning at startup and requires an in-process acknowledgement before it disappears. Persistent first-run storage remains a later packaging/settings concern.
- Search permission and administrative permission must be separate.
- Rebuild, settings mutation, diagnostics export, and future remote access require explicit authorization gates.
- Logs and diagnostic bundles must avoid dumping full result sets by default.
- Schema may store security descriptor fingerprints where practical, but query-time ACL filtering is not an MVP claim.

## Content/property extraction risk

Content and metadata parsing should be isolated.

Rules:

- Extractors run out of process.
- Worker process has resource limits.
- File size limits.
- Timeout per file.
- Extension allowlist.
- Archive depth limits.
- Crashes do not affect service.
- Extracted content stored separately from filename index.

Phase 11 foundation state: advanced capabilities are represented by default-disabled gates in `crates/v2-advanced`. Each capability requires explicit opt-in and reviewed threat-model status before prototype work is considered. The current crate also models an admin policy summary surface, a conservative out-of-process extractor worker policy with file-size, timeout, memory, archive-depth, and extension allowlist limits, a model-only extraction queue for backpressure/cancellation/failure isolation, a model-only duplicate hashing queue for file-size and byte-budget throttling, a model-only local API policy for loopback/auth/request/rate limits, a model-only plugin SDK policy for signed/reviewed/read-only manifests, a fail-closed ACL prototype policy over caller-supplied snapshots, and advanced-index migration/rebuild planning. It does not execute extractors, read or hash file content, expose APIs, start HTTP servers, load plugins, read OS ACLs, execute migrations, enable runtime behavior from the admin policy surface, or claim ACL-aware filtering correctness.

## Remote API security

Default:

- Disabled.
- Localhost only when enabled.

Remote mode requirements:

- TLS.
- Authentication.
- Authorization policy.
- Rate limits.
- Audit log.
- No file download by default.
- Path remapping.
- Clear admin UI showing remote exposure.

## Update and distribution security

Later release requirements:

- Signed binaries.
- Signed installer.
- Checksums.
- Release provenance.
- Reproducible-build roadmap.
- Clear upgrade path.
- No insecure update download behavior.

Accepted distribution baseline:

- GitHub Releases host release binaries.
- Every public release includes SHA-256 checksums.
- Early unsigned builds must be clearly labeled pre-alpha or preview.
- Public alpha should use signed binaries/installer when practical.

## Threat model outline

Assets:

- File metadata index.
- Content index, if enabled.
- Search history.
- Run history.
- API tokens.
- Configuration.
- Audit logs.

Threat actors:

- Local unprivileged user.
- Local malware.
- Remote attacker if API enabled.
- Malicious file content.
- Malicious plugin.
- Misconfigured admin.

Attack surfaces:

- IPC.
- HTTP API.
- File parser workers.
- Plugin boundary.
- Installer/updater.
- Config files.
- Imported file lists.
- Query parser.

Controls:

- Least privilege.
- Input size limits.
- Parser fuzzing.
- Worker isolation.
- ACL checks.
- Audit logs.
- Secure defaults.
- Explicit remote enablement.
