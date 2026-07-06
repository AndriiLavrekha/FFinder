# V1 Performance Regression Gates

Status: Phase 10 initial regression gate

This document records the first V1 performance/reliability regression gate. It is intentionally deterministic and dependency-free: it counts query-engine work on fixed synthetic corpora rather than using wall-clock timings.

## Query Engine Gate

Implemented in `ffinder-query-engine`:

- `evaluate_query_with_metrics(...)`
- `QueryEvaluationMetrics`
- `benchmark_synthetic_corpus_with_budget(...)`
- `v1_query_benchmark_reports()`
- `v1_regex_benchmark_reports()`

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

## Verification

Focused verification:

```powershell
rtk powershell -NoProfile -Command '$env:RUSTC = ''C:\Users\user\.rustup\toolchains\stable-x86_64-pc-windows-msvc\bin\rustc.exe''; $env:RUSTDOC = ''C:\Users\user\.rustup\toolchains\stable-x86_64-pc-windows-msvc\bin\rustdoc.exe''; $env:CARGO_TARGET_DIR = ''target/stable-msvc''; & ''C:\Users\user\.rustup\toolchains\stable-x86_64-pc-windows-msvc\bin\cargo.exe'' test -p ffinder-query-engine'
```

Full release verification still uses:

```powershell
rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1
```
