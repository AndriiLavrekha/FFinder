# Remaining Work

Status: active handoff inventory after the unified application shell implementation (see `docs/35_unified_app_shell.md`)

This document lists work that is still open after the current verified checkpoints. It separates implementable engineering work from manual release validation and explicitly deferred future-phase work.

Implementation plan: [`superpowers/plans/2026-07-06-remaining-work-remediation.md`](superpowers/plans/2026-07-06-remaining-work-remediation.md).

## Bounded Local IPC (Task 9 complete)

- Bounded concurrent local named-pipe serving is complete: production admission is 64 active connections and 128 queued dispatch requests, and decoded requests at capacity receive the framed `IpcErrorCode::Overloaded` response.
- Automated coverage includes concurrent clients, slow partial frames, malformed and oversized frames, cancellation under capacity pressure, denied and authorized shutdown races, and joined stop cleanup. A completed stop-aware response write is the delivery boundary; concurrent serving does not call `FlushFileBuffers` or wait for an unread client.
- Do not expand this boundary with remote transport, relaxed pipe ACLs, protocol-security changes, automatic retry, or unbounded queues without a separately approved design and test plan.

## Release And Service Lifecycle

- Use `scripts/invoke-scm-smoke.ps1` to capture dry-run or elevated SCM lifecycle evidence; dry-run does not satisfy the release gate, and the elevated execution must still run on a clean Windows machine or VM.
- Run the elevated unified-shell smoke checklist on a clean Windows machine or VM and record evidence for the `ffinder service --windows-service` entry point plus the tray/HUD lifecycle, file-detection, authorized shutdown, restart recovery, and startup registration steps (`docs/24_alpha_release_checklist.md`).
- Harden the SCM smoke runner's `sc.exe create` argument construction for space-containing paths before the next `-Execute` run (Task 8.0 in the unified-shell plan).
- Add production Service Control Manager upgrade behavior after start/stop smoke evidence exists.
- Create the MSI installer only after the installer project is selected and the service lifecycle evidence is recorded.
- Add MSI install, upgrade, uninstall, reboot-start, and service-permission smoke tests.
- Keep MSI install/upgrade/uninstall workflow polish as a deferred TODO until the broader project is complete, per user direction.
- Run the alpha release checklist on a clean Windows machine or VM, including portable ZIP extraction, checksum verification, CLI status, GUI launch, service-unavailable messaging, and metadata warning checks.
- Publish only draft/manual-review release artifacts until release notes, checksums, unsigned/MSI status, and known limitations are reviewed.

## Folder Fallback Runtime Validation

- The nonblocking watcher and autonomous runtime loop are implemented (`ThreadedFolderWatcherRuntime`, `run_service_host_autonomous`) and satisfy the fail-closed `FolderRuntimeStartupMode::Autonomous` gate; the bounded injectable tick hook remains the deterministic test boundary.
- Validate live network-share behavior with the actual service user context.
- Validate removable-drive behavior, including drive-letter or mount-path changes.
- Record clean-VM evidence for autonomous watcher/reconciliation behavior as part of the unified-shell smoke before making freshness claims for release notes.

## V1 Hardening

- Run live ReFS smoke verification on suitable ReFS volumes.
- One named-hardware deterministic V1 baseline is recorded in `docs/34_v1_baseline_results.md`; capture and review representative latency, startup, and memory measurements before using it for release gating.
- Add wall-clock and memory performance gates only after representative baseline evidence exists.
- Convert real alpha correctness/performance issues into focused regression tests.
- Design mutating repair workflows only after each mutation has a tested service authorization contract.
- Review and accept proposed ADR 0004 before any shell context menu or shell action runtime work.

## V2 Advanced Runtime Work

- Promote V2 capabilities only through separate implementation plans based on `docs/superpowers/plans/v2-capability-promotion-template.md` with reviewed threat models.
- Implement runtime content/property extraction only after sandbox, authorization, persistence, and release criteria are accepted.
- Implement runtime duplicate hashing only after IO/CPU budgets and service scheduling are accepted.
- Implement a local HTTP API server only after authentication, authorization, rate limits, and threat model review are accepted.
- Implement remote search only after transport, authentication, privacy, and abuse risks are documented and accepted.
- Implement plugin loading only after SDK versioning, signature, review, sandbox, and capability enforcement are accepted.
- Implement OS ACL-aware filtering only after Windows ACL collection, identity mapping, cache invalidation, and fail-closed behavior are tested.
- Execute advanced-index migrations and rebuilt-generation publication only after persistence/migration execution tests exist.

## Manual Checks Not Covered By Automated Verification

- Elevated NTFS/ReFS live filesystem smoke tests where administrator access or suitable volumes are required.
- Clean-machine release smoke testing.
- Artifact signing, certificate handling, and publisher identity setup.
- Public release review for clean-room docs/assets, telemetry absence, and known-limitation accuracy.
