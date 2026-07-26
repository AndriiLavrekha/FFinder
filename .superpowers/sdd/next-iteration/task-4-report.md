# Task 4 Report: Persist user-facing preferences

## Decisions

- Profile text is now `FFINDER-USER-PROFILE\t2`; the v1 reader remains supported and supplies deterministic GUI defaults.
- Unknown rows remain fail-closed. Defaults are the Search panel, no sort or geometry, all existing result columns visible with their established widths, metadata notice unaccepted, and the existing history-disabled/zero-limit model.
- GUI startup resolves `%LOCALAPPDATA%\FFinder\profile.ffprofile` only when no path is already set. The visible path control remains editable.
- The GUI does not add history controls or automatic history recording because the existing UI did not expose that setting cleanly; it preserves the existing persisted history model.

## RED evidence

1. `cargo test -p ffinder-user-profile --test profile_store` with `target/task-4-red-profile` failed as expected because all GUI preference types and profile accessors were absent.
2. `cargo test -p ffinder-gui --test gui_state` with `target/task-4-red-gui` failed as expected because GUI panel/preference load/save APIs were absent.
3. `cargo test -p ffinder-gui --test gui_state startup_loads_existing_default_profile_without_creating_a_second_preferences_file` with `target/task-4-red-default-profile` failed as expected because default-profile startup loading was absent.

## GREEN implementation and verification

- Added v2 GUI preference serialization, strict decoding, v1 migration, invalid-value rejection, and public typed preferences for panel, geometry, sort, columns, and metadata notice.
- Wired GUI preference load/save to the existing profile path; user-driven panel, sort, column, notice, and geometry changes save atomically through `atomicwrites` rather than repaint activity.
- Applied saved geometry to both plain GUI and tray/HUD startup; first observed geometry is not saved until it changes.
- Added Settings controls for result-column visibility and width, and made the result table use the persisted column choices.
- Updated GUI and user documentation with default-path behavior, privacy boundary, migration, and reset/recovery steps.
- Updated the existing CLI profile-header assertion for the approved v2 writer.

Focused checks passed:

- `cargo test -p ffinder-user-profile --test profile_store` — 7 passed.
- `cargo test -p ffinder-gui --test gui_state` — 32 passed.
- `cargo test -p ffinder-cli --test automation_cli profile_commands_update_local_profile_without_ipc` — 1 passed.
- `scripts/verify-rust.ps1` — passed after the CLI v2-header assertion update; format check, workspace clippy with warnings denied, and full workspace tests all passed.

## Self-review notes

- No service state, IPC responses, search results, or credentials enter the profile schema.
- Existing v1 profiles decode without loss of their previous history/filter/bookmark data and receive the documented GUI defaults; a subsequent save writes v2.
- Atomic writes use a same-filesystem temporary file and replace operation supplied by `atomicwrites`, avoiding new in-project unsafe Windows FFI.
- The only unrelated untracked files are pre-existing coordinator task briefs/reports; this task report is intentionally untracked until the task commit.
