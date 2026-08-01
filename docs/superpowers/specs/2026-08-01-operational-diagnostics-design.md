# Operational Diagnostics and Recovery Visibility Design

**Date:** 2026-08-01  
**Status:** User-approved design; awaiting written-spec review  
**Scope:** Task 8 of `2026-07-26-next-iteration.md`

## Purpose

Provide operators with a privacy-safe, service-authoritative history of
operational events that survives a service restart. The history must explain
common recovery conditions without creating telemetry, automatically collecting
logs, recording search activity, or granting diagnostic commands mutation
authority.

## Decision

Use a bounded, persisted health timeline owned and written only by the service.
The timeline survives normal service restarts and is included only when an
operator explicitly invokes diagnostics collection or creates a diagnostics
bundle.

The service also persists the last successful reconciliation time per configured
folder-root ID. GUI and CLI render that supplied state; neither derives it from
watcher events, current freshness, or local clocks.

To avoid exporting a user-chosen folder-root identifier, the service maintains a
private persisted registry that maps its configured root IDs to monotonically
assigned numeric diagnostic IDs. The mapping is service data only; the timeline
and every diagnostics export contain the numeric diagnostic ID, never the
configured root ID or root path. The registry preserves an assignment across a
service restart and allocates a new ID only for a newly configured root.

## Data model and privacy boundary

Introduce a small diagnostics store with a versioned project-owned text or
binary format, atomic replacement, strict decoding, and a fixed upper bound on
retained events. Its testable model contains:

- an event timestamp supplied by an injectable clock;
- an event kind: service started, service stopped, IPC denial, watcher failure,
  reconciliation succeeded, reconciliation failed, or portable child restart;
- a safe subject: service, a folder-root ID, or portable child; and
- a stable reason code drawn from project-owned enums.

Events never contain file paths, filenames, search strings/results, client SIDs,
profile values, raw OS errors, command lines, or copied log text. Folder-root
paths remain part of the existing explicit folder-root status response; they are
not copied into timeline events.

Retention is fixed and local: retain the most recent 256 events and discard the
oldest on append. A missing store starts empty. A malformed or unreadable store
is quarantined or replaced safely and must not prevent service startup; the
first subsequent successful write produces a valid fresh timeline.

## Runtime ownership and flow

`ServiceCore` owns the diagnostics recorder and records service, IPC-denial,
watcher, and reconciliation events at their authoritative boundaries. A
successful folder-root reconciliation updates that root's timestamp in the same
persisted diagnostic state before exposing the success response.

The portable tray records child-restart events through the same service-owned
store using an explicit, authorized local diagnostic IPC request. It cannot
write arbitrary event content: the request identifies only the fixed
`PortableChildRestarted` event kind, while the service assigns the timestamp and
persists it. Existing local named-pipe ACLs, identity capture, protocol
negotiation, and shutdown authorization remain unchanged.

The existing explicit diagnostics commands are extended rather than duplicated:

1. `ffinder diagnostics collect` requests status, folder roots, and timeline
   data from the service, then renders safe event fields plus the authoritative
   per-root timestamp.
2. `ffinder diagnostics repair-plan` consumes the same supplied health state
   and remains recommendation-only.
3. `ffinder diagnostics bundle` writes an explicit timeline artifact alongside
   the existing service-state artifact. Logs remain opt-in through the existing
   explicit inputs; profile and search data remain excluded.

No background export, upload, log discovery, profile read, or automatic repair
is introduced.

## Failure handling

- A diagnostics-store load or write failure is surfaced as a safe health event
  where possible and never changes index, watcher, or service lifecycle
  behavior.
- A malformed persisted file falls back to an empty in-memory timeline; the
  service remains available and later atomic writes restore a valid file.
- Timeline export failure returns an actionable diagnostics error without
  triggering a repair action.
- The timestamp is updated only after a successful reconciliation, never on a
  scheduled attempt, watcher notification, or GUI refresh.

## Verification

Work test-first and keep boundaries independently testable:

1. Diagnostics model/store tests cover event sanitization, 256-entry retention,
   atomic replacement, restart load, corrupt-file recovery, and per-root
   timestamp updates only after success.
2. Service/IPC tests prove each required event is recorded at the authoritative
   path; denial recording must not disclose caller identity.
3. Tray tests prove a portable child restart sends only the fixed event request.
4. CLI tests prove explicit collection/export includes the timeline and repair
   recommendations remain read-only, while generated output excludes private
   data.
5. Run focused crate tests and `scripts/verify-rust.ps1` before marking Task 8
   complete.

## Out of scope

- Automatic or remote telemetry.
- Recording file paths, query data, profile data, client identities, or logs in
  timeline events.
- Remote diagnostics transport or any relaxation of named-pipe ACLs.
- Mutating repair actions, automatic rebuilds, or automated service restart.
- Task 9 concurrent IPC serving and Task 10 performance measurement.
