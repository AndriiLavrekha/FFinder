# ADR 0016 · Cleanup suggestions, similar photo review, and streaming ZIP archives

Status: accepted for 0.8.0 milestone C, 2026-12-30.

Related: [ADR 0012](0012-file-actions-boundary.md), [ADR 0013](0013-reading-file-contents-on-request.md), [ADR 0014](0014-local-file-tools.md), [ADR 0015](0015-isolated-extraction-and-local-search.md).

## Context

Milestone C adds four storage and organization capabilities without introducing background content indexing, permanent deletion, overwrite behavior, or new unsafe code outside existing approved boundaries:

1. **C1**: Cleanup suggestions across six distinct categories (empty folders, broken shortcuts, large temporary files, old installers, older downloads in an explicit downloads root, and build directories in user-selected project roots).
2. **C2**: Similar photo review with orientation-aware perceptual fingerprinting and non-chaining representative grouping.
3. **C3**: Streaming ZIP/JAR inspection, member name search, and integrity checking.
4. **C4**: Safe ZIP creation and extraction with host-owned path validation, origin propagation, staging verification, and no-replace publication.

## Decision

### 1. Cleanup writes and passive `.lnk` parsing (C1)

- Only individually selected eligible regular files may be sent to the Windows Recycle Bin from cleanup cards, one file at a time, under the A4 lock and ADR 0012 Cancel-focused confirmation. Empty folders and build directories remain **Reveal-only**. Shortcut targets are never recycled; only the `.lnk` file itself is eligible.
- Each single-file recycle revalidates identity, type, active rule, exclusions, and group keeper invariants immediately after confirmation. As approved for 0.8.0, the documented residual gap between the final check and the Windows shell path call is accepted and disclosed in user documentation and known limitations.
- Windows `.lnk` files are parsed passively in the B3 Low-IL restricted worker (`OPCODE_LNK = 2` in `crates/ffinder-app/src/extract.rs`, host wrapper `crates/ffinder-app/src/lnk.rs`). Zero COM shell-link resolution, zero icon loading, zero network probing, and zero execution occur. Only a definitive local `NotFound` for a local-drive target is classified as **Broken**; network, UNC, shell-ID-only, denied, offline, or reparse targets are classified as **Unverifiable**.

### 2. Dependencies (already resolved in `Cargo.lock`)

- `image = "0.25.9"` (`MIT OR Apache-2.0`), `default-features = false`, `features = ["png", "jpeg", "webp", "bmp", "gif"]`. Used exclusively inside the B3 Low-IL restricted worker (`OPCODE_IMAGE_FINGERPRINT = 3`) with `image::Limits` capping dimensions at 16,384 px, decoding allocations at 64 MiB, and raw input bytes at 32 MiB.
- `crc32fast = "1.5.0"` (`MIT OR Apache-2.0`). Used for streaming CRC32 verification during archive inspection, integrity testing, creation, and extraction.

### 3. Streaming ZIP deadlines and budgets (C3 & C4)

- Reuse the existing B3 Low-IL restricted worker process with a bounded read-range pipe protocol (`OPCODE_ZIP_INSPECT = 4`, `OPCODE_ZIP_VERIFY = 5`, `OPCODE_ZIP_EXTRACT_MEMBER = 6`): the host holds the verified container handle (`checked::item`), serves bounded `[offset, len]` reads (`<= 256 KiB`), and enforces:
  - **10 s** central-directory parse deadline
  - **30 s** per-member streaming deadline
  - **120 s** per-job total deadline
  - **5 s** stall watchdog (no read/progress frame)
  - **120 s** archive creation deadline
- Size and count limits: `< 4 GiB` raw archive, `16 MiB` central directory, `4,096` entries per job, `4 GiB` expanded bytes per job (including discarded bytes), `8 GiB` raw bytes read per job.
- Split, encrypted, ZIP64, ambiguous, or header-mismatched archives are rejected fail-closed. JAR archives are strictly read-only.
- Only the trusted host chooses and publishes output paths for C4 extraction and creation. Extraction validates every relative member component, propagates `:Zone.Identifier` origin restrictions (or blocks extraction when unreadable/unwritable), stages into a private pinned directory with exclusive creation, checks sizes and CRC32 independently, and publishes once without replacement. Ownership-checked cleanup never recursively deletes a substituted staging directory.

### 4. Unsafe boundary reuse

All Milestone C process isolation, handles, and Job Object enforcement reuse `crates/ffinder-app/src/extract.rs` (ADR 0015). Zero new `unsafe` modules are added; `ffinder-gui` remains `#![forbid(unsafe_code)]`.

## Consequences

- `crates/ffinder-app/Cargo.toml` adds `image` (minimal features) and `crc32fast` matching versions already present in `Cargo.lock`.
- Low-IL worker limitations documented in ADR 0015 continue to apply (blocks writes and Medium-IL IPC; does not enforce AppContainer/WFP network isolation or deny reads of user-readable files).
- Additional archive formats (7z/RAR/TAR) remain disabled until D1–D2 validate an optional external manager handoff.
