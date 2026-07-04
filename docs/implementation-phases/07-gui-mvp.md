# Phase 07: GUI MVP

Status: implemented MVP client with packaging and richer result metadata deferred

## Purpose

Deliver a usable Windows desktop search experience for the MVP.

## Primary Goal

Build an `egui`/`eframe` GUI MVP with a search box, virtualized result table, settings, diagnostics, system-wide metadata warning, and fake-IPC tests.

## Non-Goals

- Native Windows shell extension.
- Remote search.
- Content/property indexing UI.
- Enterprise ACL-aware UX.
- Replacing service-side authorization or validation.

## Inputs and Dependencies

- Phase 03 query and paging semantics.
- Phase 04 IPC contracts.
- Phase 05 freshness/status fields.
- Phase 06 CLI fake-service fixtures where reusable.
- [`../13_decision_log.md`](../13_decision_log.md) GUI toolkit decision.

## Deliverables

- [x] GUI crate using `egui`/`eframe`.
- [x] Search input and result count/status display.
- [x] Virtualized result table with name, path, size, modified, and kind columns. Current IPC search rows carry paths only, so size, modified, and kind show `unknown` until richer service rows are added.
- [x] Sorting controls for supported columns.
- [x] Actions: open file, open containing folder, copy path.
- [x] Settings for indexed volumes and folder roots. Folder roots are visible as unavailable until Phase 08.
- [x] Diagnostics/status view.
- [x] Explicit system-wide metadata mode warning.
- [x] Fake-IPC tests for normal, error, stale, and service-unavailable states.

## Implementation Tasks

- Define GUI state model separate from IPC transport.
- Implement IPC client adapter and fake adapter.
- Build search input with debounce and cancellation of previous query.
- Render virtualized result rows from paged responses.
- Add stable column sizing and keyboard navigation.
- Add open file, open folder, and copy path commands through safe platform wrappers.
- Add settings view for indexed volumes and later folder roots.
- Add diagnostics panel for service status, generation, freshness, and rebuild-required states.
- Display the accepted local system-wide metadata warning during setup or first run.
- Add tests for state transitions using the fake IPC adapter.
- Run manual UI latency checks with large synthetic result sets.

## Security and Clean-Room Requirements

- GUI copy, layout, icons, and examples must be original.
- Show the local system-wide metadata warning clearly before users rely on results.
- Do not display admin-only controls to unprivileged clients unless the service authorizes them.
- Avoid logging opened paths or copied paths by default.
- Do not copy another product's visual identity.

## Testing and Verification

- GUI state unit tests.
- Fake-IPC tests for search success, invalid query, stale generation, service unavailable, rebuild required, and permission denied.
- Manual keyboard navigation check.
- Manual large-result virtualization check.
- Manual first-run warning check.
- Run `cargo fmt --all`.
- Run `cargo clippy --workspace --all-targets`.
- Run `cargo test --workspace`.

## Performance or Reliability Gates

- Result table must not allocate one UI widget per full result set when paging is available.
- Typing in the search box must remain responsive while queries are running.
- Cancellation of previous queries must be observable through fake-IPC tests.
- GUI must recover from service restart without requiring application restart.

## Documentation Updates

- Add GUI user guide covering search, actions, settings, status, and known limitations.
- Add screenshots only after original UI assets exist.
- Update security docs to describe the metadata warning.

## Acceptance Criteria

- User can start the GUI, type a query, view paged results, and open or copy result paths.
- Settings and diagnostics show indexed volumes and freshness state.
- System-wide metadata warning is present and tested.
- Large result sets remain responsive in manual testing.

## Exit Criteria

- MVP user path exists: install or run service, index, search, inspect status, and open results.
- Phase 09 can package GUI and CLI artifacts with documented known limitations.

## Risks and Mitigations

- Risk: GUI table performance is inadequate. Mitigation: prove virtualization with synthetic large results before expanding UI scope.
- Risk: UI hides stale state. Mitigation: make generation, rebuild, stale, and service-unavailable states explicit.
- Risk: toolkit choice blocks required behavior. Mitigation: keep GUI state and IPC adapter toolkit-independent.

## Handoff to Next Phase

Phase 08 receives settings and status surfaces that can expose folder roots, stale/offline states, and reconciliation progress.
