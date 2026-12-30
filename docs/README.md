# FFinder Design Pack

For the file tools in 0.8.0, see the [release notes](0.8.0.md), [design](superpowers/specs/2026-12-28-file-tools-design.md), [implementation sequence](superpowers/plans/2026-12-28-file-tools.md) and [independent review](superpowers/plans/2026-12-28-file-tools/review.md).

Status: [Inference-heavy design package]

This package turns the initial Everything/Search Everything analysis into a structured project brief, architecture proposal, implementation roadmap, test strategy, risk register, and agent-ready prompt set for **FFinder**.

The target is not a clone. The target is an independent, open-source, Windows-native, Everything-class file search/indexing tool with distinct naming, UI, data formats, APIs, and implementation.

## Files

| File | Purpose |
|---|---|
| `00_project_statement.md` | Refined statement of what the project is trying to achieve. |
| `01_feature_inventory.md` | Feature/functionality inventory inspired by Everything-class tooling. |
| `02_product_scope_and_differentiation.md` | Product boundaries, clean-room positioning, and improvements beyond the reference tool. |
| `03_architecture_design.md` | Proposed Rust/Windows architecture, service/client split, modules, data flow, and Mermaid diagrams. |
| `04_technical_challenges_and_solutions.md` | Deep technical challenge map with proposed solutions. |
| `05_implementation_roadmap.md` | Phased implementation plan from proof-of-concept to open-source release. |
| `implementation-phases/README.md` | Detailed execution guide with one implementation reference per phase. |
| `06_testing_and_quality_strategy.md` | Test plan covering unit, integration, filesystem, performance, security, migration, and end-to-end cases. |
| `07_security_privacy_legal.md` | Security, privacy, ACL, IPC, remote API, and clean-room/legal risk guidance. |
| `08_backlog_epics_tasks.md` | Work breakdown into epics, deliverables, and concrete tasks. |
| `09_agent_prompt.md` | A prompt you can feed into another coding/design agent. |
| `10_sources_and_research_map.md` | Public source map and research areas to verify during the next design iteration. |
| `11_phase_zero_kickoff_prompt.md` | Expanded kickoff prompt for generating an implementation-ready Phase 0 baseline. |
| `12_phase_0_review.md` | Current Phase 0 risk review, mitigations, and pre-implementation gates. |
| `13_decision_log.md` | Accepted architecture defaults and decisions still required from the project owner. |
| `14_open_questions.md` | Open questions grouped by the phase where each must be answered. |
| `15_release_distribution.md` | GitHub Releases, Windows binary, installer, signing, and source-build distribution plan. |
| `16_unsafe_code_policy.md` | Rules for unsafe Rust and Windows API boundary crates. |
| `17_clean_room_policy.md` | Clean-room rules for docs, code, assets, protocols, and examples. |
| `18_cli_reference.md` | Phase 06 CLI commands, output modes, exit codes, examples, and service-unavailable behavior. |
| `19_gui_mvp.md` | Phase 07 GUI MVP run instructions, search/status surfaces, metadata warning, and current limits. |
| `20_folder_indexing_fallback.md` | Phase 08 folder fallback root model, rules, stale/offline behavior, and current limits. |
| `21_user_guide.md` | Phase 09 pre-alpha user guide for portable packages, CLI/GUI use, and checksums. |
| `22_admin_guide.md` | Phase 09 operations guide for service posture, portable deployment, retention, and release review. |
| `23_troubleshooting.md` | Phase 09 troubleshooting guide for service, rebuild, folder freshness, query, permission, and unsigned artifact issues. |
| `24_alpha_release_checklist.md` | Manual alpha release checklist for build/package, contents, smoke tests, and review. |
| `25_security_model.md` | Pre-alpha security model covering metadata visibility, privilege boundary, IPC, distribution, and diagnostics. |
| `26_known_limitations.md` | Current known limitations for packaging, indexing, security, search, and operations. |
| `27_v1_power_features.md` | Phase 10 user-profile foundation for history, bookmarks, saved filters, default profile path policy, diagnostics, V1 regression gates, and file-list export/import. |
| `28_v1_performance_regression.md` | Phase 10 deterministic query, regex, and local format regression gates. |
| `29_alpha_issue_triage.md` | Phase 10 local alpha issue triage scaffold and V1 blocker rule. |
| `30_bounded_regex_mode.md` | Phase 10 bounded regex query syntax, limits, and current scope. |
| `31_refs_capability_hardening.md` | Phase 10 ReFS/NTFS USN capability classification boundary and current limits. |
| `32_v2_advanced_foundation.md` | Phase 11 V2 capability gate, threat-model status, opt-in, and advanced namespace foundation. |
| `33_remaining_work.md` | Current remaining work inventory across release/service lifecycle, folder runtime validation, V1 hardening, and V2 runtime promotion. |
| `34_v1_baseline_results.md` | V1 named-hardware baseline capture instructions and pending representative evidence. |
| `35_unified_app_shell.md` | Unified single-executable application shell: role dispatch, tray/HUD lifecycle, shutdown authorization, startup registration. |
| `release-notes-template.md` | Release notes template with artifact, verification, limitation, and review sections. |
| `adr/0001-windows-filesystem-api-boundary.md` | Accepted Phase 01 Windows API sequence and unsafe boundary decision. |
| `adr/0002-windows-service-control-manager-boundary.md` | Accepted Windows service lifecycle unsafe boundary decision. |
| `adr/0003-windows-folder-watcher-boundary.md` | Accepted Windows folder watcher unsafe boundary decision. |
| `adr/0004-shell-integration-security.md` | Proposed shell integration security boundary and implementation gate. |
| `adr/0005-tray-session-and-shutdown-boundary.md` | Accepted tray Session 0 boundary, single-instance/startup FFI, and shutdown authorization decision. |
| `adr/0007-update-notice-and-release-signing.md` | Accepted opt-in update notice and release signing key decision. |
| `adr/0009-change-journal-without-administrator-rights.md` | Accepted use of the change journal in place of repeated full scans. |
| `adr/0010-compact-in-memory-index.md` | Accepted compact index without a three-letter index. |
| `adr/0011-saved-index-with-journal-position.md` | Accepted restart from the saved index and the change journal. |

