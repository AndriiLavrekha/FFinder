# ReFS Capability Hardening

Status: Phase 10 capability classifier

Phase 10 adds a conservative ReFS capability boundary in `ffinder-winfs-usn`. It does not yet claim live ReFS enumeration, but it prevents the codebase from treating every USN-capable volume as NTFS-shaped.

## Documented Inputs

The classifier uses:

- `GetVolumeInformationW` filesystem name and `FILE_SUPPORTS_USN_JOURNAL` flag.
- Microsoft's documented `READ_USN_JOURNAL_DATA_V1`/USN read structure note that Windows Server 2012 introduced V1 to support 128-bit file identifiers used by ReFS.

References:

- https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-getvolumeinformationa
- https://learn.microsoft.com/en-us/windows/win32/api/winioctl/ns-winioctl-read_usn_journal_data_v0

## Current Behavior

`FilesystemMetadata` now classifies:

- `NTFS` as `FilesystemKind::Ntfs`;
- `ReFS` as `FilesystemKind::Refs`;
- other filesystems as `FilesystemKind::Other`.

`UsnVolumeCandidate` accepts fixed-drive volumes only when the filesystem is:

- NTFS with `FILE_SUPPORTS_USN_JOURNAL`, using `UsnFileIdentityKind::Ntfs64`;
- ReFS with `FILE_SUPPORTS_USN_JOURNAL`, using `UsnFileIdentityKind::Refs128`.

ReFS without the USN flag is rejected before journal work. Unsupported filesystems remain rejected before journal work.

## Current Limits

The existing Phase 01 `ffinder scan <drive-root>` path remains an NTFS proof of concept. ReFS live enumeration, V1 journal-read input structs, path reconstruction policy for ReFS file IDs, and manual ReFS smoke tests remain future work.

## Manual ReFS Smoke Checklist

Run only on a disposable or explicitly approved Windows machine with a suitable ReFS volume. Record the drive root, Windows version, and whether the volume reports USN support.

```powershell
$env:RUSTC = (& rustup which rustc).Trim()
$env:RUSTDOC = (& rustup which rustdoc).Trim()
rustup run stable cargo test -p ffinder-winfs-usn --test drive_discovery fixed_ntfs_and_refs_roots_report_usn_identity_capabilities -- --exact
rustup run stable cargo test -p ffinder-winfs-usn --test journal_query smoke_queries_usn_journal_metadata_for_first_ntfs_candidate -- --ignored --exact
```

Do not claim ReFS live indexing support from the NTFS smoke commands alone. ReFS release support still needs a ReFS-specific journal-read path, path reconstruction policy for 128-bit identities, and manual evidence recorded in [`34_v1_baseline_results.md`](34_v1_baseline_results.md) or the release checklist.
