# ADR 0017 · Optional external providers, built-in conversions, and compact launcher

Status: accepted for 0.8.0 milestone D, 2026-12-30.

Related: [ADR 0004](0004-shell-integration-security.md), [ADR 0012](0012-file-actions-boundary.md), [ADR 0013](0013-reading-file-contents-on-request.md), [ADR 0014](0014-local-file-tools.md), [ADR 0015](0015-isolated-extraction-and-local-search.md), [ADR 0016](0016-cleanup-similar-photos-and-archives.md).

## Context

Milestone D adds two user-requested capabilities while preserving IPC protocol 9, the 0.7.0 `profile.ffprofile` schema, `#![forbid(unsafe_code)]` in non-Win32 crates, zero unapproved external downloads/installations, and no background content indexing:

1. **D1 & D2**: Built-in isolated still-image conversions and bounded image-to-PDF generation, plus a strict opt-in contract for optional local external providers (conversion tools and interactive viewers/archive managers).
2. **D3 & D4**: An optional compact quick launcher driven by the existing global hotkey, a bounded local `=` expression/unit calculator, and lazy Start menu / closed `ms-settings:` launch destinations.

## Decision

### 1. External provider contract and trust allowlist (D1 & D2)

- Provider approvals live in a versioned local file (`%LOCALAPPDATA%\FFinder\Tools\providers`, magic `FFPRV\0\x01`) guarded by `TrustedStore` (ADR 0014). Installing FFinder never configures an external provider. Corrupt or future-version files fail closed without overwriting.
- Approval records store `(role, path, sha256, FileStamp, version, revision: u64, enabled)` and are bounded against a compiled-in trusted role/build allowlist independent of the editable file. SHA-256 is computed using a pure `#![forbid(unsafe_code)]` FIPS 180-4 implementation verified against NIST test vectors (zero new crate dependencies).
- Before launching a provider and again before atomic no-replace A4 publication, the host revalidates executable identity, SHA-256 digest, and `approval_revision`. Revocation in another window during execution blocks publication and discards staging output.
- All external conversion/probe runs invoke a fixed argument vector built strictly from closed enums and private scratch paths (never shell strings, user flags, response files, embedded URLs, playlists, or delegates) inside the B3 Low-IL restricted token + Job Object (`KILL_ON_JOB_CLOSE`, 1 active process where applicable, memory/time/output/scratch/stderr caps) with minimal environment and 3-handle allowlist.
- *Honest Windows sandbox note*: Low-IL + Job Object blocks writes to Medium-integrity user locations, enforces memory/time/UI limits, and prevents unrelated handle inheritance. It does **not** by itself enforce AppContainer/WFP outbound network blocking or deny reads of user-readable files; therefore, any real external converter whose presets cannot pass full verification under these constraints remains disabled and hidden until a separate minimal AppContainer worker is introduced.
- Built-in still-image conversions (`PNG <-> JPEG` with explicit matte option, `PNG -> WebP`, `JPEG -> WebP`) and the bounded image-to-PDF 1.4 writer run **entirely inside the B3 Low-IL restricted worker** (`OPCODE_IMAGE_CONVERT = 7`, `OPCODE_IMAGES_TO_PDF = 8`, `OPCODE_PDF_VERIFY = 9`), with independent isolated post-conversion output verification, `:Zone.Identifier` origin propagation, and A4 no-replace publication.
- Interactive handoffs (**Open pair in viewer**, **Open archive in manager**) run outside the conversion sandbox only for explicitly configured, verified executables using a literal argument vector, warning the user which exact paths leave FFinder.
- An unshipped adversarial fixture binary (`fixtures/provider-fixture`, excluded from the shipping Cargo workspace) exercises fault modes (`version`, `ok`, `crash`, `hang`, `stderr-flood`, `extra-file`, `escape-write`, `read-sentinel`, `malformed`, `handoff-echo`) strictly inside disposable temp directories. Real providers that are not installed (or fail preset/sandbox gates) stay disabled and hidden in the UI.

### 2. Compact quick launcher and bounded local calculator (D3 & D4)

- Launcher mode lives in a separate versioned file (`%LOCALAPPDATA%\FFinder\Tools\launcher`, magic `FFLNC\0\x01`, values `FullSearch` default or `CompactLauncher`). The 0.7.0 `profile.ffprofile` schema stays completely unchanged. Missing, corrupt, or future mode files default to `FullSearch` without overwriting.
- `ShortcutPressed` routes by launcher mode before the focused-window hide check. Ordinary Show and Explorer dispatch remain distinct. Prior window visibility, focus, and geometry are saved in session state; normal geometry writes are suppressed while projecting the compact surface. Active confirmation dialogs are brought to front rather than hidden.
- Queries starting with `=` are classified and evaluated strictly locally before IPC, app lookup, or recent-file lookup. Calculations and launcher queries never enter history, recent queries, or opened-file ranking.
- The calculator accepts up to 256 bytes and 16 parenthesis nesting levels: finite decimal numbers, unary `-`, parentheses, `+ - * /` with standard precedence, and case-sensitive single `value unit in unit` conversions across `B, kB, MB, GB, KiB, MiB, GiB, mm, cm, m, km, g, kg`. Output shows up to 12 significant decimal digits (`≈` when rounded, `-0` normalized to `0`). Mismatched dimensions, overflow, NaN/Inf, division by zero, and unsupported syntax are rejected with zero process execution.
- Launcher rows use distinct request IDs per source (one outstanding per source, max 8 rows/group) and track selection by stable identity, disarming Enter when that identity disappears or the query changes. Recent-file consent is rechecked on show and activation. Local clauses (`tag:`, `content:`) route to the full window for review.

### 3. Trusted Start menu targets and safe activation (D4)

- Start menu enumeration walks user and common Start menu roots lazily under A2 bounds using C1's passive `.lnk` parser extended to reject `HasArguments` (`0x20`), `RunAsUser` (`0x2000`), `ForceNoLinkInfo` (`0x100`), `HasExpString` (`0x200`), `HasDarwinID` (`0x1000`), and `PreferEnvironmentPath` (`0x0200_0000`). (`HasWorkingDir` `0x10` and `HasIconLocation` `0x40` are tolerated because activation spawns the `.exe` directly with zero arguments and never reads shortcut working-directory or icon instructions.)
- Only direct zero-argument `.exe` targets residing inside non-user-writable trusted install roots (`Program Files`, `Program Files (x86)`, `Windows\System32`) are eligible. Scripts, command interpreters (`cmd`, `powershell`, `pwsh`, `wscript`, `cscript`, `mshta`, `rundll32`, `regsvr32`), remote targets, elevated shortcuts, and unknown handlers are excluded.
- Activation revalidates both `.lnk` and target `.exe` and launches the executable directly with zero arguments. Settings entries use a closed internal `ms-settings:` table (zero user-supplied URIs).
- File activation defaults to **Reveal** for executables, shortcuts, scripts, unknown/ambiguous types, and files starting with `MZ` (catching disguised/renamed executables).

## Consequences

- Zero new external crate dependencies are added in Milestone D.
- `Cargo.toml` adds `exclude = ["fixtures/provider-fixture"]` so the adversarial test fixture is never compiled into shipping binaries or MSI packages.
- Absent-provider installs keep full search, native compare, ZIP tools, built-in image/PDF conversions, and compact launcher working identically.