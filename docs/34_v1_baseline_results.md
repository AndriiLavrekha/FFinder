# V1 Baseline Results

Status: deterministic gates and two local timed runs recorded. Release thresholds remain under review.

Use `scripts/measure-v1-baseline.ps1` to capture named-hardware evidence for the deterministic V1 regression suite.

Example:

```powershell
rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\measure-v1-baseline.ps1 -HardwareName "dev-workstation-01"
```

The script writes:

- `v1-baseline.json`: machine metadata plus the embedded `ffinder v1-regression check --output json` report.
- `v1-baseline.md`: a short human-readable summary for release notes or manual review.

## Captured Evidence

| Field | Value |
| --- | --- |
| Captured UTC | 2026-07-10T03:48:33.0368615Z |
| Hardware | ASUS ROG Strix G713QM / Ryzen 9 5900HX / 64 GiB |
| OS | Microsoft Windows 11 Pro 10.0.26200 |
| CPU | AMD Ryzen 9 5900HX with Radeon Graphics |
| Memory | 64,943 MiB reported by CIM |
| Capture mode | `live-v1-regression-cli` |
| Result | all four deterministic V1 regression gates passed |

The captured gates were query budget, regex budget, profile-format roundtrip, and file-list-format roundtrip. This confirms the local harness on the named machine; it does not establish wall-clock latency or memory consumption budgets.

No performance release gate has been accepted yet. Do not turn this machine's metadata or deterministic gate result into wall-clock or memory thresholds until representative workload measurements are reviewed.

## Windows folder service baseline, 2026-12-21

Run from the repository root with the stable MSVC toolchain. This opt-in test creates and cleans up 100,000 empty temporary files. Use a local disk with available space.

```powershell
$env:CARGO_TARGET_DIR = "target/stable-msvc"
$env:RUSTC = (& rustup which rustc).Trim()
rustup run stable cargo test --release -p ffinder-service-host --test folder_baseline -- --ignored --nocapture
```

Measured on Windows 11 Pro, AMD Ryzen 9 5900HX, 64 GiB class machine. The optimized [test harness](../crates/ffinder-service-host/tests/folder_baseline.rs) uses a real Windows watcher, production reconciliation settings and local named pipes in one test process. Search latency includes IPC and excludes GUI drawing. The fixture is one flat folder. The stopwatch starts after file creation. The initial scan is observed through polling. Each run issues 50 warm single-match searches, renames one file and repeats searches while waiting for the new name. The old name must disappear.

| Metric | First run | After query and index disposal changes |
| --- | ---: | ---: |
| First status | 11 ms | 11 ms |
| Initial file searchable | 2,124 ms | 1,889 ms |
| Warm p95 | 32.001 ms | 16.050 ms |
| During refresh p95 | 218.483 ms | 16.100 ms |
| Rename visible | 3,340 ms | 3,978 ms |
| Stop and join | 224 ms | 286 ms |
| Peak working set of test process | 359.1 MiB | 356.5 MiB |

Nearest-rank p95 during refresh used 16 and 32 samples respectively. The first p95 is the slowest sample. Windows PeakWorkingSet64 was sampled using Get-Process on the folder_baseline test process every 250 ms. Measurements include fixture and client overhead. Workspace verification overlapped part of the second run. Each run has only one rename and stop sample. Hardware load and the two-second tick phase affect timing. These results do not demonstrate sustained memory stability, broader workload latency, or a release guarantee.

### Raw observations

```text
status_ms=11
initial_index_ms=2124
warm_us=[30853, 31304, 31529, 31672, 31244, 31588, 30889, 30773, 30998, 30834, 30897, 30865, 31469, 30845, 30495, 31511, 31564, 32001, 31138, 30997, 31192, 30132, 32114, 31155, 45439, 31160, 31140, 29509, 30354, 31686, 31178, 30885, 30817, 30332, 31275, 31487, 31269, 31242, 30801, 30785, 30777, 31388, 30338, 31026, 30619, 31172, 30356, 31223, 31216, 31111]
warm_p95_us=32001
rename_visible_ms=3340
refresh_search_us=[30555, 30515, 31809, 47226, 46790, 46116, 31558, 30375, 31358, 31881, 30994, 30443, 31667, 30090, 31033, 218483]
refresh_p95_us=218483
stop_ms=224

status_ms=11
initial_index_ms=1889
warm_us=[15240, 15212, 15981, 15304, 15025, 14773, 15986, 15731, 14868, 15159, 16050, 15129, 15531, 15725, 15973, 16043, 16020, 15318, 15511, 15459, 15536, 15622, 15581, 15864, 15810, 15474, 14829, 15590, 16092, 15134, 15875, 15345, 15542, 15723, 14671, 16050, 15148, 15252, 14864, 15277, 15843, 16228, 14740, 15473, 15431, 15176, 15384, 15697, 15670, 15797]
warm_p95_us=16050
rename_visible_ms=3978
refresh_search_us=[16574, 14972, 15737, 15272, 16100, 15770, 15050, 15304, 15385, 15268, 15484, 15582, 15518, 15786, 15516, 16015, 15785, 15088, 14827, 15038, 15630, 16049, 15416, 15264, 14927, 15093, 15698, 15400, 15315, 15659, 15796, 15546]
refresh_p95_us=16100
stop_ms=286
```

## Phase 4 memory and churn checks, 2026-12-21

