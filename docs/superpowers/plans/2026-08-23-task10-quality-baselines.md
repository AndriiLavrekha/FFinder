# Task 10 Quality Baselines Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Extend the existing V1 baseline script with reproducible, opt-in named-hardware observations for startup, query latency, memory, indexing, and reconciliation while preserving deterministic-only captures.

**Architecture:** Keep `scripts/measure-v1-baseline.ps1` as the single artifact-producing entry point. PowerShell will time executable invocations and consume an explicit workload-probe contract for product-specific indexing/reconciliation phases; missing probes are represented as skipped records with reasons. JSON is authoritative and Markdown is a review rendering.

**Tech Stack:** Windows PowerShell, `System.Diagnostics.Process`, `System.Diagnostics.Stopwatch`, CIM metadata, JSON/Markdown artifacts, existing `ffinder` CLI, and PowerShell script tests.

## Global Constraints

- The current deterministic `v1-regression` report remains embedded unchanged.
- Workload measurement is opt-in; deterministic-only invocation remains valid without a workload or executable.
- Raw JSON records observations; no threshold is accepted from a single run.
- No telemetry, logs, search results, profile data, or automatic workload discovery may be collected.
- ReFS, network-share, removable-root, and large-folder cases remain explicit manual/skipped matrix entries unless separately exercised.
- Use the existing isolated `target/v1-baseline-msvc` default and rustup-resolved `RUSTC`/`RUSTDOC` paths.

---

### Task 1: Define the measurement contract with failing PowerShell coverage [complete]

**Files:**
- Modify: `scripts/test-v1-baseline.ps1`
- Modify: `scripts/measure-v1-baseline.ps1`

**Interfaces:**
- Add optional parameters `WorkloadDir`, `MeasurementProbePath`, `StartupSamples` (default `3`), `QuerySamples` (default `5`), and `QueryText` (default `*`).
- The probe is invoked as `powershell -File <probe> -WorkloadDir <dir>` and writes one JSON object to stdout with optional `indexing` and `reconciliation` objects. Each object must contain `status`, `duration_ms`, and phase-specific counts where applicable.
- The baseline schema adds `measurements.startup`, `measurements.query`, `measurements.memory`, `measurements.indexing`, and `measurements.reconciliation`; each record contains `status`, `unit`, `sample_count`, `workload`, and either numeric observations or `skip_reason`.

- [x] **Step 1: Write the failing test**

Extend the existing script test to assert that the script source exposes the five opt-in parameters and that a fixture invocation with `-WorkloadDir` and `-MeasurementProbePath` produces all five measurement keys. Assert that each record has `status` and `unit`, and that deterministic-only output still has no required workload.

Use a temporary probe fixture whose stdout is exactly:

```json
{"indexing":{"status":"measured","duration_ms":12,"indexed_files":4},"reconciliation":{"status":"measured","duration_ms":7,"outcome":"fresh"}}
```

Expected initial failure: the script rejects the new parameters or the JSON lacks `measurements`.

- [x] **Step 2: Run the test to verify it fails**

Run:

```powershell
rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\test-v1-baseline.ps1
```

Expected: FAIL because the baseline script has no workload/probe parameters or measurement schema.

- [x] **Step 3: Add only the parameter and schema skeleton**

Add the parameters and initialize the five records to explicit `skipped` values. Do not add timing logic in this step. Preserve the current deterministic capture path and existing JSON fields.

- [x] **Step 4: Run the test to verify the contract is present**

Run the same focused command. Expected: the parameter/schema assertions pass; timing assertions may remain red until Task 2.

- [x] **Step 5: Commit**

```powershell
rtk git add scripts/measure-v1-baseline.ps1 scripts/test-v1-baseline.ps1
rtk git commit -m "test: define Task 10 measurement contract"
```

### Task 2: Implement startup, query, and memory measurements [complete]

**Files:**
- Modify: `scripts/measure-v1-baseline.ps1`
- Test: `scripts/test-v1-baseline.ps1`

**Interfaces:**
- `Measure-ProcessSamples -ExecutablePath -Arguments -SampleCount` returns `{ status, unit = "milliseconds", sample_count, samples_ms, min_ms, median_ms, max_ms }`.
- `Get-ProcessPeakWorkingSet -ProcessIds` returns `{ status, unit = "MiB", sample_count, peak_mib }`.
- Query measurements invoke the selected executable with `search <QueryText> --output json`, using the existing service/CLI contract and recording nonzero exits as a failed observation with the exit code and bounded stderr.

- [x] **Step 1: Write the failing test**

Add a temporary PowerShell fixture executable/script that exits successfully and emits a stable JSON search response. Assert that startup and query records are `measured`, have the requested sample counts, have nonnegative numeric samples, and that memory is either `measured` with `peak_mib` or explicitly `skipped` with a reason.

- [x] **Step 2: Run the focused test and confirm the expected failure**

```powershell
rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\test-v1-baseline.ps1
```

Expected: FAIL on missing timing functions or absent measured samples.

- [x] **Step 3: Implement the minimal measurement helpers**

Use `System.Diagnostics.Stopwatch` for elapsed time, `System.Diagnostics.Process` for argument-safe process launch and exit capture, and `Get-Process` polling for peak working set. Never use shell string concatenation for executable arguments. Calculate median by sorting the captured sample array; retain all raw samples in JSON.

- [x] **Step 4: Run the focused test and then the deterministic-only path**

