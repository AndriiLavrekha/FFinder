# Task 10 Task 4 Report: Named-Hardware Evidence Closeout

Date: 2026-08-23  
Worktree: `D:\depot\FFinder\.worktrees\task10-quality-baselines`  
Branch: `task10-quality-baselines`

## Required verification

All required gates exited `0`.

```powershell
rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\test-v1-baseline.ps1
```

Output ended with `v1 baseline capture test passed`; it exercised supplied-report, no-probe, invalid-probe, deterministic-only, measured, and failed-measurement artifact cases.

```powershell
rtk cargo fmt --all -- --check
rtk git diff --check
```

Both commands produced no output and exited `0`.

```powershell
rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1
```

Output pinned `RUSTC` and `RUSTDOC` to `C:\Users\user\.rustup\toolchains\stable-x86_64-pc-windows-msvc\bin\` and `CARGO_TARGET_DIR=target/stable-msvc`; all test suites completed with exit `0`. The run included the manual Windows tests as ignored, not failures.

## Capture command and outputs

The requested release executable was initially absent. A release build was produced only to satisfy the prescribed evidence command, using explicit rustup-stable MSVC `RUSTC`/`RUSTDOC` process variables and `CARGO_TARGET_DIR=target/stable-msvc`; it completed in 43.01 seconds. The first build attempt instead used the PATH-first GNU compiler and failed to link because `libpthread.a` was absent; a second exposed stale Rust 1.93 release artifacts against Rust 1.96. After cleaning only `target/stable-msvc` release artifacts, the explicit MSVC build succeeded. These setup failures did not affect any required repository gate.

```powershell
rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\measure-v1-baseline.ps1 -HardwareName "ASUS-ROG-Strix-G713QM-Ryzen-9-5900HX" -FfinderExePath .\target\stable-msvc\release\ffinder.exe -OutputDir .\artifacts\v1-baseline\2026-08-23
```

Output:

```text
baseline_json=D:\depot\FFinder\.worktrees\task10-quality-baselines\.\artifacts\v1-baseline\2026-08-23\v1-baseline.json
baseline_markdown=D:\depot\FFinder\.worktrees\task10-quality-baselines\.\artifacts\v1-baseline\2026-08-23\v1-baseline.md
```

Artifacts:

- `artifacts/v1-baseline/2026-08-23/v1-baseline.json`
- `artifacts/v1-baseline/2026-08-23/v1-baseline.md`

SHA-256:

- JSON: `6D8B1B4D548B36C97D76C9463E2DBF43B416F12E1178F865F630A34772FEE489`
- Markdown: `E7468DCF74001FAF3A3DC14359451F0D52562C7B720B626EE95FBFF465F02688`

## Raw-evidence review

JSON records schema, timestamp, named hardware, Windows/CPU/memory metadata, raw memory samples, units, sample counts, all five measurement phases, and the four deterministic gates.

- Deterministic: all four gates passed.
- Startup: `failed`, exit `3`, `service_unavailable`, zero timing samples.
- Query: `failed`, exit `3`, `service_unavailable`, zero timing samples.
- Memory: `measured`, 68 samples, 8.57 MiB peak.
- Indexing and reconciliation: `skipped`, each with the exact no-probe reason.

The Markdown renders each phase and its state. Raw inspection found no user search-result rows, profile payloads, or log content. The only `profile` text is the deterministic gate label/format description, not user data.

## Concerns and follow-up

No performance threshold is accepted. Startup/query need a deliberately configured local service; indexing/reconciliation need an explicitly supplied representative workload and measurement probe. ReFS, network-share, removable-root, and large-folder scenarios remain manual and unmeasured. This report and the progress/plan records preserve those gaps explicitly.
