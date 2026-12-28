# File tools implementation plan

**Goal** — Give FFinder users a safe path from search results to file tasks while keeping normal search responsive.

**Architecture** — Extend the existing search window, Windows host and private per-user storage. Keep ordinary query evaluation in the service. File tools run only after an explicit user action in the interactive session.

**Tech stack** — Rust 2024, Windows x64, stable MSVC, egui 0.32.3, the existing application and GUI crates, existing profile locking and IPC 9. Use the existing linked worktree. Check the [workspace manifest](../../../Cargo.toml) and the [current baseline](../../51_070_verification.md).

> **For agentic workers:** Use `superpowers:subagent-driven-development` or `superpowers:executing-plans` when implementation is authorized. Review [the design](../specs/2026-12-28-file-tools-design.md) before touching code. These are future implementation tasks. An unchecked box is not a report of shipped behavior.

## Global constraints

Local verification only. GitHub Actions stays disabled. No release, installer change, engine download, new runtime entitlement or change to the user's files is authorized by the plan itself. Use disposable fixtures. Keep existing indexed metadata, the 768 MiB estimated index budget and the current per-user pipe. Preserve the existing profile, shortcuts and ordinary query syntax. No background content indexing. No permanent deletion or overwrite. The design's [limits](../specs/2026-12-28-file-tools-design.md#starting-limits-and-rollout) apply to every task.

## Execution order

| Milestone | Work order | User-visible completion |
| --- | --- | --- |
| [A · 0.8](2026-12-28-file-tools/a-operations.md) | A1 palette and scope → A2 shelf → A3 lock lookup and A4 destination safety → A5 rename → A6 copy, move and recovery | Gather five files across tabs, diagnose a blocked rename, safely rename, undo and copy them. A3 can proceed alongside A4. |
| [B · 0.9](2026-12-28-file-tools/b-search.md) | B1 client query split and generation-safe candidates → B2 tags and B3 content → B4 compare | Find tagged files, inspect matching lines and safely copy differences. B2 and B3 share B1, then get a combined test. |
| [C · 0.10](2026-12-28-file-tools/c-storage.md) | C1 cleanup rules → C2 photo similarities, plus C3 archive inspection → C4 create and extract | Review cleanup suggestions, inspect similar images and package an ordered shelf. C3 does not require C2. |
| [D · 0.11](2026-12-28-file-tools/d-launch.md) | D1 provider contract → D2 conversion presets and optional integrations. D3 launcher → D4 built-in arithmetic, units and Windows destinations. | Use the tray shortcut to find and act on files, including optional local conversion. The full window remains the default. |
| **1.0 qualification** | Qualify all enabled combinations, migrations, crash recovery, security and performance. | Publish only under a separate release decision and the existing [signing process](../../15_release_distribution.md). |

Numbers are proposed delivery targets. Build in the order above to minimize integration work. The hard dependencies across milestones are A1 for all commands, A2 for shared collections, A4–A6 for writes, B1 for whole-query scopes, B3's isolation boundary for untrusted decoders and D1 for optional external handoffs. Offer earlier milestones without those later handoffs. One person owns shared edits to `lib.rs`, `actions.rs`, the parser, manifests and lockfile during integration. Do not have separate workers change the same dispatch match or lockfile concurrently.

### Traceability

| Design promise | Tasks | Must observe |
| --- | --- | --- |
| T1 bulk rename | A4–A6 | Reordered sequence, collision, swap, case-only change, interrupted batch, safe undo |
| T2 content | B1, B3 | No automatic read, mixed query, split encodings, excerpt, limits, cancellation |
| T3 shelf | A1, A2, A6, C4 | Gather and reorder, stale member, two-window save, no deletion on clear, drag, copy, move, compress |
| T4 compare | B4, D2 | Explicit A/B order, unknown vs missing, exactness and copy review |
| T5 locks | A3 | No lock, unknown, PID reuse, retry without elevation |
| T6 cleanup and similar images | C1, C2 | Representative grouping, no implicit deletion, broken links vs unreachable targets |
| T7 archives | C3, C4, D2 | Nested name search, ZIP creation, safe extraction, integrity and partial verdict |
| T8 conversion | D1, D2 | Eight single-input conversion pairs and multi-image PDF, denied helper, cancelled job, verified outputs |
| T9 launcher | D3, D4 | Focus, hotkey, stale replies, explicit app launch and safe calculation |
| T10 tagging | A2, B1, B2 | No implicit binding, stable IDs, moves, hard links and multiple tags |
| Tools and Ctrl+K | A1 and every subsequent task | Matching menu, palette and context state, truthful unavailable reasons and no command injection |

## How to execute one task

1. Read the referenced implementation, design section and tests. Confirm existing behavior. Decide whether an existing helper can do the work unchanged. The paths in the packets are relative to the repository unless a base is given. A new path is a proposal.
2. Add the named behavior test with the stated fixture and assertions. Run the exact test filter by appending its name to the packet's Cargo test command before any production change. Confirm the expected failure, not a missing toolchain or unrelated failure.
3. Implement the smallest complete behavior. The pseudocode and expected data in the packets describe contracts, not production code. Keep Windows types private, return typed failure reasons and render actionable messages. Check current API and version documentation before choosing new calls or dependencies.
4. Run that filter again, then the full packet commands and relevant prior tests. Verify the observed UI sequence, error path and cancellation in an isolated profile. Update the user guide and known limitations with actual behavior. Document nontrivial platform and privacy decisions in the appropriate ADR.
5. Review the diff against the fixture, safety invariants and neighboring tools. Commit a coherent passing slice. Record actual test output, test environment, skipped checks and remaining risks. Never mark a task complete because only its happy path works.

## Release and safety gates

**Before the first mutation.** Amend [ADR 0012](../../adr/0012-file-actions-boundary.md) for rename, move, copy, temporary output, cancellation, rollback, safety of parent directories and recovery ownership. Block a mutation until the platform check for that operation passes. A read-only release may still ship. A review of these documents is distinct from approval of an eventual unsafe implementation.

**Before broader reads or external processors.** Record the threat model, authorization, consent, data lifetime, isolation, recovery and rollback checks using the [capability promotion template](v2-capability-promotion-template.md) where applicable. Amend [ADR 0013](../../adr/0013-reading-file-contents-on-request.md) for each new read purpose. Test that the service cannot request arbitrary file changes or content reads. Preserve disabled-by-default behavior for unreviewed features. Record exact package versions, transitive licenses, notices, provenance and security maintenance for every new dependency. Check distribution rights before offering or bundling a provider. No vendor code, protocol reverse engineering or copied branding.

**Shared adversarial fixtures.** Run each file-action path against an empty scope, a stale row, a same-size replacement, multiple names for one file, denied access, an offline placeholder, an excluded subtree, a parent swapped for a junction, a mapped drive, a long Unicode name and a comma-containing path. Verify that errors stay with the right job, no forbidden file is opened, no unconfirmed output appears and no private text enters logs. Validate job shutdown, stale completion and no duplicate mutation from fast double clicks. Repeat contested operations in the tray and an Explorer-launched window.

**Local command sequence.** The following commands are for future code changes. Run them in the project root using PowerShell with a clean or isolated test profile. The release packaging test uses temporary fixtures. Do not run the one-line installer against the working account.

```powershell
.\scripts\verify-rust.ps1
.\scripts\test-release-packaging.ps1
git diff --check
$env:CARGO_TARGET_DIR = "target/stable-msvc"
$env:FFINDER_BENCH_ENTRIES = "2000000"
rustup run stable cargo test --release -p ffinder-query-engine --test large_index -- --ignored --nocapture --test-threads=1
```

Stop on any nonzero exit. Expect formatting, warnings-as-errors, workspace tests, active packaging checks including MSI inspection and all three opted-in engine tests to pass. Record skipped tools explicitly. Do not count a skipped MSI test as a pass. Before release, repeat the [isolated endurance workload](../../51_070_verification.md#concurrent-edits) with tools idle, then with a representative scan running. Include an extended run, suspend/resume, a restart with pending recovery and a second-account privacy check before declaring 1.0 readiness.

**Performance decision.** Compare release builds from the same machine and data against `103b661` with tools off and with a tool active. Warm once, alternate five trials, report median and p95 for typed and broad queries, first useful result, GUI input delay, CPU, peak private bytes and retained rows. Flag a reproducible idle regression above 10% or 10 ms, whichever is larger for timings. Flag idle memory growth above 10% separately. An active tool must not starve search or freeze the UI. Investigate sustained UI stalls above 100 ms and test cancellation within one second between ordinary I/O operations. Report blocked OS calls separately. These thresholds are review triggers, not benchmark results.

**Rollback.** Each milestone can hide its commands at the action registration site. Stop scheduling new work and close workers. Keep access to recovery until reconciled. Preserve user-created outputs. Disabling a feature never deletes data by itself unless the setting explicitly says it clears that data and the user confirmed it. Test reopening data created by the previous version and returning to it. Do not ship an irreversible migration without an export and verified restore path.

## Independent review

The complete design and four packets must exist before review. The reviewer must read the source, independently challenge the assumptions, correct the documents, and record the original issue, fix, location and remaining proof in a review record. Afterward the primary author checks coverage and references against the corrected text. No runtime work is assumed to have passed these gates.
