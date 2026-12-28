# D · Conversion and quick launcher implementation plan

> **For agentic workers:** Follow the [execution sequence and safety gates](../2026-12-28-file-tools.md#how-to-execute-one-task) using `superpowers:executing-plans` when implementation is authorized.

**Goal** — Create verified new copies in other formats and use the existing shortcut for fast local actions.

**Architecture** — Keep external executables behind explicit capabilities in the Windows app. Keep launcher UI and parsing in the GUI. Reuse typed action dispatch, the tray shortcut and ordinary result transport.

**Tech stack** — Rust 2024 on Windows x64, MSVC and the existing egui application.

## Global constraints

Apply the [shared constraints](../2026-12-28-file-tools.md#global-constraints) and [tool contracts](../../specs/2026-12-28-file-tools-design.md#contracts-shared-by-the-tools). Paths below are relative to the repository. Tests run on disposable fixtures. New files are proposed. All checks are local.

### D1 · Optional local providers

**Add** `crates/ffinder-app/src/providers.rs` and `crates/ffinder-gui/src/conversion.rs`. Integrate with [settings](../../../../crates/ffinder-gui/src/settings_view.rs) and [the Windows app](../../../../crates/ffinder-app/src/lib.rs). Review [ADR 0004](../../../adr/0004-shell-integration-security.md) and [the capability template](../v2-capability-promotion-template.md). Add a disposable, unshipped fixture program in a dedicated test fixture package outside the shipping targets for adversarial provider behavior. Document how the local test harness builds and locates it.

- [ ] Define a closed set of provider roles, input families, presets and verified versions. Test `providers::tests::missing_or_changed_binary_fails_closed`. Exercise disabled, unavailable, wrong version, reparse path, substituted executable, ambiguous Windows search path, remote file and unsupported codec. Make approval a separate local record under A2's storage controls. Require explicit approval and a trusted build allowlist independent of that editable record. Installing FFinder must never configure an external provider.
- [ ] Choose separate, documented adapters. Evaluate installed FFmpeg for local audio and video, an image processor such as ImageMagick for approved still-image formats, and a bounded image-to-PDF writer. Review exact build license, codecs, delegates, local file behavior, provenance and security maintenance before enabling an adapter. No blanket approval of an installed executable. Reserve a separate opt-in for each optional provider.
- [ ] Validate an explicitly selected absolute local executable, show its identity, role and provenance, and pin the approved build for future runs. Reject unsafe paths, scripts, ambiguous names or changed identity until the user reviews the replacement. Recheck the approved binary and dependency locations through launch. Require a controlled working directory and library search path. Do not execute version, codec, inspection or thumbnail probes before consent and isolation. Build a fixed argument vector for conversion from enums and controlled staging names. Never evaluate shell strings, user flags, paths as options, playlists, embedded URLs, delegates or response files. Limit inherited environment and handles.
- [ ] For **all** conversions and media probes require B3-style confinement without network or arbitrary user-file access. Use only approved input and private scratch files, never write directly into the final directory. Restrict delegates, dynamic loading, environment and handles. Define tested limits per preset for input bytes, pixels, frames, duration, time, memory, process count, output bytes, scratch space and diagnostics before enabling it. Bound actual consumption including child processes. A process group alone is insufficient. Leave unproven adapters disabled.
- [ ] Stop and reap the owned tree on cancel, timeout or provider revocation. Test revocation in another window during a run. Before publication reacquire and verify the approval revision. No stale completion may publish after revocation.
- [ ] Test malformed results, helper crash, a child that never exits, excessive stderr, extra output files, denied network and unrelated fixture reads, an attempted path escape and destination substitution. The test binary should support deterministic modes and write only inside the temporary fixture. Use a disposable sentinel outside the granted scratch area within that fixture. Do not send live network traffic. Record which restrictions were actually exercised on Windows. Run app and GUI tests before D2.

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

- [ ] Test `mixed_selection_reports_unsupported_items`. Freeze ordered inputs, include the provider version and chosen preset in the review, and reject incompatible subsets until the user accepts a revised list. Show ordered names, chosen destination, quality, metadata and track policy, known losses and all output collisions. Use the same reviewed naming rules as A5. Test a changed input and a reordered set invalidating consent. A reported success must refer to a verified new file.
- [ ] Process one output at a time under A4. After the provider exits, verify the expected regular file is the only result, reject links and extras, and transfer through the trusted host into exclusive staging. Keep inputs stable and propagate origin restrictions. Validate the actual format, dimensions, durations, pages, streams and container with an independent bounded **isolated** reader. Reject spoofed extensions, malformed results, missing tracks and unexpectedly large output. Never replace originals or remove existing destinations.
- [ ] Test `cancel_keeps_prior_successes_and_no_partial_pdf` in separate runs with a fault on the second output, cancellation during a later conversion and cancellation while producing the single PDF. Show completed paths, failures, untouched originals and a retry action that reruns preflight.
- [ ] Implement **Open pair in viewer** and **Open archive in manager** only for explicitly configured, supported applications with verified argument handling. Evaluate WinMerge for comparisons and an installed archive manager for additional formats. Revalidate the two files or single archive and approved app, including executable identity, immediately before dispatch. Test commas, spaces, option-like names and Unicode. Use a documented literal argument vector. These are visible, interactive handoffs to a separate application outside the conversion sandbox. Show the exact paths leaving FFinder and warn that the target app controls subsequent edits and network behavior. Do not equate opening an app with successful comparison, conversion or extraction.
- [ ] Verify an absent-provider install still supports search, native comparisons, ZIP and all existing actions. Verify the approved preset matrix in a disposable account. Record missing providers as unavailable and untested formats as incomplete. Update license and help documents before enabling a supported build.

### D3 · Compact launcher

**Change** [tray_app.rs](../../../../crates/ffinder-app/src/tray_app.rs), [tray.rs](../../../../crates/ffinder-app/src/tray.rs), [shortcut.rs](../../../../crates/ffinder-gui/src/shortcut.rs), settings and [navigation](../../../../crates/ffinder-gui/src/navigation.rs). Add `crates/ffinder-gui/src/launcher.rs` and a versioned per-user launcher mode file using A2's storage. The [0.7.0 profile parser](../../../../crates/user-profile/src/lib.rs) rejects unknown records. Keep `gui_shortcut` and the existing profile schema unchanged.

- [ ] Test `launcher::tests::shortcut_mode_defaults_to_full_search`. Read a 0.7.0 fixture, change launcher mode and reopen the same profile with the 0.7.0 reader. Preserve ordinary preferences through save and downgrade. Test missing, corrupt and future mode files, defaulting to full search without overwriting them. Exercise a disabled shortcut, registration conflict, visible focused and hidden tray, Explorer-launched window, Escape, activation and toggle while another program is in front. Keep direct ordinary launch, startup mode and Explorer dispatch independent of this preference.
- [ ] Present a single optional compact surface driven by the existing hotkey registration. Route `ShortcutPressed` by mode before the current focused-window hide shortcut. In launcher mode show from hidden or focused search, toggle back on repeat, and bring an existing confirmation to the front instead of opening the launcher. Keep ordinary Show and Explorer requests distinct. Save the prior visibility, focus and geometry in session state. Suppress normal geometry writes while projecting a compact surface. Preserve tabs, pending tool confirmations and selected search state. Test hidden and focused paths, failure to obtain focus, settings changes, Alt+Tab, close and a pending tool job.
- [ ] In D3 provide local file/folder hits, recent files if allowed, and built-in commands. Reserve leading `=` locally before dispatch even while that mode is unavailable. Add applications, approved settings and expressions in D4. Use a distinct request ID per source, one outstanding request per source, bounded candidate work and at most eight visible rows per group. Recheck recent-file consent on show and activation. Hide paths and clear pending results after revocation. Check persisted paths as untrusted. Use B1 before any search dispatch. Send local clauses only to the full window for review. A command opens its existing UI, never an implicit write.
- [ ] Test `launcher::tests::late_results_cannot_change_activation`. Hold a new query reply, switch groups, select a command and deliver the old response. Keep the highlighted target by stable identity, never row position. Disarm Enter if that identity disappears or the query changes. Opening full search transfers the query to a new tab or restores an existing identical one. Dismissal clears transient query and results and restores the previous window state. Repeat with an app in D4.
- [ ] Verify the physical hotkey in a disposable desktop session at high DPI. Commit only after confirming that ordinary search is unchanged when the feature is off.

### D4 · Trusted destinations, calculation and release qualification

**Add** `crates/ffinder-app/src/launch_targets.rs` and `crates/ffinder-gui/src/launcher/expressions.rs`. Extend existing launcher and tray tests and the release documentation.

- [ ] Enumerate the user's and common local Start menu roots lazily under A2, with bounded traversal. Reuse C1's reviewed passive shortcut inspection. Keep only direct application entries with no arguments targeting approved local executable builds under trusted, non-user-writable install directories. Exclude scripts, command interpreters, remote targets, elevation, network icons and unknown handlers. Show the real target. Verify both shortcut and target at activation, then launch that exact executable directly with no supplied arguments. Never execute a shortcut or its working-directory instructions. Use an internal table of permitted settings targets, never a user-provided URI.
- [ ] Test `launch_targets::tests::typed_input_is_data` with metacharacters, misleading application names, modified shortcuts, paths outside allowed directories and remote targets. Enter on an unselected group heading or stale row does nothing. Recheck indexed and recent paths on activation. Default to Reveal for executable, shortcut, script, unknown or ambiguous file types and unverified associations. Use the existing explicit Open action only for verified eligible documents and folders. Test a renamed executable and a shortcut disguised as a document. No typed text becomes a command line.
- [ ] Test `expressions::tests::arithmetic_is_bounded`. Classify leading `=` before IPC, app lookup or recents. Even malformed expressions stay local. Accept finite decimal numbers, unary minus, parentheses, addition, subtraction, multiplication and division with ordinary precedence. Limit input to 256 bytes and 16 levels. Require `= (12 + 8) * 3` → `60` and `= 2 GiB in MiB` → `2048 MiB`. Start with B, kB, MB, GB, KiB, MiB, GiB, mm, cm, m, km, g and kg. Use decimal points, case-sensitive units and one `value unit in unit` conversion. Display up to 12 significant decimal digits with rounded results marked approximate. Test rounding, negative zero and repeating decimals. Reject mismatched dimensions, unsupported syntax, overflows, nonfinite results and division by zero. No code evaluation.
- [ ] Confirm no external process starts for calculations or unrecognized commands. Verify that copying is explicit, calculations and launcher queries never enter histories even when opened-file ranking is enabled and the full window restores its geometry. Check clean enable, disable, upgrade and rollback. Record final performance, independent security review and the known limitations before proposing 1.0.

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
