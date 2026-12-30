# 0.8.0 local qualification

Measurements taken on 30 December 2026 on a Windows development host with other programs running. The timings predate the 0.8.0 package. See the [release notes](0.8.0.md), the [plan's performance decision](superpowers/plans/2026-12-28-file-tools.md#release-and-safety-gates) and the [0.7.0 measurements](51_070_verification.md).

## Method

Release builds of `826bcdf` and the 0.7.0 baseline `103b661`, same toolchain (Rust 1.96.0) and identical test sources. After one discarded warm-up each, five trials per version ran in alternating order. No file tool was active. Values are medians of the five trials.

- Engine: `large_index` with `FFINDER_BENCH_ENTRIES=2000000`.
- Service: `folder_endurance` with 60 s of edits, 20 s idle and 1,000 static files in each of nine locations. Private bytes were sampled once per second from the service process.

All 24 runs passed.

## Results

| Measurement | 0.7.0 | Current | Change |
| --- | ---: | ---: | ---: |
| Selective searches, 95th percentile | 62.3 ms | 68.2 ms | +9.4% |
| Five successive refinements | 26.6 ms | 29.1 ms | +9.4% |
| Same five without refinement | 118.8 ms | 123.1 ms | +3.6% |
| First page ranked for `r` | 82 ms | 79 ms | −3.7% |
| First page ranked for `report 1` | 175 ms | 175 ms | 0% |
| Misspelling corrected to `report` | 387 ms | 363 ms | −6.2% |
| Restore a 117,034,140 byte snapshot | 1,217 ms | 1,216 ms | 0% |
| Service search over the pipe, 95th percentile | 21.9 ms | 21.9 ms | +0.2% |
| Service search over the pipe, 99th percentile | 22.2 ms | 22.3 ms | +0.7% |
| Service private bytes, idle | 5.99 MB | 6.15 MB | +2.7% |
| Service private bytes, peak | 6.78 MB | 6.89 MB | +1.6% |

Nothing measured crosses the plan's limits: 10% or 10 ms for timings, whichever is larger, and 10% for idle memory.

The selective search result is worth watching. Its ranges do not overlap (61.5 to 64.5 ms against 65.9 to 73.3 ms), so the 6 ms look real. The engine's evaluation code is unchanged since 0.7.0, which added only the client-side query splitter. Compiler layout is a possible cause and was not confirmed.

The executable grew from 14.6 MB to 19.7 MB.

## Tray

The ignored test `native_tray_recovers_its_own_icon_and_routes_a_click` passed in an interactive session. It covers icon recovery, a click, and registering, receiving, contesting and releasing the shortcut. Messages were posted by the test, not made with a physical mouse or keyboard.

## Not measured

Window input delay, UI process memory, searches while a file tool is running, and peak memory at startup. Ranked, broad and corrected queries have one sample per trial, below the 100 the plan asks for. The eight-hour run, suspend and resume, a second Windows account and the physical checks in [known limitations](26_known_limitations.md) remain open.