On the same Windows machine, the 100,000-file harness measured a peak working set of 200,314,880 bytes (191.0 MiB), about 46% below the preceding 356.5 MiB measurement. This run followed the posting-list and query allocation changes and preceded the persistent health checkpoint and tray changes. Timing varies between runs. First indexed results took 2.521 s, up from 1.889 s. Warm search p95 was 16.061 ms, refresh search p95 was 16.063 ms, one rename took 2.608 s to appear and stop took 56 ms. The harness includes the host and client in one process.

### Repeat the endurance check

Run from the repository root in PowerShell. The examples cover a short check, the Phase 19 extended check, and a separate eight-hour run. The script runs in the foreground. Keep Windows awake and leave the session open.

```powershell
powershell.exe -NoProfile -File .\scripts\test-folder-endurance.ps1 -Seconds 75
powershell.exe -NoProfile -File .\scripts\test-folder-endurance.ps1 -Seconds 360 -IdleSeconds 75 -StaticFilesPerRoot 1000
powershell.exe -NoProfile -File .\scripts\test-folder-endurance.ps1 -Seconds 28800 -IdleSeconds 600 -StaticFilesPerRoot 1000
```

The [script](../scripts/test-folder-endurance.ps1) runs the [endurance test](../crates/ffinder-app/tests/folder_endurance.rs) against a separate optimized FFinder process with a private named pipe, a temporary profile, caching enabled and nine local folders. Three concurrent clients must agree with the changed files' paths and byte counts within 30 seconds of each batch. Each cycle includes creates, rewrites, renames or replacements. The runner finishes the current cycle before the idle interval. It checks the full inventory, shuts down, verifies one snapshot per folder, restarts and checks the inventory again.

The log in `artifacts/endurance/` records the service process's cumulative CPU time, working set, peak working set, private bytes, thread count and open handles. The CPU percentage for each interval is relative to one logical processor. The final percentile summary covers the three clients' concurrent requests, including IPC and result checks. Full-inventory checks are separate. Historical Phase 4 numbers below include the client and host in one process. See the [Phase 19 measurements](48_endurance_and_resources.md) for the new method.

The first short test exposed extra separators in Windows drive paths. After correction, the 75-second run completed 13 cycles and 798 client searches with all 216 paths matching at every convergence checkpoint. Worst convergence was 6.237 s. Shutdown took 357 ms. A separate 10-second wrapper verification completed two cycles and recorded memory samples. No overnight run was started. This comparison covers filenames and paths, not file contents.

### Phase 4 raw observations

```text
status_ms=11
initial_index_ms=2521
warm_us=[15368, 15452, 15966, 15066, 14923, 16019, 16019, 15483, 15560, 15332, 15537, 15291, 15497, 16061, 14871, 15822, 16068, 15983, 15031, 16107, 15312, 15216, 15732, 15624, 15536, 15202, 15798, 14987, 14743, 15083, 15633, 15514, 15750, 14959, 15646, 15740, 14683, 15510, 15552, 15042, 15806, 15809, 15120, 15305, 15618, 15008, 15615, 15559, 15018, 15797]
warm_p95_us=16061
rename_visible_ms=2608
refresh_search_us=[15232, 15509, 15268, 14915, 15310, 15941, 15665, 15017, 15831, 16063, 15395, 15526, 15055, 15861, 15698, 15359, 16074, 15279, 15623, 16009, 15255]
refresh_p95_us=16063
stop_ms=56
cycle=1 elapsed_s=6 convergence_ms=6140 rows=216 client_searches=66
cycle=2 elapsed_s=12 convergence_ms=6181 rows=216 client_searches=132
cycle=3 elapsed_s=18 convergence_ms=5969 rows=216 client_searches=192
cycle=4 elapsed_s=24 convergence_ms=5941 rows=216 client_searches=240
cycle=5 elapsed_s=30 convergence_ms=6158 rows=216 client_searches=297
cycle=6 elapsed_s=36 convergence_ms=6045 rows=216 client_searches=360
cycle=7 elapsed_s=42 convergence_ms=5788 rows=216 client_searches=420
cycle=8 elapsed_s=48 convergence_ms=6090 rows=216 client_searches=483
cycle=9 elapsed_s=54 convergence_ms=6237 rows=216 client_searches=549
cycle=10 elapsed_s=60 convergence_ms=6019 rows=216 client_searches=612
cycle=11 elapsed_s=66 convergence_ms=6149 rows=216 client_searches=672
cycle=12 elapsed_s=72 convergence_ms=5792 rows=216 client_searches=732
cycle=13 elapsed_s=78 convergence_ms=6125 rows=216 client_searches=798
cycles=13 worst_ms=6237 stop_ms=357 searches=798
```

## Event-driven search and incremental file edits

Measured on 2026-12-23 with the same 100,000-file harness. The before column is one run. The after column gives the range of two runs, or of ten renames for edits after startup.

| Metric | Before | After |
|---|---:|---:|
| Warm search p95 | 16.259 ms | 0.323 to 0.328 ms |
| Search p95 during a full scan | 15.968 ms | 0.358 to 0.389 ms |
| Rename visible, during the startup catch-up scan | 2,995 ms | 2,024 to 2,830 ms |
| Rename visible, after startup | not measured separately | 182 to 226 ms |

None of the renames after startup caused a full scan. A rename right after startup still waits for the watcher's one-time catch-up scan.

## Incremental folder changes

Measured on 2026-12-23 with the same harness, one run each. The times start when the change on disk has finished.

| Change next to 100,000 indexed files | Before | After |
|---|---:|---:|
| 20,000 files in 2,000 new folders | 4,980 ms | 898 ms |
| Rename the folder that holds them | 2,981 ms | 1,265 ms |
| Delete it | 4,226 ms | 175 ms |

Each change caused a full scan before and none after.
