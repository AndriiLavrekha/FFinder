# Phase 12 local security and compatibility checks

December 22, 2026 · Windows x64 · unsigned private Preview 12

## Downgrade safety

Preview 10 ignores recovery markers. Preview 12 writes a version 2 enabled policy before cleanup or restoration so earlier hosts skip the cache. Automatic and explicit policies retain their separate meanings. Disabled policies stay compatible. Unknown policies prevent reading, deletion and replacement.

**Before returning to Preview 10 or 11**, use Disable and clear in Preview 12 and confirm success. See [troubleshooting](23_troubleshooting.md#returning-to-preview-10-or-11).

The following packaged checks passed separately with Previews 10 and 11 in redirected temporary profiles.

1. Opt in, add a fixture folder and find the test file. Upgrade to Preview 12 and verify search and the original settings checksum.
2. Hold the snapshot open without sharing, attempt clear in Preview 12 and confirm a pending marker after Windows error 32. Release the handle.
3. Start the older build. Verify search still works, diagnostics reports cache recovery failure and removal is refused.
4. Stop the host, disable and clear with Preview 12, confirm deletion and start the older build again. Search and folder removal succeed.

The ZIP, release metadata and extracted executable hashes matched. The workspace passed formatting, strict Clippy and 527 tests with 11 ignored. Both optimized crash tests passed separately.

## Privacy and security limits

- A nested Windows directory junction to a sibling fixture did not expose the sibling file in search. This does not establish safety for every reparse type or concurrent path changes.
- The opted-in temporary profile inherited additional sandbox account permissions. A shared directory can expose indexed metadata. Actual two-account access in a standard Windows profile remains unverified.
- Combined diagnostics included the full configured path and client SID. The test query was absent. Review support bundles before sharing.
- Local tests cover malformed configuration, spoofed envelope identity and denied administrative actions. They do not replace independent security review.

## Dependency review

The offline RustSec database was dated July 17, 2026. The lockfile scan reported RUSTSEC-2026-0194 and RUSTSEC-2026-0195 for quick-xml 0.38.4 and 0.39.4. Neither version appeared in the Windows app tree. The scan also reported maintenance and yanked-package warnings. A refreshed audit and review of all supported targets remain open.

```powershell
cargo audit --no-fetch
rustup run stable cargo tree --locked --offline -p ffinder-app -i quick-xml@0.38.4
rustup run stable cargo tree --locked --offline -p ffinder-app -i quick-xml@0.39.4
```
