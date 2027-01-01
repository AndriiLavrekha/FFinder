# Decision Log

Status: active

This file records architectural decisions that implementation agents should treat as authoritative unless superseded by a later dated entry.

## Accepted Defaults

### 2026-06-29: MVP security mode

Decision: MVP uses explicit local system-wide metadata mode with no ACL-aware filtering.

Rationale: NTFS enumeration requires elevated access and the first credible release must prove indexing/search correctness before enterprise ACL filtering. The product must warn users that names and paths may be visible to local clients allowed to query the service.

Consequences:

- No enterprise security claims in MVP.
- Store optional security fingerprints where practical to avoid schema dead ends.
- Add tests that verify the warning/configuration path exists.

### 2026-06-29: Phase 1 execution model

Decision: Phase 1 may use an elevated CLI proof of concept, but it is not the production architecture.

Rationale: This isolates Windows API discovery while keeping the final service/client split intact.

Consequences:

- Phase 1 code must keep Windows API wrappers reusable.
- Non-admin GUI/CLI behavior cannot be claimed until the service and IPC exist.

### 2026-06-29: IPC baseline

Decision: MVP local IPC uses Windows named pipes.

Rationale: Named pipes are native, local-first, compatible with service/client boundaries, and fit the Windows-only MVP.

Consequences:

- IPC protocol must include version negotiation, client identity capture, request size limits, cancellation IDs, paging, generation IDs, and structured errors.
- HTTP API is deferred.

### 2026-06-29: Persistence baseline

Decision: MVP uses project-owned snapshot directories, manifest pointer, WAL/update log, and generation-based journal checkpoints.

Rationale: The index is rebuildable, but crash recovery must be deterministic and testable. A custom layout avoids prematurely binding the hot search path to a general database.

Consequences:

- Every snapshot schema gets a version.
- Checkpoint persistence happens only after snapshot manifest publication.
- Corruption falls back to last-good snapshot or dirty-volume rebuild.

### 2026-06-29: MVP query scope

Decision: MVP query language is intentionally small.

Included: literals, quoted phrases, implicit AND, unary NOT, `ext:`, `path:`, `type:`, `size:`, and `modified:`.

Deferred: regex, OR grouping, content/property fields, history-aware ranking, bookmarks, and public compatibility claims.

### 2026-06-29: Product name

Decision: the product name is **FFinder**.

Rationale: The name is short, independent, and does not use Everything, Voidtools, or confusing derivative branding.

Consequences:

- User-facing docs, package names, binaries, release artifacts, and install paths should use `FFinder`.
- Clean-room notices must still state that FFinder is independent and unaffiliated with other file-search products.

### 2026-06-29: License

Decision: use dual MIT/Apache-2.0 licensing.

Rationale: This is the common permissive licensing posture in the Rust ecosystem, keeps adoption friction low, and Apache-2.0 adds explicit patent language.

Consequences:

- Root license files are `LICENSE-MIT` and `LICENSE-APACHE`. There is no `LICENSE` file, because GitHub then does not recognize the license.
- Source file headers are optional unless a future contribution policy requires them.
- Third-party dependency review must reject dependencies that would force a stronger license on the core project without an explicit decision.

### 2026-06-29: GUI toolkit for MVP

Decision: use `egui`/`eframe` for the MVP GUI.

Rationale: It is Rust-native, permissively licensed, fast to iterate, and adequate for an MVP that needs a virtualized search table, settings, and diagnostics. A more native Windows UI can be reconsidered after the core backend proves itself.

Consequences:

- GUI MVP should prioritize responsiveness and virtualized results over native visual polish.
- The GUI must talk only through IPC contracts, so toolkit replacement remains possible.
- A prototype must validate large-table rendering before GUI work is considered complete.

### 2026-06-29: Release and distribution model

Decision: host source code and releases on GitHub. Publish Windows binaries through GitHub Releases.

