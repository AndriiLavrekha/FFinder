# V1 Baseline Capture

| Field | Value |
| --- | --- |
| Hardware | ASUS-ROG-Strix-G713QM-Ryzen-9-5900HX |
| Captured UTC | 2026-08-23T08:16:09.5399802Z |
| Capture mode | live-v1-regression-cli |
| OS | Microsoft Windows 11 Pro 10.0.26200 |
| CPU | AMD Ryzen 9 5900HX with Radeon Graphics         |
| Memory MiB | 64943 |

## Startup

| Field | Value |
| --- | --- |
| status | failed |
| unit | milliseconds |
| sample_count | 0 |
| samples_ms |  |
| failed_observation.exit_code | 3 |
| failed_observation.stderr | {"status":"error","code":"service_unavailable","message":"service unavailable: PipeTransportError { code: Win32, message: \"CreateFileW\", win32_code: Some(2) }; start the FFinder service and retry"}<br> |
| memory_samples_mib | 5.648, 8.363, 8.363, 8.363, 8.363, 8.363, 8.363, 8.363, 8.363, 8.363, 8.363, 8.363, 8.363, 8.363, 8.363, 8.363, 8.363, 8.363, 8.363, 8.363, 8.363, 8.363, 8.363, 8.363, 8.363, 8.363, 8.363, 8.363, 8.363, 8.363, 8.363, 8.363, 8.562 |

## Query

| Field | Value |
| --- | --- |
| status | failed |
| unit | milliseconds |
| sample_count | 0 |
| samples_ms |  |
| failed_observation.exit_code | 3 |
| failed_observation.stderr | {"status":"error","code":"service_unavailable","message":"service unavailable: PipeTransportError { code: Win32, message: \"CreateFileW\", win32_code: Some(2) }; start the FFinder service and retry"}<br> |
| memory_samples_mib | 3.039, 8.371, 8.371, 8.371, 8.371, 8.371, 8.371, 8.371, 8.371, 8.371, 8.371, 8.371, 8.371, 8.371, 8.371, 8.371, 8.371, 8.371, 8.371, 8.371, 8.371, 8.371, 8.371, 8.371, 8.371, 8.371, 8.371, 8.371, 8.371, 8.371, 8.371, 8.371, 8.371, 8.371 |

## Memory

| Field | Value |
| --- | --- |
| status | measured |
| unit | MiB |
| sample_count | 67 |
| peak_mib | 8.562 |
| workload |  |

## Indexing

| Field | Value |
| --- | --- |
| status | skipped |
| unit | ms |
| sample_count | 0 |
| workload |  |
| skip_reason | No measurement probe was supplied; indexing and reconciliation measurements were skipped. |

## Reconciliation

| Field | Value |
| --- | --- |
| status | skipped |
| unit | ms |
| sample_count | 0 |
| workload |  |
| skip_reason | No measurement probe was supplied; indexing and reconciliation measurements were skipped. |

The embedded regression report is stored in `v1-baseline.json`.