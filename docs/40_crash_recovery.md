# Phase 11 crash recovery

December 22, 2026 · Windows x64 · private Preview 11

## Local evidence

The workspace verification script passed formatting, strict Clippy and 525 tests. Eleven tests were ignored. Both service crash tests also passed in the optimized build with disposable profiles and private pipes.

| Fault | Observed recovery |
| --- | --- |
| Process exit during write or after staging | The previous committed snapshot survived. Startup removed abandoned staging files. |
| Exit after invalidation or replacement, before commit | Recovery discarded the uncertain snapshot. A completed publish restored the replacement. Repeated recovery agreed. |
| Interrupted clear or disable | Cleanup resumed before restoration. Clear preserved the enabled setting. Disable persisted across restart. |
| Windows sharing violation | A locked superseded snapshot remained invalid. Discarding an emptied second root succeeded while the first was locked. A third root stayed readable. |
| Simulated storage exhaustion | Partial writes never replaced committed data. Live results updated and persistence retried without an extra search generation. |

The service tests forcibly terminated ten child processes per run. Seven stops covered acknowledged folder changes and five rounds of offline edits across two folders initially holding 64 files, including a damaged snapshot. The test compared path inventories and checked for duplicates after convergence. Three more stops interrupted publish, clear and disable with a sharing lock. The test took the folder offline before restart so a fresh scan could not conceal failed cleanup.

The unsigned portable ZIP passed checksum, duplicate host, search, partial coverage, cache invalidation and shutdown checks. A clean Preview 10 → 11 → 10 cycle retained the folder configuration and saved filter byte for byte. The packaging fixture passed ZIP and MSI database assertions. No installer was deployed.

## Reproduce from the workspace

```powershell
powershell.exe -NoProfile -File scripts/verify-rust.ps1
rustup run stable cargo test --locked -p ffinder-index-store folder_cache
rustup run stable cargo test --locked -p ffinder-ipc disk_full_keeps_new_rows_live
rustup run stable cargo test --locked --release -p ffinder-app --test crash_recovery
```

## Limits

These tests simulate process failure and write errors. They do not establish power-loss durability, behavior on a physically full volume, secure deletion, or isolation across Windows accounts. A failed operation can leave private metadata on disk. Keep the internal `.ffinder-clear-pending` and `.ffidx.invalid` markers intact. Follow [cleanup troubleshooting](23_troubleshooting.md#clearing-the-saved-index-fails) before downgrading because older builds may ignore recovery markers.

Release still requires independent security review, clean-machine and two-account checks, extended endurance testing and trusted signing.
