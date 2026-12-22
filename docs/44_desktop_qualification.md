# Phase 15 desktop usability and accessibility

December 22, 2026 · Windows x64 · private Preview 15

## Findings and changes

- The initial service connection could shift focus away from the query field as the connection banner changed. A stable field identifier preserves keyboard focus.
- Arrow navigation used to leave the caret in the query, so Enter could submit another search. Up and Down now leave the editor when results exist. Escape returns to the editor. The result count shows the selected position.
- Columns extended beyond the visible area at higher zoom. When the saved widths exceed available space, visible fields stack in each row. Name and path sorting remain available if those fields are visible. Short panels scroll to reveal the selected row.
- Window size previously included the frame and changed with app zoom. Saved geometry now uses the outer position and client dimensions in native logical units.
- Reindex summaries distinguish singular and plural counts.

## Evidence

A temporary Windows profile directory held two synthetic files. The first-run screen preselected fixed drives and left removable drives unchecked. All drives were unchecked before entering the temporary folder. Tab moved through exclusions to Start indexing. Enter submitted setup. Typing returned two matches without manual submission.

The revised release build returned both files, scrolled the second selection fully into view in a short zoomed window and restored input focus with Escape. Reindex reported one location and two entries. After Alt+F4 the window disappeared. Launching again restored the same window, query, second selection and editor focus. The saved client size remained 560 × 465 across a zoom and reopen cycle.

Workspace formatting and strict Clippy passed. The default suite passed 535 tests with 11 ignored. Four optimized service tests passed separately. The new headless test checks focus transfer, Escape and compact field accessibility bounds at simulated 100%, 150% and 200% scales.

## Remaining checks

Direct notification icon clicks and menu interaction, Explorer restart, physical monitor DPI transitions, screen-reader announcements and full keyboard-only assistive technology use remain unverified. The desktop checks used app zoom and Windows accessibility inspection. They did not change Windows display settings or index personal drives. Public release gates remain open.
