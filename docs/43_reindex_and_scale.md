# Phase 14 reindex and scale checks

December 22, 2026 · Windows x64 · private Preview 14

## Reindex

[Settings → Rescan all](21_user_guide.md#index-status-and-rescans) requests the current location list and sends one forced rebuild per location in order. The existing control worker waits for each reply while search runs independently. The GUI reports progress, continues after individual errors and refreshes service status at the end. Keep the app running because exiting the tray stops issuing remaining requests.

Publication is per location. A successful scan replaces live rows, including file metadata, and refreshes an enabled snapshot. Empty locations discard their old snapshots. Partial coverage, offline locations and cache failures warrant attention. A failed traversal can retain old results. Reindex does not delete source files, reset preferences or purge unrelated files.

## Local verification

- Formatting, strict Clippy and 534 tests passed. Eleven opted-in or environment-specific tests were ignored in the default run.
- Headless GUI tests verified the button's accessibility name, a fresh root list, duplicate-start prevention, forced requests in sequence, continuation after an error and partial coverage, and the final refresh.
- Four optimized service integration tests passed. The new two-location test deleted the only file in one location and renamed and resized the file in another. It verified the live results, remaining snapshot contents and results after restart.
- The extracted ZIP passed hash, access-denial, recovery, deletion, rename and shutdown checks. The smoke check used the same forced rebuild operation via CLI. Physical GUI testing remains open.

## Scaling measurements

Rows now use compact path strings and derive ordinary names and extensions from the normalized path. An explicitly different name remains searchable. The 2,000,000-entry short-path fixture went from 887,000,000 to 750,000,000 estimated scan bytes, under the unchanged 768 MiB shared budget. The entry ceiling is now two million per location. The depth limit remains 64.

| Optimized synthetic measurement | Result |
| --- | ---: |
| Two-million-row build including row creation | 14.47 s |
| Estimated retained index | 602,077,235 bytes |
| Selective engine query p95 over 50 searches | 334 µs |
| Last-page query across two million matches | 493 ms |
| Snapshot size | 414,937,804 bytes |
| Restore from in-memory snapshot bytes | 5.90 s |
| Two long-path roots, 500,000 total rows, restore | 1.93 s |
| Replace one 250,000-row long-path root | 5.52 s |

These figures exclude filesystem enumeration, pipe transport and GUI rendering. Estimates exclude temporary allocations and old generations held by active searches. Long paths, large indexes and the 512 MiB snapshot limit can reduce coverage or prevent caching. Physical multi-drive performance and sustained memory use remain unverified.

```powershell
$env:FFINDER_BENCH_ENTRIES = '2000000'
rustup run stable cargo test --release --locked -p ffinder-query-engine --test large_index -- --ignored --nocapture --test-threads=1
rustup run stable cargo test --release --locked -p ffinder-app --test crash_recovery
```
