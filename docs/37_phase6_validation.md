# Phase 6 private preview validation

**Release decision — hold public distribution.** Local verification on Windows 11 used synthetic folders and a temporary user profile. The VM stayed off. No overnight workload, installation, registry changes or publication were requested for this run.

## Design audit results

The Phase 5 window at approximately 800 × 630 pixels placed nine repeated folder advisories ahead of search. Results were below the visible area. The approved plan was applied to Search, Settings and Diagnostics.

### Phase 1 — Critical

- Search repeated one long path and warning for each folder. A compact folder count now links to Diagnostics and includes an offline count when applicable. The number of folders no longer determines the height of the search area.
- Profile and column controls were unreachable below the folder list. Settings and Diagnostics now have separate scroll areas. The local test reached the final folder and the column controls with nine roots configured.

### Phase 2 — Refinement

- Long paths wrapped into fixed-height rows and pushed controls beyond the window. Cells now truncate with a full-value hover target. Selecting a row enables the shared Open, Show in folder and Copy path controls.
- Detailed service messages competed with folder management. Settings now groups the ID and absolute path fields, while Diagnostics keeps per-folder history and account details.

### Phase 3 — Polish

- The initial screen and a completed empty query looked identical. New screens guide users to their first folder, suggest filters and offer Clear search after a miss.
- Search activity now displays a spinner and text. Editing the query or removing a folder clears the old selection. A different generation on the next page asks the user to repeat the search.

### Design system updates required

The app uses the existing egui theme. Warning, error and selection colors follow `warn_fg_color`, `error_fg_color` and `selection.bg_fill`. No additional design dependency was introduced.

### Implementation notes for the build agent

In [the GUI](../crates/ffinder-gui/src/lib.rs), `FFinderGuiApp::update` owns the navigation and panel scroll areas. `render_search` owns search, empty states and the selection toolbar. `render_result_table` clips long cells and scrolls the keyboard selection into view. Keep the existing profile-controlled column widths and visibility. Regression cases are in [gui_state.rs](../crates/ffinder-gui/tests/gui_state.rs).

## Security review

This is an implementation review by the author. Independent review is outstanding.

| Boundary | Change or evidence | Remaining limit |
| --- | --- | --- |
| Local IPC identity | Reversion failure now aborts the process in line with [Microsoft guidance](https://learn.microsoft.com/en-us/windows/win32/api/securitybaseapi/nf-securitybaseapi-reverttoself). | A failed OS reversion was not induced. Two-account denial still needs a clean machine. |
| Folder configuration | New relative, drive-relative, NUL-containing and device paths are rejected. An invalid saved path is shown offline and remains removable. | Absolute path validation does not establish access rights or guarantee containment across filesystem changes. |
| Folder traversal | A live Windows junction fixture returned the inside file and excluded the file beyond the junction. | One case only. Other reparse types and explicitly configured linked roots require separate validation. |
| Explorer actions | File actions use the Explorer executable under the Windows system root and separate arguments. The GUI disarms old results during edits, pending searches and removal. | Opening a selected file can still invoke its registered application. Review same-account trust assumptions. |
| Preferences | Relative default profile bases are rejected on Windows. The local rollback test preserved a synthetic saved filter and both settings hashes. | Custom profiles and exported diagnostics still require user-protected storage. |

## Local evidence

- Formatting, strict Clippy and 482 tests passed. Eight ignored tests were outside the default suite.
- A live nine-folder UI check covered search, single-row selection, enabled actions, Enter, no matches, Settings scroll and Diagnostics scroll. A separate empty profile reached Add a folder and indexed a synthetic file through Settings.
- The release build and packaging checks passed. The extracted ZIP passed checksum, search, UTC date filtering, depth-65 partial coverage, removal and shutdown checks.
- The previous → new → previous ZIP sequence preserved folder settings and a saved filter. This check did not change Windows login startup.
- Artifact SHA-256 for `FFinder-0.0.0-private-preview.6-windows-x64.zip` is `c66589b3b64d1d9ac05946274d55750182944a3acab149d14b130347ad5ac195`.

## Still open

Follow the [candidate checklist](24_alpha_release_checklist.md). Direct tray icon clicks, Explorer restart, high-DPI checks, GUI Stop during a long query, independent security review, clean-machine privacy and the [overnight test](34_v1_baseline_results.md) remain unverified. Local checks do not authorize a public release.
