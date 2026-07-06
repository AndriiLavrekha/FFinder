# Phase 03 Benchmark Baseline

Status: initial synthetic baseline

Date: 2026-07-03

## Method

The initial Phase 03 benchmark harness is dependency-free and synthetic. It is intended to keep query behavior measurable before real indexing and service integration exist.

Harness API:

- `ffinder_query_engine::synthetic_corpus("small")`
- `ffinder_query_engine::synthetic_corpus("medium")`
- `ffinder_query_engine::synthetic_corpus("large")`
- `ffinder_query_engine::benchmark_synthetic_corpus(...)`
- `ffinder_query_engine::v1_query_benchmark_reports()`

Sample query:

```text
file ext:txt type:file
```

Verification command:

```powershell
rtk powershell -NoProfile -ExecutionPolicy Bypass -Command '$env:RUSTC=(rustup which rustc); $env:RUSTDOC=(rustup which rustdoc); rustup run stable cargo test --target-dir target/stable-msvc -p ffinder-query-engine'
```

## Corpus Sizes

| Corpus | Documents | Purpose |
| --- | ---: | --- |
| small | 16 | parser/evaluator smoke and debug fixtures |
| medium | 256 | cancellation and paging fixtures |
| large | 4096 | initial large synthetic corpus |

## Baseline Result

The current harness records:

- corpus name;
- document count;
- sample query text;
- matched document count.
- evaluated document count;
- maximum evaluated document budget for V1 gates.

Timing and memory measurements are deferred until the query engine has stable benchmark commands or Criterion-style benches. The current baseline is sufficient for Phase 03 acceptance because it provides repeatable synthetic corpus data and a tested benchmark-report API without introducing new dependencies.

Phase 10 adds deterministic operation-count gates in [`../28_v1_performance_regression.md`](../28_v1_performance_regression.md).