Rationale: GitHub gives the project a familiar open-source workflow, release artifacts, checksums, issues, pull requests, and CI integration.

Consequences:

- Early releases provide a portable ZIP and a Windows installer.
- Release artifacts include SHA-256 checksums.
- Public alpha should use signed binaries/installer when practical; unsigned pre-alpha builds must be clearly labeled.
- Users can either download binaries or build manually from the GitHub repository.

### 2026-06-30: Repository URL

Decision: use `https://github.com/AndriiLavrekha/FFinder` as the project repository URL.

Rationale: the repository owner and URL have been selected for the initial backup.

Consequences:

- Cargo package metadata and source-build documentation should use this URL.
- Future release automation should target this repository unless superseded by a later decision.

### 2026-06-30: Phase 01 Windows filesystem API boundary

Decision: Phase 01 uses the accepted drive-letter NTFS sequence in [`implementation-phases/01-windows-api-sequence.md`](implementation-phases/01-windows-api-sequence.md), governed by [`adr/0001-windows-filesystem-api-boundary.md`](adr/0001-windows-filesystem-api-boundary.md).

Rationale: The next implementation slice needs a documented API order and unsafe boundary before adding Windows FFI code. The selected path proves `GetLogicalDriveStringsW`, `GetVolumeInformationW`, `CreateFileW` volume handles, `FSCTL_QUERY_USN_JOURNAL`, and `FSCTL_ENUM_USN_DATA` with a narrow read-only elevated POC.

Consequences:

- Windows API calls and raw buffer walking must stay inside the documented boundary.
- The Phase 01 CLI POC may require elevation but remains disposable and is not the production privilege model.
- Full volume GUID discovery, mounted folders, ReFS behavior, and journal replay remain later work.
- The safe parser must be extended for USN_RECORD_V3 before broad live POC confidence.

### 2026-06-30: MVP USN parser versions

Decision: MVP safe USN parser support includes `USN_RECORD_V2` and `USN_RECORD_V3`; `USN_RECORD_V4` is deferred.

Rationale: Microsoft documents V3 records with `FILE_ID_128` file and parent identifiers, and the Phase 01 POC should not fail on V3 records before the Windows boundary is introduced.

Consequences:

- `crates/core-model` includes a neutral 16-byte file-key variant for `FILE_ID_128` identities.
- `crates/winfs-usn` parses V3 records from byte slices using only safe Rust.
- V3 minor-version changes are accepted when the fields needed by the parser remain accessible through runtime filename offsets.
- Unknown major versions remain unsupported and must return diagnostics.

### 2026-06-30: Discovery/filesystem detection slice boundary

Decision: the next Windows API implementation slice covers only drive-letter discovery, drive-type classification, filesystem metadata detection, and fixed-drive NTFS candidate filtering.

Rationale: `GetLogicalDriveStringsW`, `GetDriveTypeW`, and `GetVolumeInformationW` can be proven behind a narrow safe owned boundary before introducing volume handles, `DeviceIoControl`, or USN journal control-code behavior. `CreateFileW`, `FSCTL_QUERY_USN_JOURNAL`, and `FSCTL_ENUM_USN_DATA` remain the next Phase 01 slice.

Consequences:

- `crates/winfs-usn` may contain Windows FFI and unsafe Rust only inside the documented boundary.
- Public APIs return owned project types for roots, drive type, filesystem metadata, candidates, and mapped errors.
- Later handle ownership and raw-buffer walking must be added in a separate TDD pass.

### 2026-07-07: Windows Service Control Manager boundary

Decision: service lifecycle install/start/stop/uninstall calls use the accepted SCM boundary in [`adr/0002-windows-service-control-manager-boundary.md`](adr/0002-windows-service-control-manager-boundary.md).

Rationale: the packaged `ffinder-service-host.exe` needs a production lifecycle adapter, but SCM calls require unsafe FFI and elevated/manual validation. The boundary keeps raw handles private, exposes safe Rust operations and stable errors, and keeps live service mutation tests ignored by default.