```powershell
rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\test-v1-baseline.ps1
rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\measure-v1-baseline.ps1 -HardwareName "deterministic-only-check" -RegressionReportPath $reportPath -OutputDir $out
```

Expected: focused test passes and deterministic-only capture remains valid without measurement parameters.

- [x] **Step 5: Commit**

```powershell
rtk git add scripts/measure-v1-baseline.ps1 scripts/test-v1-baseline.ps1
rtk git commit -m "feat: measure startup query and memory baselines"
```

### Task 3: Implement probe-backed indexing/reconciliation and artifact rendering [complete]

**Files:**
- Modify: `scripts/measure-v1-baseline.ps1`
- Modify: `scripts/test-v1-baseline.ps1`
- Modify: `docs/34_v1_baseline_results.md`

**Interfaces:**
- `Invoke-MeasurementProbe -ProbePath -WorkloadDir` validates the workload directory and probe file, invokes the probe without implicit file discovery, parses one JSON object, and converts missing/invalid phases into failed records rather than fabricated measurements.
- Probe-backed indexing records `duration_ms`, `indexed_files`, and `workload`.
- Probe-backed reconciliation records `duration_ms`, `outcome`, and `workload`.

- [x] **Step 1: Add failing probe and rendering assertions**

Extend the fixture test to assert the two probe durations/counts are retained in JSON, Markdown contains separate Startup, Query, Memory, Indexing, and Reconciliation sections, and a missing probe produces `status = "skipped"` plus a nonempty `skip_reason`.

- [x] **Step 2: Run the focused test and confirm failure**

```powershell
rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\test-v1-baseline.ps1
```

Expected: FAIL because probe output is not consumed and Markdown has no measurement table.

- [x] **Step 3: Implement probe validation, phase mapping, and Markdown rendering**

Invoke only the explicitly supplied probe, parse its single JSON object, preserve raw phase data under `measurements`, and render status, sample count, units, duration, counts, and skip reasons. Keep the existing regression-report sentence and machine metadata.

- [x] **Step 4: Update the baseline results guidance**

Document the deterministic-only command, the opt-in workload/probe command, the JSON schema fields, the probe stdout contract, and the rule that no performance gate is accepted until representative captures are reviewed. Add an explicit matrix table marking ReFS, network-share, removable-root, and large-folder scenarios as manual/skipped.

- [x] **Step 5: Run focused tests and commit**

```powershell
rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\test-v1-baseline.ps1
rtk git diff --check
rtk git add scripts/measure-v1-baseline.ps1 scripts/test-v1-baseline.ps1 docs/34_v1_baseline_results.md
rtk git commit -m "feat: record workload baseline measurements"
```

### Task 4: Capture named-hardware evidence and close the milestone [complete]

**Files:**
- Modify: `project-progress/Progress.md`
- Modify: `project-progress/Tasks.md`
- Modify: `docs/superpowers/plans/2026-07-26-next-iteration.md`
- Modify: FFinder Obsidian vault notes under `C:/obsidian-vaults/FFinder/`
- Create: `artifacts/v1-baseline/<run>/v1-baseline.json`
- Create: `artifacts/v1-baseline/<run>/v1-baseline.md`

- [x] **Step 1: Run script and repository gates**

Run the focused script test, formatting, whitespace checks, and the full Rust verifier:

```powershell
rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\test-v1-baseline.ps1
rtk cargo fmt --all -- --check
rtk git diff --check
rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1
```

The stable-MSVC verifier exited `0` with 82 result suites, 535 passed, 0 failed, and 6 ignored.

Expected: all commands exit 0. The verifier remains required even though the primary changes are PowerShell/docs.

- [x] **Step 2: Capture the named workstation run**

Use an explicit hardware name and output directory. If no product probe is available, retain deterministic, startup, query, and memory observations and leave indexing/reconciliation explicitly skipped with reasons; do not invent a probe or threshold.

```powershell
rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\measure-v1-baseline.ps1 -HardwareName "ASUS-ROG-Strix-G713QM-Ryzen-9-5900HX" -FfinderExePath .\target\stable-msvc\release\ffinder.exe -OutputDir .\artifacts\v1-baseline\2026-08-23
```

- [x] **Step 3: Review raw evidence**

Confirm JSON contains machine metadata, deterministic regression results, raw timing samples, explicit units, and no search/profile/log content. Confirm Markdown explains which phases were measured versus skipped.

- [x] **Step 4: Update progress and plan checkboxes**

Record the exact command, artifact paths, test counts, and verifier result in `Progress.md`, `Tasks.md`, the Obsidian notes, and the Task 10 plan. Mark deterministic gates complete only after evidence exists; keep performance thresholds provisional.

- [x] **Step 5: Commit the closeout record**

```powershell
rtk git add project-progress docs/34_v1_baseline_results.md docs/superpowers/plans/2026-07-26-next-iteration.md artifacts/v1-baseline
rtk git commit -m "docs: record Task 10 baseline evidence"
```

## Self-review checklist

- The design's five measurement areas map to Tasks 2 and 3.
- Deterministic-only compatibility is tested in Tasks 1 and 2.
- Raw JSON, Markdown rendering, explicit skipped states, and the manual smoke matrix are covered in Task 3.
- Named-hardware evidence and all required repository gates are covered in Task 4.
- No production Rust API or automatic telemetry is introduced.
