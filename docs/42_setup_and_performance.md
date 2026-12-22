# Phase 13 setup and local performance

December 22, 2026 · Windows x64 · private Preview 13

## Scope

[First-run setup](21_user_guide.md#choose-drives-and-exclusions) appears in the interactive app after the service returns an empty list. A background service cannot present a tutorial in the user's desktop session. Fixed drives are preselected for an empty profile. Removable drives are optional. Reviewing the choices does not start scans. Existing users can open setup in Settings.

The scanner can now continue after unreadable subfolders, with partial coverage shown in Diagnostics. Exclusions apply before descent and survive restart. Case-sensitive snapshots from earlier Windows builds are ignored for locations with exclusions. Use matching app and service builds.

## Results

The optimized service ran against disposable files under the current account. The times below include local named-pipe requests. They exclude GUI debounce, drawing and the time to create the files.

| Measurement | Result |
| --- | ---: |
| Initial search across 100,000 files | 1,990 ms |
| Warm p95, 50 searches | 16.25 ms |
| Search p95 during refresh | 16.48 ms |
| Rename visible | 3,242 ms |
| 100,001st file | Searchable |
| Shutdown | 39 ms |
| Cached search on restart | 435 ms |
| Offline change visible after restart | 2,854 ms |

The nine-folder stress test completed 13 cycles and 816 searches in 78.55 seconds. Worst convergence was 6,277 ms. Sampled working set moved from 12.96 to 13.52 MiB. Two samples cannot establish long-term memory stability.

## Reproduction

```powershell
powershell.exe -NoProfile -File scripts/verify-rust.ps1 -TargetDir target/phase13-check
powershell.exe -NoProfile -File scripts/test-folder-endurance.ps1 -Seconds 75
rustup run stable cargo test --release --locked -p ffinder-service-host --test folder_baseline -- --ignored --nocapture
rustup run stable cargo test --release --locked -p ffinder-app --test crash_recovery
```

The service integration test submits invalid and overlapping batches, verifies no partial save, then checks two valid folders with mixed-case name and extension exclusions before and after restart. A separate local package check denied listing a temporary subdirectory. Its sibling file remained searchable, the hidden file was absent and no complete snapshot was saved. Restoring access and rebuilding returned both files.

## Remaining checks

No personal disks were enrolled. These synthetic checks do not measure a full system drive, multiple physical drives, media replacement, sustained overnight load or another Windows account. Physical display, keyboard and screen reader testing remain open. The previous security, signing and deployment gates still apply.