## Core design assumption

[Inference] The product should be built as a privileged Windows indexing service plus unprivileged clients: GUI, CLI, local API, and optional remote/federated components. This split is essential for safe NTFS/ReFS metadata access, multi-user behavior, and future enterprise deployment.

## Current implementation gate

Before Rust implementation begins, treat `12_phase_0_review.md`, `13_decision_log.md`, and `14_open_questions.md` as the active baseline. The accepted MVP defaults are:

- explicit local system-wide metadata mode with user warnings, not ACL-aware enterprise mode;
- Phase 1 elevated CLI proof of concept is allowed but disposable;
- Windows named pipes for MVP IPC;
- project-owned snapshot directories, manifest pointer, WAL/update log, and generation checkpoints;
- reduced MVP query grammar;
- dual MIT/Apache-2.0 licensing;
- GitHub-hosted source and release binaries;
- portable ZIP plus MSI installer for Windows releases;
- `egui`/`eframe` for the MVP GUI unless a prototype proves it cannot meet table-performance requirements.

## Current repository shell

The root workspace contains:

- `Cargo.toml` with Rust workspace crates for the core model, USN boundary, persistence, query engine, IPC, daemon, CLI, GUI, V1 regression gates, and V2 advanced capability gates;
- `README.md`, `CONTRIBUTING.md`, `SECURITY.md`, `NOTICE`, and license files;
- `.github/workflows/ci.yml` for format, clippy, and tests on Windows;
- `docs/adr/0000-template.md` for future architecture decisions;
- `docs/adr/0001-windows-filesystem-api-boundary.md` for the accepted Phase 01 Windows API boundary.

## Non-goals

- No use of the Everything name, branding, icons, UI assets, docs, database format, or proprietary protocols.
- No reverse engineering of private formats or private IPC behavior.
- No claim of drop-in compatibility unless independently verified and legally reviewed.
- No content indexing in the MVP. Filename/path indexing must be excellent first.
