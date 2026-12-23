# Phase 10 — folder indexing and persistence

Local Windows evidence, 2026-12-22. Baseline commit `8dccf76` preserves Preview 9. The Preview 10 ZIP is unsigned and intended for private testing.

## What changes for users

- Standard local Windows profiles cache search data by default. **Settings → Faster start** displays the actual location. **Clear saved files** removes the saved indexes. **Disable and clear** also persists an opt-out outside the disposable directory. This does not remove source files or configured folders.
- When the service is stopped, `ffinder admin cache enable`, `disable` and `clear` manage the default configuration. `ffinder admin cache status` is read-only. Use Settings for a running host. Active indexing can temporarily prevent changes.
- Old search rows can appear before startup checks finish. Use Diagnostics to check each folder. A stale snapshot is provisional, and searches can show files renamed or deleted while the service was stopped.
- The limit is now 20 million entries per root, subject to depth 64 and an aggregate estimated index budget of 768 MiB. The working set can exceed the estimate while replacing a snapshot or serving older readers. A 512 MiB cap applies to each serialized snapshot.

## Implementation and recovery

[QueryEngine](../crates/query-engine/src/lib.rs) partitions documents by source, stores each distinct name and folder once within each partition ([ADR 0010](adr/0010-compact-in-memory-index.md)) and shares untouched partitions across immutable generations. This avoids rebuilding unrelated folders. A normal unchanged scan preserves generation and result order. Explicit rebuilds, and the first scan after restoring a root without a change journal, build the partition again. Search paging spans partitions. Service generation numbering starts from wall-clock microseconds, so it is not a guaranteed unique epoch if the system clock moves backward.

[Folder snapshots](../crates/query-engine/src/folder_snapshot.rs) contain a version identifier, canonical root configuration and rules, distinct names, folders, row metadata, the journal position and a corruption checksum. A second, smaller file holds the changes since then ([ADR 0011](adr/0011-saved-index-with-journal-position.md)). The checksum does not authenticate data. Restore validates the configuration, paths, lengths and bounds before publishing. The [store](../crates/index-store/src/folder_cache.rs) stages and flushes data beside the destination. Publication follows the service's generation check. Staging holds the settings lock through completion. Startup removes owned abandoned staging files. Missing or invalid snapshots defer live scans until other warm restores have been attempted.

The [host](../crates/ffinder-service-host/src/lib.rs) checks Windows known folders and directory redirection on startup. A default policy is distinct from explicit opt-in. The durable `.cache-policy` file is stored next to the root settings. A malformed policy prevents silent cleanup claims. Review the [admin guide](22_admin_guide.md) before recovery. The cache is unencrypted and depends on profile permissions.

## Measurements

Windows 11 Pro, Ryzen 9 5900HX. These are individual runs, not guarantees. The final live benchmark overlapped a short churn run. The profile policy was hardened afterward, with the same explicit cache setting used by the benchmark.

| Workload | Observation |
| --- | ---: |
| 100,000 temporary files, first result from startup | 2,527 ms |
| Restart with 100,001 files, first cached result | 306 ms |
| Rename made offline visible after restart | 2,325 ms |
| Warm / during-refresh search p95 including IPC | 16.109 / 16.002 ms |
| Live rename visible | 3,879 ms |
| 500,000 synthetic rows, build / peak test-process working set | 2.417 s / 226.3 MiB |
| 1,000,000 synthetic rows, build / peak test-process working set | 5.188 s / 432.0 MiB |
| 1,000,000 synthetic rows, 50 selective queries p95 / last-page query | 101 µs / 69 ms |
| Two synthetic long-path roots, 500,000 rows, restore / replace one root | 1.244 s / 3.912 s |
| Long-path process peak with old and replacement generations | 522.1 MiB |

The large synthetic tests run in memory without filesystem or IPC time. PeakWorkingSet64 was sampled at 50 ms intervals. The live test checked entry 100,001 was searchable and coverage was complete. The short stress test completed 13 cycles and 837 searches with three clients. All 216 paths across nine folders agreed at each convergence checkpoint. Worst convergence was 6.201 seconds.

## Reproduction

Run in a dedicated PowerShell session with the stable MSVC toolchain. The filesystem baseline creates and cleans up 100,001 temporary files. Use sufficient free space and memory.

```powershell
$env:CARGO_TARGET_DIR = "target/stable-msvc"
$env:RUSTC = (& rustup which rustc).Trim()
rustup run stable cargo test --release --locked -p ffinder-service-host --test folder_baseline -- --ignored --nocapture
foreach ($size in 500000, 1000000) {
    $env:FFINDER_BENCH_ENTRIES = "$size"
    rustup run stable cargo test --release --locked -p ffinder-query-engine --test large_index large_folder_index -- --ignored --nocapture
}
rustup run stable cargo test --release --locked -p ffinder-query-engine --test large_index long_path_restart -- --ignored --nocapture
powershell.exe -NoProfile -File .\scripts\test-folder-endurance.ps1 -Seconds 75
```

## Acceptance and limits

Formatting, strict Clippy and 518 default tests passed. Eleven tests were ignored by default. Separate tests exercised the large indexes and the short live workloads. The extracted ZIP passed duplicate-host protection, snapshot creation, UTC filtering, partial-scan invalidation, folder removal and clean shutdown. Preview 9 → 10 → 9 retained the same settings and saved filter. The opt-out survived deletion of the cache directory and service restart.

File edits now update single rows, and folder changes read only that folder. One million real files, power-loss fault injection, a full endurance run, independent human review, signing and clean-machine testing remain open. No VM or overnight run was started.

ZIP SHA-256 for `FFinder-0.0.0-private-preview.10-windows-x64.zip` is `c51a56e9d9efc7eeca8980b4e321327d29f5ba7fb6446bf12ade3cb065932820`.
