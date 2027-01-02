# Documentation

New here? Start with the [project page](../README.md) or the [user guide](21_user_guide.md).

## Use FFinder

| Document | What it explains |
| --- | --- |
| [User guide](21_user_guide.md) | Search, disk space, file tools, settings and AI clients |
| [Troubleshooting](23_troubleshooting.md) | Common problems and what to do |
| [Known limitations](26_known_limitations.md) | What does not work yet, and what was not tested |
| [Command line reference](18_cli_reference.md) | Commands, output formats and exit codes |
| [Administration](22_admin_guide.md) | Installation, files, backup, upgrade and removal |
| [Security model](25_security_model.md) | What FFinder protects, and what it does not |
| Release notes | [0.8.7](0.8.7.md) · [0.8.6](0.8.6.md) · [0.8.5](0.8.5.md) · [0.8.4](0.8.4.md) · [0.8.3](0.8.3.md) · [0.8.2](0.8.2.md) · [0.8.1](0.8.1.md) · [0.8.0](0.8.0.md) · [0.7.0](0.7.0.md) · [older releases](https://github.com/AndriiLavrekha/FFinder/releases) |

## Change FFinder

Read [Contributing](../CONTRIBUTING.md) first.

| Document | What it explains |
| --- | --- |
| [Unified app shell](35_unified_app_shell.md) | How one program is the window, the icon, the background program and the command line |
| [Folder indexing](20_folder_indexing_fallback.md) | How folders are read, watched and checked |
| [Window reference](19_gui_mvp.md) | How the search window behaves in detail |
| [Pattern search](30_bounded_regex_mode.md) | `regex:` and its limits |
| [Unsafe code policy](16_unsafe_code_policy.md) | Where unsafe Rust is allowed |
| [Clean-room policy](17_clean_room_policy.md) | What must not be copied from other products |
| [Release and distribution](15_release_distribution.md) | How to build, sign and publish a release |
| [Release checklist](24_alpha_release_checklist.md) | What to check before a release |
| [Release notes template](release-notes-template.md) | Start of the notes for a new release |

### How the code is organized

`ffinder.exe` starts in one of several roles. The **service** role reads the drives and owns the index. The **window**, the **command line** and the **MCP server** ask it over a private named pipe and never read the index files.

| Crates in `crates/` | Purpose |
| --- | --- |
| `ffinder-app` | The program: roles, the icon near the clock, startup, updates, file actions and the isolated `extract-worker` |
| `ffinder-gui` | The search window and the file tools |
| `ffinder-cli` | The command line |
| `ffinder-api`, `ffinder-mcp` | The read-only interface and the MCP server for AI clients |
| `ffinder-service-host` | The background program |
| `ipc` | The protocol and the named pipe between them |
| `daemon` | Watching folders and applying changes |
| `folder-index` | Reading folders and exclusion rules |
| `winfs-usn` | The Windows change journal and drives |
| `query-engine` | The search terms, the in-memory index and the order of results |
| `index-store` | The saved index |
| `user-profile` | Settings, saved searches and file lists |
| `core-model` | Basic types that the others share |
| `v1-regression`, `v2-advanced`, `alpha-triage` | Fixed regression checks and early groundwork |

`installer/` holds the MSI definition, and `scripts/` holds the scripts to check, package, sign and install.

## Decisions

An architecture decision record (ADR) says what was decided and why. Use the [template](adr/0000-template.md) for a new one.

| ADR | Decision |
| --- | --- |
| [0001](adr/0001-windows-filesystem-api-boundary.md) | Windows file system calls |
| [0002](adr/0002-windows-service-control-manager-boundary.md) | Windows service manager |
| [0003](adr/0003-windows-folder-watcher-boundary.md) | Folder watcher |
| [0004](adr/0004-shell-integration-security.md) | Explorer menu |
| [0005](adr/0005-tray-session-and-shutdown-boundary.md) | Icon, session, startup and shutdown |
| [0006](adr/0006-private-pipe-ownership.md) | Private named pipe |
| [0007](adr/0007-update-notice-and-release-signing.md) | Updates and the signing key |
| [0008](adr/0008-direct3d-window-drawing.md) | Drawing with Direct3D |
| [0009](adr/0009-change-journal-without-administrator-rights.md) | Change journal without administrator rights |
| [0010](adr/0010-compact-in-memory-index.md) | Compact index in memory |
| [0011](adr/0011-saved-index-with-journal-position.md) | Saved index with journal position |
| [0012](adr/0012-file-actions-boundary.md) | Actions on files |
| [0013](adr/0013-reading-file-contents-on-request.md) | Reading file contents on request |
| [0014](adr/0014-local-file-tools.md) | File tools and recovery |
| [0015](adr/0015-isolated-extraction-and-local-search.md) | Isolated reading of documents, tags and content search |
| [0016](adr/0016-cleanup-similar-photos-and-archives.md) | Cleanup, similar photos and archives |
| [0017](adr/0017-external-providers-and-quick-launcher.md) | Conversions and compact launcher |
| [0018](adr/0018-read-only-api-and-mcp-server.md) | Read-only interface and MCP server |

Earlier project decisions are in the [decision log](13_decision_log.md), with the [questions that were open](14_open_questions.md).

## History

These documents show how FFinder was planned and tested. They describe the state at their date and are not updated. Where they differ from the documents above, the documents above are right.

- **First design:** [project statement](00_project_statement.md), [features](01_feature_inventory.md), [scope](02_product_scope_and_differentiation.md), [architecture](03_architecture_design.md), [technical challenges](04_technical_challenges_and_solutions.md), [roadmap](05_implementation_roadmap.md), [test strategy](06_testing_and_quality_strategy.md), [security and legal](07_security_privacy_legal.md), [backlog](08_backlog_epics_tasks.md), [agent prompt](09_agent_prompt.md), [sources](10_sources_and_research_map.md), [kickoff prompt](11_phase_zero_kickoff_prompt.md), [phase 0 review](12_phase_0_review.md) and [implementation phases](implementation-phases/README.md)
- **Later foundations:** [power features](27_v1_power_features.md), [regression gates](28_v1_performance_regression.md), [issue triage](29_alpha_issue_triage.md), [ReFS](31_refs_capability_hardening.md), [advanced features](32_v2_advanced_foundation.md), [remaining work](33_remaining_work.md) and the [old machine service](legacy-service-administration.md)
- **Test reports:** [first baseline](34_v1_baseline_results.md), [release readiness](36_release_readiness.md), [phase 6](37_phase6_validation.md), [phase 7](38_phase7_qualification.md), [scale](39_index_scalability_and_persistence.md), [crash recovery](40_crash_recovery.md), [local security](41_local_security_and_compatibility.md), [setup speed](42_setup_and_performance.md), [reindexing](43_reindex_and_scale.md), [desktop](44_desktop_qualification.md), [installer readiness](45_installer_readiness.md), [installer lifecycle](46_installer_lifecycle.md), [upgrade and repair](47_upgrade_and_repair.md), [endurance](48_endurance_and_resources.md), [publisher readiness](49_publisher_readiness.md), [live file list](50_live_file_list.md), [0.7.0](51_070_verification.md) and [0.8.0](52_080_verification.md)
- **Plans and designs of single features:** [superpowers/plans](superpowers/plans) and [superpowers/specs](superpowers/specs)
