# V1 Baseline Results

Status: named-hardware evidence captured; performance-threshold review pending

Use `scripts/measure-v1-baseline.ps1` to capture named-hardware evidence for the deterministic V1 regression suite.

## Capture Commands

The deterministic-only capture requires no workload, executable, or probe:

```powershell
rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\measure-v1-baseline.ps1 -HardwareName "dev-workstation-01"
```

Use workload measurements only when the target executable, a representative workload directory, and an explicit probe are available:

```powershell
rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\measure-v1-baseline.ps1 `
  -HardwareName "dev-workstation-01" `
  -FfinderExePath .\target\release\ffinder-cli.exe `
  -WorkloadDir D:\baseline-workloads\representative `
  -MeasurementProbePath .\scripts\measurement-probe.ps1
```

`MeasurementProbePath` is opt-in; the capture script never searches for a probe or a workload. When it is supplied, `WorkloadDir` must identify an existing directory and the probe path must identify an existing file. A probe is invoked as PowerShell with `-File <probe> -WorkloadDir <dir>` and must write exactly one JSON object to stdout. For example:

```json
{
  "indexing": {
    "status": "measured",
    "duration_ms": 12,
    "indexed_files": 4
  },
  "reconciliation": {
    "status": "measured",
    "duration_ms": 7,
    "outcome": "fresh"
  }
}
```

Invalid or missing probe phases are represented as failed records; omitting the probe leaves indexing and reconciliation explicitly skipped with a reason.

## Artifact Schema

The script writes `v1-baseline.json` and `v1-baseline.md`.

- `v1-baseline.json` contains `schema`, `measured_at_utc`, `hardware_name`, `capture_mode`, OS/CPU/memory metadata, the embedded `regression_report`, and `measurements`.
- `measurements` always contains `startup`, `query`, `memory`, `indexing`, and `reconciliation`. Every record contains `status`, `unit`, `sample_count`, and `workload`; measured records retain raw observations such as `samples_ms`, `duration_ms`, `indexed_files`, `outcome`, or `peak_mib`. Skipped records and failed probe records carry a nonempty `skip_reason`; failed startup/query process observations retain `failed_observation` and do not require `skip_reason`.
- `v1-baseline.md` renders the same machine metadata and separate Startup, Query, Memory, Indexing, and Reconciliation measurement tables for human review.

## Captured Evidence

| Field | Value |
| --- | --- |
| Captured UTC | 2026-08-23T08:16:09.5399802Z |
| Hardware | ASUS-ROG-Strix-G713QM-Ryzen-9-5900HX |
| OS | Microsoft Windows 11 Pro 10.0.26200 |
| CPU | AMD Ryzen 9 5900HX with Radeon Graphics |
| Memory | 64,943 MiB reported by CIM |
| Capture mode | `live-v1-regression-cli` |
| Artifacts | `artifacts/v1-baseline/2026-08-23/v1-baseline.json` and `v1-baseline.md` |
| Deterministic result | all four deterministic V1 regression gates passed |
| Startup | `failed`: exit 3 `service_unavailable`; 0 timing samples |
| Query | `failed`: exit 3 `service_unavailable`; 0 timing samples |
| Memory | `measured`: 8.562 MiB peak across 67 samples; provisional only |
| Indexing / reconciliation | `skipped`: no measurement probe was supplied |

The captured gates were query budget, regex budget, profile-format roundtrip, and file-list-format roundtrip. The raw JSON contains machine metadata, units, sample counts, raw memory samples, explicit failed observations, and explicit skip reasons. It contains no user search-result rows, profile contents, or log payloads; the regression gate labels mention profile/file-list formats only. The Markdown renders the same phase states for human review.

No live FFinder service was configured for the 2026-08-23 capture, so startup and query did not yield successful timing observations. No workload or measurement probe was supplied, so indexing and reconciliation remain intentionally skipped. This capture confirms the local harness and evidence schema on the named machine; it does not establish wall-clock latency or memory-consumption budgets.

A later capture on the same machine, with a portable service and a 4-entry folder workload, is recorded at `artifacts/v1-baseline/2026-09-22/`. It is one small NTFS observation, not a threshold.

| Field | Value |
| --- | --- |
| Captured UTC | 2026-09-22T00:20:10.1835136Z |
| Hardware | ASUS-ROG-Strix-G713QM-Ryzen-9-5900HX |
| Artifacts | `artifacts/v1-baseline/2026-09-22/v1-baseline.json` and `v1-baseline.md` |
| Deterministic result | all four deterministic V1 regression gates passed |
| Startup | `measured`: 3 samples, 91.323 / 93.56 / 107.003 ms (min / median / max) |
| Query | `measured`: `baseline-note`, 5 samples, 93.436 / 98.336 / 104.202 ms |
| Memory | `measured`: 8.711 MiB peak across 12 samples; provisional only |
| Indexing | `measured`: 109.474 ms, 4 indexed entries |
| Reconciliation | `measured`: 99.064 ms, outcome `stale` |

The workload was `artifacts/v1-baseline/workload-small` (three files and one nested directory). Reconciliation stays `stale` because a forced folder rebuild still reports stale until a watcher baseline exists. The raw JSON has no search-result rows, profile contents, or log payloads. Do not treat these timings as a release gate.

## Scenario Review Matrix

| Scenario | Capture status | Performance-gate eligibility |
| --- | --- | --- |
| NTFS representative workload | one 4-entry local capture on 2026-09-22; not representative | Review more captures before considering a gate |
| ReFS workload | manual / skipped | Not eligible until manually captured and reviewed |
| Network-share workload | manual / skipped | Not eligible until manually captured and reviewed |
| Removable-root workload | manual / skipped | Not eligible until manually captured and reviewed |
| Large-folder workload | manual / skipped | Not eligible until manually captured and reviewed |

No performance release gate is accepted until representative captures have been reviewed. Do not turn this machine's metadata or deterministic gate result into wall-clock or memory thresholds before that review, and do not infer coverage for any manual/skipped scenario from an NTFS capture.
