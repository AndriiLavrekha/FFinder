# Phase 19 local endurance and resource use

December 22, 2026 · Preview 18 · Windows 11 Pro build 26300 · AMD Ryzen 9 5900HX · 16 logical processors · 63.4 GiB visible RAM

The extended local check ran the optimized service as a separate child process. Its private named pipe and temporary profile isolated the workload from saved user settings. Caching was explicitly enabled for the test. The client generated the files, submitted queries and checked the results in a different process.

## Workload and results

Nine folders each contained 1,000 static files and 24 changing files. Each cycle renamed half the changing files and replaced the others after the first creation round. Writes varied the byte counts. Three concurrent clients searched for the changed files until every client agreed with a fresh listing of all 216 paths and sizes. Duplicate rows fail immediately. A batch that fails to converge within 30 seconds fails the test.

| Check | Observation |
| --- | ---: |
| Active time | 361.3 s |
| Idle interval without client queries or file edits | 75.0 s |
| Completed cycles | 61 |
| Concurrent client searches | 3,852 |
| Search p95 / p99 / maximum | 38.45 / 44.04 / 132.65 ms |
| Update convergence p95 / maximum | 6.199 / 6.214 s |
| Shutdown | 81 ms |
| Files verified before shutdown and after restart | 9,216 |

Search timing includes named-pipe transport, decoding and building a path-to-size map. It excludes GUI debounce and rendering. Convergence timing starts before writes and includes directory enumeration, three-client checks and 250 ms polling delays. The run exceeded the scheduled five-minute reconciliation interval. This test does not instrument the exact moment each background reconciliation runs.

## Service resources

| Measurement | Active | Idle |
| --- | ---: | ---: |
| CPU time | 16.687 s | 0.078 s |
| Mean CPU as a percentage of one logical processor | 4.62% | 0.10% |
| Sampled handle count | 208–210 | 208 |
| Sampled thread count | 10–13 | 10–12 |
| Peak working set through end of phase | 23.54 MiB | 23.54 MiB |

Private memory averaged 12.71 MiB in cycles 2–11 and 13.07 MiB over the last ten active cycles. The final idle sample recorded 23.15 MiB working set and 14.28 MiB private bytes. Samples were taken at cycle boundaries, then roughly every ten seconds during idle. Windows CPU accounting and sample timing limit the precision of small differences. The last sample precedes full-inventory verification and restart.

## Reproduction and limits

See the [endurance commands](34_v1_baseline_results.md#repeat-the-endurance-check). The extended run used 360 active seconds, 75 idle seconds and 1,000 static files per folder. A shorter repeat completed four additional cycles and 195 searches, verified nine snapshots and checked all 9,216 files again after restart. The final harness restarts pagination when the generation changes between pages. Formatting, strict Clippy, 537 active workspace tests and release packaging checks passed. Eleven workspace tests were ignored by default.

This run exercises the actual service and cached restart under repeated changes. It cannot rule out slow leaks or establish reliability on full disks, large trees, multiple physical drives, sleep and resume, or a full working day. The eight-hour run remains a separate release gate. The production binary did not change in this phase.
