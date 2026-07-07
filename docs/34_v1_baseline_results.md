# V1 Baseline Results

Status: capture harness available; representative hardware evidence pending

Use `scripts/measure-v1-baseline.ps1` to capture named-hardware evidence for the deterministic V1 regression suite.

Example:

```powershell
rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\measure-v1-baseline.ps1 -HardwareName "dev-workstation-01"
```

The script writes:

- `v1-baseline.json`: machine metadata plus the embedded `ffinder v1-regression check --output json` report.
- `v1-baseline.md`: a short human-readable summary for release notes or manual review.

No representative hardware baseline has been accepted yet. Do not turn wall-clock or memory values into release gates until at least one named machine result is reviewed and recorded here.
