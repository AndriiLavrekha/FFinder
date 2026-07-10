# V1 Baseline Results

Status: one named-hardware capture recorded; performance-gate review pending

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
