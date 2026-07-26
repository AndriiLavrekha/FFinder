# Task 3 Report — Folder-Root Management UX

## Outcome

Implemented the Settings-side folder-root management workflow without changing
the IPC protocol, payloads, or GUI ownership boundary.

- `FFinderGuiState` now exposes service-mediated add, remove, and forced
  rebuild actions using only `FolderRootAdd`, `FolderRootRemove`, and
  `FolderRootRebuild`.
- Each response updates the local Settings list from the service-provided
  `FolderRootStatus`, preserving `stale`/`offline` freshness and optional
  detail text.
- Root actions negotiate first, show actionable retry guidance, and never
  write folder configuration or scan the filesystem in the GUI process.
- The Settings view provides root-ID/path inputs, Add, Refresh, Rebuild Root,
  and Remove Root controls. They are disabled unless `actions_enabled()`.
- Service/transport failures during root refresh or a root action now mark the
  GUI disconnected so the existing retry/backoff flow resumes and later
  mutations are gated. A successful root refresh clears an old root-action
  error.

No last-successful-reconcile timestamp was added: the service has no persisted
authoritative source. The user and admin guides explicitly defer this to the
planned diagnostics health timeline.

## TDD Evidence

### RED

Initial direct `cargo test -p ffinder-gui --test gui_state` was blocked before
test compilation by stale, incompatible target artifacts and then by the host
GNU linker (`libpthread.a` missing). This was an environment issue, not a
feature result. The repository verifier's MSVC toolchain and isolated target
configuration was used thereafter.

With the pinned MSVC command, the new action tests failed as intended because
`add_folder_root`, `remove_folder_root`, `rebuild_folder_root`, and
`folder_root_issue` did not exist (`E0599`, nine missing-method errors).

Independent review found a recovery-state gap. Two additional tests were added
before the fix; the focused suite then failed exactly as intended:

- `folder_root_transport_failure_disconnects_and_gates_later_actions` failed
  because `actions_enabled()` remained true after a service-unavailable error.
- `refreshing_folder_roots_clears_a_resolved_action_error` failed because the
  old root-action message persisted after a successful refresh.

### GREEN

After the minimal state/UI implementation and recovery fix:

```text
rustup run stable cargo test -p ffinder-gui --test gui_state
24 passed; 0 failed
```

The tests cover add, remove, forced rebuild, refresh retention of stale/offline
detail, actionable retry errors, `actions_enabled` gating, transport-driven
disconnect/retry behavior, and clearing resolved action feedback.

## Final Verification

```text
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1
exit 0
```

The verifier ran `cargo fmt --all -- --check`, workspace Clippy with warnings
denied, and the full workspace test suite using the pinned MSVC toolchain and
`target/stable-msvc`.

## Review

Read-only review identified the disconnected-state and stale-feedback issues
above. Both were fixed test-first and reverified. No protocol-version/payload
change, GUI filesystem mutation, borrow-safety issue, or documentation
inaccuracy remained in the final diff.
