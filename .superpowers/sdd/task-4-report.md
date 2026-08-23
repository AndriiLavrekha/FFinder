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

- JSON: `A97FB0CE15F302640395F53EBC2DA4D34BD603AA88B0CB81AB7E6C2954708490`
- Markdown: `83CC0DD708ACA600183D7DA2991250B595B62A8B73D6D3D52FF116E972ECF84D`

## Raw-evidence review

JSON records schema, timestamp, named hardware, Windows/CPU/memory metadata, raw memory samples, units, sample counts, all five measurement phases, and the four deterministic gates.

- Deterministic: all four gates passed.
- Startup: `failed`, exit `3`, `service_unavailable`, zero timing samples.
- Query: `failed`, exit `3`, `service_unavailable`, zero timing samples.
- Memory: `measured`, 67 samples, 8.562 MiB peak.
- Indexing and reconciliation: `skipped`, each with the exact no-probe reason.

The Markdown renders each phase and its state. Raw inspection found no user search-result rows, profile payloads, or log content. The only `profile` text is the deterministic gate label/format description, not user data.

## Concerns and follow-up

No performance threshold is accepted. Startup/query need a deliberately configured local service; indexing/reconciliation need an explicitly supplied representative workload and measurement probe. ReFS, network-share, removable-root, and large-folder scenarios remain manual and unmeasured. This report and the progress/plan records preserve those gaps explicitly.

## Closeout-review fixes (2026-08-23)

The review findings are addressed in the artifact producer, focused fixture, Task 10 plans, progress records, and Obsidian closeout notes.

- Added focused assertions that every unattempted no-probe indexing/reconciliation record has `sample_count = 0`. The new assertion was observed red with `An unattempted probe-less measurements.indexing record must have zero samples.` (exit `1`), then green with the exact command below (exit `0`, ended `v1 baseline capture test passed`):

  ```powershell
  rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\test-v1-baseline.ps1
  ```

- Changed the two unattempted probe-only defaults from one sample to zero samples. Markdown now expands nested failed observations into dotted fields, so the recaptured artifact renders `failed_observation.exit_code | 3` and its `service_unavailable` stderr payload instead of `System.Collections.Specialized.OrderedDictionary`.
- Recaptured the requested artifacts with this command (exit `0`):

  ```powershell
  rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\measure-v1-baseline.ps1 -HardwareName "ASUS-ROG-Strix-G713QM-Ryzen-9-5900HX" -FfinderExePath .\target\stable-msvc\release\ffinder.exe -OutputDir .\artifacts\v1-baseline\2026-08-23
  ```

  Output:

  ```text
  baseline_json=D:\depot\FFinder\.worktrees\task10-quality-baselines\.\artifacts\v1-baseline\2026-08-23\v1-baseline.json
  baseline_markdown=D:\depot\FFinder\.worktrees\task10-quality-baselines\.\artifacts\v1-baseline\2026-08-23\v1-baseline.md
  ```

  The final recapture is timestamped `2026-08-23T08:16:09.5399802Z`: startup/query remain exit-3 `service_unavailable` failures with zero timing samples; memory is 8.562 MiB across 67 samples; indexing/reconciliation are skipped with `sample_count: 0`. SHA-256: JSON `A97FB0CE15F302640395F53EBC2DA4D34BD603AA88B0CB81AB7E6C2954708490`; Markdown `83CC0DD708ACA600183D7DA2991250B595B62A8B73D6D3D52FF116E972ECF84D`.

- The Task 10 implementation plan marks Tasks 1–4 and all completed plan steps complete. The parent iteration plan marks Task 10 complete; its next work is only the remaining manual/release evidence.

### Final required verification

All final required commands exited `0`:

```powershell
rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\test-v1-baseline.ps1
rtk cargo fmt --all -- --check
rtk git diff --check
rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1
```

Exact outputs: the focused command ended `v1 baseline capture test passed`; `cargo fmt --all -- --check` and `git diff --check` produced no output; the verifier pinned `RUSTC` and `RUSTDOC` to `C:\Users\user\.rustup\toolchains\stable-x86_64-pc-windows-msvc\bin\`, used `CARGO_TARGET_DIR=target/stable-msvc`, and exited `0` with 82 result suites, 535 passed, 0 failed, and 6 ignored.

### Final Task 4 review fix

Added the exact stable-MSVC verifier evidence to the Task 10 implementation plan alongside the closeout verification step: 82 result suites, 535 passed, 0 failed, 6 ignored, exit `0`. `git diff --check` passed with no output.
