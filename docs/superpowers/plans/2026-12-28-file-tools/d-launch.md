# D · Conversion and quick launcher implementation plan

> **For agentic workers:** Follow the [execution sequence and safety gates](../2026-12-28-file-tools.md#how-to-execute-one-task) using `superpowers:subagent-driven-development` or `superpowers:executing-plans` when implementation is authorized.

**Goal** — Create verified new copies in other formats and use the existing shortcut for fast local actions.

**Architecture** — Keep external executables behind explicit capabilities in the Windows app. Keep launcher UI and parsing in the GUI. Reuse typed action dispatch, the tray shortcut and ordinary result transport.

**Tech stack** — Rust 2024 on Windows x64, MSVC and the existing egui application.

## Global constraints

Apply the [shared constraints](../2026-12-28-file-tools.md#global-constraints) and [tool contracts](../../specs/2026-12-28-file-tools-design.md#contracts-shared-by-the-tools). Paths below are relative to the repository. Tests run on disposable fixtures. New files are proposed. All checks are local.

### D1 · Optional local providers

**Add** `crates/ffinder-app/src/providers.rs` and `crates/ffinder-gui/src/conversion.rs`. Integrate with [settings](../../../../crates/ffinder-gui/src/settings_view.rs) and [the Windows app](../../../../crates/ffinder-app/src/lib.rs). Review [ADR 0004](../../../adr/0004-shell-integration-security.md) and [the capability template](../v2-capability-promotion-template.md). Add a disposable, unshipped fixture program under `crates/ffinder-app/tests` for adversarial provider behavior.

- [ ] Define a closed set of provider roles, input families, presets and verified versions. Test `providers::tests::missing_or_changed_binary_fails_closed`. Exercise disabled, unavailable, wrong version, reparse path, substituted executable, ambiguous Windows search path, remote file and unsupported codec. Installing FFinder must never configure an external provider.
- [ ] Choose separate, documented adapters. Evaluate installed FFmpeg for local audio and video, an image processor such as ImageMagick for approved still-image formats, and a bounded image-to-PDF writer. Review exact build license, codecs, delegates, local file behavior, provenance and security maintenance before enabling an adapter. No blanket approval of an installed executable. Reserve a separate opt-in for each optional provider.
- [ ] Validate an explicitly selected absolute local executable, show its identity, role and provenance, and pin the approved build for future runs. Reject unsafe paths, scripts, ambiguous names or changed identity until the user reviews the replacement. Recheck at launch. Build a fixed argument vector from enums and controlled staging names. Never evaluate shell strings, user flags, paths as options, playlists, embedded URLs, delegates or response files. Limit inherited environment and handles.
- [ ] For unattended conversion jobs require a restricted process with no network or access to arbitrary user files. Give it only the reviewed input and a job-private output area. Bound time, memory, process count, output bytes and captured diagnostics. Kill the owned process tree on cancel or timeout and report failure without exposing private data. A process group alone is insufficient isolation. If a credible isolation mechanism is unavailable, leave that adapter disabled.
- [ ] Test malformed results, helper crash, a child that never exits, excessive stderr, extra output files, an attempted path escape and destination substitution. The test binary should support deterministic modes and write only inside the temporary fixture. Record which restrictions were actually exercised on Windows. Run app and GUI tests before D2.

### D2 · Conversion review, output checks and interactive handoffs

**Change** D1 modules, A1 palette, A2 shelf, A4 staging, B4 compare and C3 archives. Add `crates/ffinder-app/tests/conversion.rs`. The table is a delivery contract. Every format pair needs a fixture and a real supported provider test before the UI advertises it.

| Input | Output | Review and verification |
| --- | --- | --- |
| PNG | JPEG, WebP | Quality, dimensions and explicit matte if transparency is lost |
| JPEG | PNG, WebP | Pixel dimensions, orientation and metadata handling |
| HEIC | JPEG | Supported still image only, reject unsupported sequences and warn about lost metadata |
| WAV | MP3, FLAC | Sample rate, channels and duration, with a stated tolerance for lossy padding |
| MKV | MP4 | List streams. Prefer compatible remux. Otherwise propose a reviewed transcode. Never silently drop tracks. |
| Ordered image set | One PDF | Review order, page layout and page count. A failed image cancels publication of the PDF. |

- [ ] Test `conversion::mixed_selection_reports_unsupported_items`. Freeze ordered inputs, include the provider version and chosen preset in the review, and reject incompatible subsets until the user accepts a revised list. Show all existing-output collisions. A reported success must refer to a verified new file.
- [ ] Process one output at a time under A4. Validate dimensions, durations, pages, streams and container using a bounded independent reader. Reject spoofed extensions, malformed results, missing tracks and unexpectedly large output. Never replace originals or remove existing destinations.
- [ ] Test `conversion::cancel_keeps_prior_successes_and_no_partial_pdf` with fixture media, a forced fault on the second item and a later cancel. Show completed paths, failures, untouched originals and a retry action that reruns preflight.
- [ ] Implement **Open pair in viewer** and **Open archive in manager** only for explicitly configured, supported applications with verified argument handling. Evaluate WinMerge for comparisons and an installed archive manager for additional formats. These are visible, interactive handoffs to a separate application. Show the exact paths leaving FFinder and warn that the target app controls subsequent edits and network behavior. Do not equate opening an app with successful comparison, conversion or extraction.
- [ ] Verify an absent-provider install still supports search, native comparisons, ZIP and all existing actions. Verify the approved preset matrix in a disposable account. Record missing providers as unavailable and untested formats as incomplete. Update license and help documents before enabling a supported build.

### D3 · Compact launcher

**Change** [tray_app.rs](../../../../crates/ffinder-app/src/tray_app.rs), [tray.rs](../../../../crates/ffinder-app/src/tray.rs), [shortcut.rs](../../../../crates/ffinder-gui/src/shortcut.rs), settings and [navigation](../../../../crates/ffinder-gui/src/navigation.rs). Add `crates/ffinder-gui/src/launcher.rs` and a backward-readable choice in per-user preferences.

- [ ] Test `launcher::tests::shortcut_mode_defaults_to_full_search`. Exercise a pre-0.8 profile, disabled shortcut, registration conflict, visible focused and hidden tray, Explorer-launched window, Escape, activation and toggle while another program is in front. Keep direct ordinary launch, startup mode and Explorer dispatch independent of this preference.
- [ ] Present a single optional compact surface driven by the existing hotkey registration. Save the prior visibility, focus and geometry in session state. Suppress normal geometry writes while projecting a compact surface. Preserve tabs, pending tool confirmations and selected search state. Never allow the launcher to cover a confirmation and forward Enter to it.
- [ ] Provide groups for applications, approved Windows settings, local file/folder hits, recent files if allowed, and built-in commands. Keep one bounded request per source, suppress results from superseded requests, cap each group to eight visible entries and avoid expensive startup work. Reuse the metadata IPC path. No tool-only clause may bypass B1 consent.
- [ ] Test `launcher::tests::late_results_cannot_change_activation`. Hold a new query reply, switch groups, select an app and deliver the old response. The user's highlighted target must remain identifiable. Opening full search transfers the query to a new tab or restores an existing identical one. Cancelling restores the previous window state.
- [ ] Verify the physical hotkey in a disposable desktop session at high DPI. Commit only after confirming that ordinary search is unchanged when the feature is off.

### D4 · Trusted destinations, calculation and release qualification

**Add** `crates/ffinder-app/src/launch_targets.rs` and `crates/ffinder-gui/src/launcher/expressions.rs`. Extend existing launcher and tray tests and the release documentation.

- [ ] Enumerate approved local Start menu application entries lazily. Treat shortcuts as untrusted. Only include validated local applications. Exclude scripts, command interpreters with arguments, remote targets, arbitrary arguments, network icon resolution, elevation and unknown handlers. Show the destination and resolve again on activation. Use an internal table of permitted settings targets, never a user-provided URI. Require explicit selection and activation.
- [ ] Test `launch_targets::tests::typed_input_is_data` with metacharacters, misleading application names, modified shortcuts, paths outside allowed directories and remote targets. Enter on an unselected group heading or stale row does nothing. File actions continue to use existing open and reveal behavior.
- [ ] Test `expressions::tests::arithmetic_is_bounded`. Accept finite decimal numbers, unary minus, parentheses, addition, subtraction, multiplication and division with ordinary precedence. Limit input to 256 bytes and 16 levels. Require `= (12 + 8) * 3` → `60` and `= 2 GiB in MiB` → `2048 MiB`. Use a fixed unit table for decimal and binary sizes, length and mass. Reject mismatched dimensions, unsupported syntax, overflows, nonfinite results and division by zero. No code evaluation.
- [ ] Confirm no external process starts for calculations or unrecognized commands. Verify that copying is explicit, histories remain empty when disabled and the full window restores its geometry. Check clean enable, disable, upgrade and rollback. Record final performance, independent security review and the known limitations before proposing 1.0.

### Commands and exit evidence

```powershell
cargo test -p ffinder-gui --lib
cargo test -p ffinder-app --lib
cargo test -p ffinder-app --test conversion
cargo test -p ffinder-app --test tray_controller
cargo test -p ffinder-app --test role_dispatch
cargo test -p ffinder-user-profile
```

The conversion integration target exists from D2 onward. Run the [common checks](../2026-12-28-file-tools.md#release-and-safety-gates) with providers absent and the explicit provider matrix separately. Revoking a provider removes its configuration and stops new work. Returning to full search removes the compact shortcut behavior. Neither action removes converted files or ordinary user preferences.
