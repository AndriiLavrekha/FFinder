# V1 Performance Regression Gates

Status: Phase 10 deterministic regression gate

This document records the deterministic V1 performance/reliability regression gate. It counts query-engine work on fixed synthetic corpora and validates project-owned local file formats rather than using wall-clock timings.

## Query Engine Gate

Implemented in `ffinder-query-engine`:

- `evaluate_query_with_metrics(...)`
- `QueryEvaluationMetrics`
- `benchmark_synthetic_corpus_with_budget(...)`
- `v1_query_benchmark_reports()`
- `v1_regex_benchmark_reports()`

Wrapped for release-readiness use in `ffinder-v1-regression`:

- `run_v1_regression_suite()`
- `V1RegressionSuiteReport`
- `RegressionGateReport`

Exposed through the local no-IPC CLI command:

```powershell
ffinder v1-regression check --output json
```

The current V1 gate uses the existing sample query:

```text
file ext:txt type:file
```

The bounded regex gate uses:

```text
regex:"^file-[0-9]+\.txt$" type:file
```

## Budgets

| Corpus | Documents | Maximum evaluated documents |
| --- | ---: | ---: |
| small | 16 | 16 |
| medium | 256 | 256 |
| large | 4096 | 4096 |

These are operation-count budgets, not latency claims. They prove the harness catches accidental increases in evaluated-document work for the current synthetic query shapes, including bounded regex. Wall-clock latency, memory budgets, and real hardware baselines remain later V1 work.

Regex budgets stay paired with the 128-byte pattern cap and cancellation coverage.

## Hardware Baseline Capture

`scripts/measure-v1-baseline.ps1` captures named-hardware evidence around the deterministic V1 regression suite and writes `v1-baseline.json` plus `v1-baseline.md`.

Example:

```powershell
rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\measure-v1-baseline.ps1 -HardwareName "dev-workstation-01"
```

The capture harness pins Rust compiler/documentation paths through `rustup which`, uses an isolated `target/v1-baseline-msvc` Cargo directory by default, and records hardware name, UTC timestamp, best-effort OS/CPU/memory metadata, plus the embedded V1 regression report. It is evidence collection only; wall-clock and memory gates remain deferred until representative results are reviewed in [`34_v1_baseline_results.md`](34_v1_baseline_results.md).

## Local Format Gates

The V1 regression suite also checks:

- `profile-format-roundtrip`: project-owned user-profile schema v1 roundtrips history, saved filters, and bookmarks.
- `file-list-format-roundtrip`: project-owned file-list schema v1 roundtrips exported path rows and source labels.

These gates are intentionally local. They do not read user profile files, contact the service, start scans, or mutate index state.

## Current Limits

This scaffold does not replace full release verification. Deferred or external checks still include:

- wall-clock latency and memory baselines on named hardware;
- live ReFS smoke verification on suitable volumes;
- live filesystem/index replay smoke tests;
- installer/MSI install, upgrade, and uninstall tests;
- alpha issue-specific regression tests after real issues are triaged.

## Verification

Focused verification:

```powershell
rtk powershell -NoProfile -Command '$env:RUSTC = ''C:\Users\user\.rustup\toolchains\stable-x86_64-pc-windows-msvc\bin\rustc.exe''; $env:RUSTDOC = ''C:\Users\user\.rustup\toolchains\stable-x86_64-pc-windows-msvc\bin\rustdoc.exe''; $env:CARGO_TARGET_DIR = ''target/stable-msvc''; & ''C:\Users\user\.rustup\toolchains\stable-x86_64-pc-windows-msvc\bin\cargo.exe'' test -p ffinder-query-engine'
rtk powershell -NoProfile -Command '$env:RUSTC = ''C:\Users\user\.rustup\toolchains\stable-x86_64-pc-windows-msvc\bin\rustc.exe''; $env:RUSTDOC = ''C:\Users\user\.rustup\toolchains\stable-x86_64-pc-windows-msvc\bin\rustdoc.exe''; $env:CARGO_TARGET_DIR = ''target/stable-msvc''; & ''C:\Users\user\.rustup\toolchains\stable-x86_64-pc-windows-msvc\bin\cargo.exe'' test -p ffinder-v1-regression'
```

Full release verification still uses:

```powershell
rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1
```