Consequences:

- `crates/ffinder-service-host` may contain Windows-only SCM FFI for documented service APIs.
- Normal verification covers pure command construction, action validation, and Win32 error mapping.
- Elevated live install/start/stop/uninstall smoke remains manual release evidence, not an automatic test.
- MSI install/upgrade/uninstall workflow polish remains deferred until installer work resumes.

### 2026-07-07: Windows folder watcher boundary

Decision: production folder watcher notifications use the accepted Windows watcher boundary in [`adr/0003-windows-folder-watcher-boundary.md`](adr/0003-windows-folder-watcher-boundary.md).

Rationale: folder fallback runtime needs a live watcher adapter, but `ReadDirectoryChangesW` and `FILE_NOTIFY_INFORMATION` buffers require unsafe FFI and strict parsing. The boundary keeps directory handles private and converts raw notification buffers into project-owned `FolderWatcherEvent` rows before they reach service orchestration.

Consequences:

- `crates/ffinder-daemon` may contain Windows-only folder watcher FFI for documented directory notification APIs.
- Normal verification covers config validation, parser fixtures, malformed-buffer rejection, and deterministic dispatch.
- Live watcher smoke remains ignored/manual unless explicitly run on a suitable machine.
- Service-host watcher loop hosting and network/removable validation remain separate release-validation work.

### 2026-07-07: Shell integration security review gate

Decision: shell integration runtime work is blocked until proposed ADR [`adr/0004-shell-integration-security.md`](adr/0004-shell-integration-security.md) is reviewed and accepted.

Rationale: Explorer context menu actions and shell registration touch sensitive path handling, command invocation, installer behavior, and user consent. The project needs a separate reviewed design before adding shell runtime code or installer registry changes.

Consequences:

- No shell context menu or shell action runtime is enabled today.
- Future shell commands must pass literal path arguments, require explicit confirmation for mutations, and route service changes through IPC authorization.
- MSI/installer work must not silently enable shell integration.

### 2026-12-23: Update notice and release signing key

Decision: the GUI may check GitHub for new releases after the user opts in. Updates that FFinder installs itself will require a signature from a project-owned offline key. See [ADR 0007](adr/0007-update-notice-and-release-signing.md).

Rationale: checksums stored beside a release cannot protect users if the GitHub account is taken over.

Consequences:

- Update checks are off by default and send no user data.
- Installing updates is not implemented and needs a separate opt-in.

### 2026-12-24: File actions, and reading file contents on request

Decision: the window may copy, drag and recycle result files, see [ADR 0012](adr/0012-file-actions-boundary.md). It may also read the contents of files, but only for a preview or a duplicate check that the user starts, see [ADR 0013](adr/0013-reading-file-contents-on-request.md).

Rationale: users asked for both. Filename search stays the only thing that the index does.

Consequences:

- The service and the index still never read or store file contents.
- Contents are read by the window with the rights of the signed-in user, stay in memory, and are never saved or sent.
- Content indexing and content search stay out of scope.

### 2026-12-24: Disk space as a map

Decision: the disk space page can show a treemap next to the bars, and remembers the choice.

Rationale: users asked for a view of everything at once. The layout is written from the published squarified method (Bruls, Huizing and van Wijk, 2000). Colors, labels and behavior are original, as the [clean-room policy](17_clean_room_policy.md) requires.

Consequences:

- The map uses sizes from the index. It does not show where files lie on the disk, and it reads no contents.
- The profile gets the key `gui_space` only while the map is chosen. FFinder 0.6.0 and earlier cannot read a profile with this key.

## Decisions Still Required Before Coding

### Code signing budget and certificate path

Needed by: before public alpha release.

Recommendation: ship unsigned pre-alpha builds only if clearly labeled; acquire a code-signing certificate before broad user-facing release.
