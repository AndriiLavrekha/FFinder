# 0.7.0 local qualification

Measurements taken on 26 December 2026 on a Windows development host. See the [release notes](0.7.0.md) and [implementation plan](superpowers/plans/2026-12-26-ffinder-0.7.0.md).

## Search

Run from the root using the stable MSVC toolchain.

```powershell
$env:CARGO_TARGET_DIR = "target/stable-msvc"
$env:FFINDER_BENCH_ENTRIES = "2000000"
rustup run stable cargo test --release -p ffinder-query-engine --test large_index -- --ignored --nocapture --test-threads=1
```

All three opt-in tests passed. Times below are from one run with two million synthetic rows. They exclude transport, typing delay and drawing. The comparison for refinement uses identical queries in reverse order to prevent reuse. Each result must equal its counterpart.

| Operation | Measured time |
| --- | ---: |
| Five successive refinements, median of seven sequences | 18.6 ms |
| Same five evaluated without refinement | 82.5 ms |
| Selective searches, 95th percentile | 52.0 ms |
| First page ranked for `r` | 51 ms |
| First page ranked for `report 1` | 110 ms |
| Deep page by relevance | 83 ms |
| Misspelling corrected to `report` | 245 ms |
| Restore a 117,034,140 byte snapshot | 1,145 ms |

An earlier 0.6.3 baseline on the same host measured 169 ms for `r` and 295 ms for `report 1`. Machine load varied substantially between runs. Under concurrent development workloads the new build also saw 179 ms and 307 ms respectively. The 100 ms goal does not hold for all searches. Selective single-term refinements benefit most. The test estimates 125,336,479 bytes retained by the index. This excludes temporary allocations and UI memory. Peak process memory during startup has not been measured again.

## Concurrent edits

```powershell
$env:FFINDER_SOAK_SECONDS = "420"
$env:FFINDER_IDLE_SECONDS = "45"
$env:FFINDER_STATIC_FILES = "1000"
rustup run stable cargo test --release -p ffinder-app --test folder_endurance -- --ignored --nocapture --test-threads=1
```

On an isolated profile, three clients issued 2,952 searches through 315 edit cycles. The 95th percentile was 64.4 ms, the 99th was 126.9 ms, and the maximum was 274.3 ms. The slowest batch took 8.9 seconds to converge. Shutdown took 20 ms. All 9,216 files across nine locations were verified before shutdown and after restart. The run included other builds and predates the final review fixes.

## What remains unverified

The startup, Explorer and Windows Installer checks exercise the registration logic, package database and quoting. They do not prove a live upgrade or physical sign-in. The scheduler has tests for a large time jump. Sleep and resume, a cold boot, eight-hour endurance, multiple real Windows users, physical drag and clipboard checks, human security review and Authenticode signing remain outstanding. A rare drag stall was not reproduced. Layout changes now save in the background after a pause.
