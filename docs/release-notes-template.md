# FFinder <version> Release Notes

Status: draft template

## Summary

Describe the release in one short paragraph. State whether this is a portable preview, public alpha, or another release class.

## Artifacts

- `FFinder-<version>-windows-x64.zip`
- `SHA256SUMS.txt`
- `RELEASE-METADATA.txt`

MSI installer status: not built unless explicitly listed here.

Signing status: unsigned unless explicitly listed here.

## Verification

- `scripts/test-release-packaging.ps1`
- `scripts/verify-rust.ps1`
- Manual checksum verification
- Manual portable run smoke

## Known Limitations

Summarize the current entries from `docs/26_known_limitations.md`.

## Security Notes

- Local metadata indexing can expose filenames and paths.
- ACL-aware search is not an MVP claim.
- No telemetry is collected.
- No remote API is enabled by default.

## Upgrade Notes

Document any config, snapshot, or schema compatibility concerns. If there is no installer, state that portable upgrades are manual extraction/replacement.

## Manual Release Review

- [ ] Artifact hashes match `SHA256SUMS.txt`.
- [ ] Artifact contents include license and notice files.
- [ ] Release notes list unsigned/MSI status.
- [ ] Known limitations are current.
- [ ] Draft release reviewed before publishing.
