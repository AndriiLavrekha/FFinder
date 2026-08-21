# Task 10 Quality Baseline Design

## Goal

Extend the existing V1 baseline capture path so a named Windows machine can
record reproducible startup, query-latency, memory, indexing, and
reconciliation evidence without turning one capture into an unreviewed release
threshold.

## Scope

The existing `scripts/measure-v1-baseline.ps1` remains the single entry point.
The current deterministic `v1-regression` report remains embedded unchanged.
An opt-in measurement mode adds a declared workload directory and records:

- process startup duration for the selected `ffinder` executable;
- repeated local query-command durations, including sample count and summary
  statistics;
- peak working-set memory observed during the measurement process;
- indexing duration and indexed-file count for the declared workload;
- reconciliation duration and outcome for the declared workload.

Every measured result includes the command or workload identity, sample count,
units, and whether it was actually measured or skipped. Raw JSON is the
authoritative artifact; Markdown is a concise human-readable rendering.

## Architecture

PowerShell owns process orchestration, stopwatch timing, CIM metadata capture,
and artifact serialization. The Rust CLI remains the system under test and is
invoked through its existing commands; no production indexing or query API is
changed solely to support measurement. A small measurement record shape keeps
missing prerequisites explicit instead of fabricating zeroes.

The baseline script supports two modes:

1. deterministic-only mode, preserving the current regression capture and
   requiring no workload or release executable;
2. workload mode, enabled by explicit workload/executable parameters, which
   records measured sections and fails closed when a required command cannot be
   executed.

## Evidence and gates

The capture records raw observations only. It does not define startup,
latency, memory, indexing, or reconciliation pass/fail thresholds. The results
document will list proposed review fields and explicitly mark ReFS,
network-share, removable-root, and large-folder coverage as manual or skipped
until evidence is captured in those environments.

## Testing

The PowerShell test first asserts the new parameters, schema fields, units,
measured/skipped representation, and Markdown sections using a provided
regression report plus a tiny temporary workload and executable fixture. The
live measurement path is then run against a real packaged or debug CLI on the
named machine. Existing Rust formatting, diff checks, and the full verifier
remain required.

## Non-goals

- No automatic telemetry, log collection, search-result capture, or profile
  data collection.
- No release threshold is accepted from a single run.
- No ReFS, network-share, removable-drive, or large-folder claim is inferred
  from an NTFS developer-workstation run.
- No production service behavior changes are required for this measurement
  harness.
