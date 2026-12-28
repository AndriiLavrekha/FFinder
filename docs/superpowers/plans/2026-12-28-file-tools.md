# File tools implementation plan

**Goal** — Give FFinder users a safe path from search results to file tasks while keeping normal search responsive.

**Architecture** — Extend the existing search window, Windows host and private per-user storage. Keep ordinary query evaluation in the service. File tools run only after an explicit user action in the interactive session.

**Tech stack** — Rust 2024, Windows x64, stable MSVC, egui 0.32.3, the existing application and GUI crates, existing profile locking and IPC 9. Use the existing linked worktree. Check the [workspace manifest](../../../Cargo.toml) and the [current baseline](../../51_070_verification.md).

> **For agentic workers:** When authorized to implement, use `superpowers:executing-plans`. Review [the design](../specs/2026-12-28-file-tools-design.md) before touching code. These are future implementation tasks. An unchecked box is not a report of shipped behavior.

## Global constraints

Local verification only. GitHub Actions stays disabled. No release, installer change, engine download, new runtime entitlement or change to the user's files is authorized by the plan itself. Use disposable fixtures. Keep existing indexed metadata, the 768 MiB estimated index budget and the current per-user pipe. Preserve the existing profile, shortcuts and ordinary query syntax. No background content indexing. No permanent deletion or overwrite. The design's [limits](../specs/2026-12-28-file-tools-design.md#starting-limits-and-rollout) apply to every task.

## Execution order

| Milestone | Work order | User-visible completion |
| --- | --- | --- |
| [A · 0.8](2026-12-28-file-tools/a-operations.md) | A1 palette and scope → A2 verified local references and shelf → A3 lock lookup and A4 destination safety → A5 rename → A6 copy and move | Gather five files across tabs, diagnose a blocked rename, safely rename, undo and copy them. A3 can proceed alongside A4. |
| [B · 0.9](2026-12-28-file-tools/b-search.md) | B1 client query split and generation-safe candidates → B2 tags and B3 content → B4 compare | Find tagged files, inspect matching lines and safely copy differences. B2 and B3 share B1, then get a combined test. |
| [C · 0.10](2026-12-28-file-tools/c-storage.md) | C1 cleanup rules → C2 photo similarities, plus C3 archive inspection → C4 create and extract | Review cleanup suggestions, inspect similar images and package an ordered shelf. C3 does not require C2. |
| [D · 0.11](2026-12-28-file-tools/d-launch.md) | D1 provider contract → D2 conversion presets and optional integrations. D3 launcher → D4 built-in arithmetic, units and Windows destinations. | Use the tray shortcut to find and act on files, including optional local conversion. The full window remains the default. |
| **1.0 qualification** | Qualify all enabled combinations, migrations, crash recovery, security and performance. | Publish only under a separate release decision and the existing [signing process](../../15_release_distribution.md). |

Numbers are proposed delivery targets. Use the following dependencies when splitting work.

- A1 provides the command entry points. A3 and A4 both need A2's local input checks. A4 owns recovery and file writes. A6 adds folder copy. Start A with explicit selections, the shelf or a reviewed directory.
- B1 adds whole-query scope to compatible tools. B3 establishes the isolation boundary for new document, image and archive decoders and provider output validation. Each use needs an approved policy. Native comparisons and plain text can proceed independently of document decoding.
- D1 gates optional external handoffs. D3 can show commands and file groups before D4 supplies app and settings targets. D4 reuses C1's reviewed shortcut inspection. Leave unproven integrations unavailable.
- One person owns shared edits to `lib.rs`, `actions.rs`, the parser, manifests and lockfile during integration. Avoid competing edits to shared dispatch or dependencies.

### Traceability

| Design promise | Tasks | Must observe |
| --- | --- | --- |
| T1 bulk rename | A4–A6 | Reordered sequence, collision, swap, case-only change, interrupted batch, safe undo |
| T2 content | B1, B3 | No automatic read, mixed query, split encodings, excerpt, limits, cancellation |
| T3 shelf | A1, A2, A5, A6, C4, D2 | Gather and reorder, stale member, two-window save, no deletion on clear, drag, copy, move, rename, compress and convert |
| T4 compare | B4, D2 | Explicit A/B order, unknown vs missing, exactness, report export and copy review |
| T5 locks | A3 | No lock, unknown, PID reuse, retry without elevation |
| T6 cleanup and similar images | C1, C2 | Representative grouping, no implicit deletion, broken links vs unreachable targets |
| T7 archives | C3, C4, D2 | Nested name search, ZIP creation, safe extraction, integrity and partial verdict |
| T8 conversion | D1, D2 | Eight single-input conversion pairs and multi-image PDF, denied helper, cancelled job, verified outputs |
| T9 launcher | D3, D4 | Focus, hotkey, stale replies, explicit app launch and safe calculation |
| T10 tagging | A2, B1, B2 | No implicit binding, stable IDs, moves, hard links and multiple tags |
| Tools and Ctrl+K | A1 and every subsequent task | Matching menu, palette and context state, truthful unavailable reasons and no command injection |

## How to execute one task

1. Read the referenced implementation, design section and tests. Confirm existing behavior. Decide whether an existing helper can do the work unchanged. The paths in the packets are relative to the repository unless a base is given. A new path is a proposal.
2. Add the named behavior test with the stated fixture and assertions. Run its unique filter on the applicable Cargo target before production changes. For integration targets use the function name without the target prefix. Check that the expected test actually ran. A zero-test result proves nothing. Confirm the expected failure, not a missing toolchain or unrelated failure.
3. Implement the smallest complete behavior. The pseudocode and expected data in the packets describe contracts, not production code. Keep Windows types private, return typed failure reasons and render actionable messages. Check current API and version documentation before choosing new calls or dependencies. Keep a typed dispatch that fails closed for unimplemented local clauses, commands and optional capabilities between slices.
4. Run that filter again, then the full packet commands and relevant prior tests. Verify the observed UI sequence, error path and cancellation in an isolated profile. Update the user guide and known limitations with actual behavior. Document nontrivial platform and privacy decisions in the appropriate ADR.
5. Review the diff against the fixture, safety invariants and neighboring tools. Commit a coherent passing slice. Record actual test output, test environment, skipped checks and remaining risks. Never mark a task complete because only its happy path works.

## Release and safety gates

**Before platform or storage work.** A1 uses only existing capabilities. Follow [CONTRIBUTING](../../../CONTRIBUTING.md) and [the clean-room policy](../../17_clean_room_policy.md). Accept a focused ADR before adding new unsafe calls, persistence or authority. A2 must cover verified local input and user-owned records. A3 must cover read-only lock lookup. Before A4 extend [ADR 0012](../../adr/0012-file-actions-boundary.md) for rename, move, copy, temporary output, cancellation, rollback, protection of parent directories and recovery ownership. Block real changes until the operation passes disposable-tree tests. Record decisions on shell launches, app trust and off-process isolation before their implementation.

**Before broader reads or external processors.** Extend [ADR 0013](../../adr/0013-reading-file-contents-on-request.md) per new read purpose. Use the [promotion template](v2-capability-promotion-template.md) for new extraction or other Phase 11 capabilities before runtime code. Record reviewed threats, explicit per-user opt-in, authorization, retention, migrations, failure isolation and rollback. Map proposed limits and extensions to [the model](../../32_v2_advanced_foundation.md). Any broader policy needs separate acceptance. A model decision or existing preview grants no runtime approval. First test disabled, missing review, missing consent, unauthorized service requests, timeout, cancellation and failed migration. Keep unapproved capabilities off. Record each dependency's version, provenance, security maintenance, transitive licenses and notices. Check distribution rights before offering a provider. No private protocols or copied branding.

**Shared adversarial fixtures.** Run each file-action path against an empty scope, a stale row, a same-size replacement, multiple names for one file, denied access, an offline placeholder, an excluded subtree, a parent swapped for a junction, a mapped drive, a long Unicode name and a comma-containing path. Verify that errors stay with the right job, no forbidden file is opened, no unconfirmed output appears and no private text enters logs. Validate job shutdown, stale completion and no duplicate mutation from fast double clicks. Repeat contested operations in the tray and an Explorer-launched window.

**Beyond examples.** Apply [the quality strategy](../../06_testing_and_quality_strategy.md) locally. Generate rename graphs, crashes and concurrent catalog edits against a reference model. Fuzz local clauses, record lengths and archive and worker frames with bounded allocations. Test old and future schemas, torn saves and rollback. Include real Windows filesystem, clipboard, keyboard and role-dispatch checks in addition to fakes. Record unrun checks as outstanding.

**Local command sequence.** The following commands are for future code changes. Run them in the project root using PowerShell with a clean or isolated test profile. The release packaging test uses temporary fixtures. Do not run the one-line installer against the working account.

```powershell
.\scripts\verify-rust.ps1
.\scripts\test-release-packaging.ps1
git diff --check
$env:CARGO_TARGET_DIR = "target/stable-msvc"
$env:FFINDER_BENCH_ENTRIES = "2000000"
rustup run stable cargo test --release -p ffinder-query-engine --test large_index -- --ignored --nocapture --test-threads=1
```

Check `$LASTEXITCODE` after every native command in each block and stop on failure. Expect formatting, warnings-as-errors, workspace tests, active packaging checks including MSI inspection and all three opted-in engine tests to pass. Record skipped tools explicitly. Do not count a skipped MSI test as a pass. Before release, repeat the [isolated endurance workload](../../51_070_verification.md#concurrent-edits) with tools idle, then with a representative scan running. Include an eight-hour run, suspend/resume, a restart with pending recovery and a second-account privacy check before declaring 1.0 readiness.

**Performance decision.** Compare release builds from the same machine and data against `103b661` with tools off and with a tool active. Warm once, alternate five trials and collect at least 100 timing samples per workload across trials. Report median and p95 for typed and broad queries, first useful result, GUI input delay and IPC round trips. Record CPU, peak private bytes and retained rows separately. Flag a reproducible idle regression above 10% or 10 ms, whichever is larger for timings. Flag idle memory growth above 10% separately. An active tool must not starve search or freeze the UI. Investigate sustained UI stalls above 100 ms and test cancellation within one second between ordinary I/O operations. Report blocked OS calls separately. These thresholds are review triggers, not benchmark results.

**Rollback.** Disable at dispatch as well as action registration, including shortcuts, startup, saved queries and pending jobs. Stop scheduling new work and drain workers safely. Never reinterpret disabled local filters as broader metadata queries. Keep recovery accessible until reconciled and warn against launching older versions with pending work. An older binary cannot read a future recovery format. Preserve user-created outputs. Disabling a feature never deletes data by itself unless the setting explicitly says it clears that data and the user confirmed it. Test reopening data created by the previous version and returning to it. Do not ship an irreversible migration without an export and verified restore path.

## Independent review

The [review record](2026-12-28-file-tools/review.md) covers the design, all four packets and the implementation evidence still required. The primary author rechecks coverage and references. A favorable planning verdict applies only to starting A1 after authorization. It grants no runtime or release approval.
