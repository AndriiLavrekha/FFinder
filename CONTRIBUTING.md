# Contributing to FFinder

Thank you for helping. Bug reports, tests, documentation and small fixes are all welcome.

## Before you start

- **Found a bug?** Open an [issue](https://github.com/AndriiLavrekha/FFinder/issues). For a security problem, follow the [security policy](SECURITY.md) instead.
- **Planning something larger?** Open an issue first. FFinder stays small on purpose: Windows, one PC, names and folders in the index.
- These need an accepted [decision record](docs/adr/) first: indexing file contents, network access, plugins, new unsafe code, and any change to stored data, the protocol between window and background program, or the release process.

The [documentation index](docs/README.md) shows where the design and the code are explained.

## Build and test

You need Windows, [Rust](https://rustup.rs) stable with the MSVC toolchain, and a Windows SDK.

```powershell
.\scripts\verify-rust.ps1
```

This runs the format check, Clippy with warnings as errors, and all tests. It uses the rustup toolchain even if another Rust is on your `PATH`, and writes to `target/stable-msvc`. Do not run other builds beside it, because some service tests depend on timing.

If you change packaging scripts, packaged documents, workflows or issue templates, also run:

```powershell
.\scripts\test-release-packaging.ps1
```

It needs [WiX 5](https://wixtoolset.org/) to check the MSI. Without WiX it skips that part.

## Rules for code

- Fix a bug together with a test that fails without the fix. Name tests by behavior, such as `replays_rename_after_restart`.
- Clients never read index files. Only the background program does, and clients ask it over the named pipe.
- Unsafe code stays in the few crates that have a decision record for it. Every unsafe block needs a comment that says why it is safe. See the [unsafe code policy](docs/16_unsafe_code_policy.md).
- Update the user guide and the known limitations when users will notice the change.

## Clean-room rule

Do not copy names, icons, screenshots, texts, file formats or private protocols from other file-search products, and say so if a change is based on any of these or on reverse engineering. Such changes are not accepted. Public documentation is fine. See the [clean-room policy](docs/17_clean_room_policy.md).

## Pull requests

1. Fork the repository and create a branch from `main`.
2. Make one change per pull request, with its tests and documents.
3. Run the checks above on your PC. GitHub Actions is switched off for this repository, so nothing runs them for you there.
4. Open a pull request against `main` and fill in the template: what changed and why, which checks you ran, and whether security or stored data are affected. Add a screenshot if the window changed. Use invented files in it.

The maintainer reviews every pull request before it is merged. Releases are built and signed by the maintainer, see [Release and distribution](docs/15_release_distribution.md).

## License of contributions

FFinder is available under the [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE) license, at the user's option. Unless you say otherwise, any contribution that you intentionally submit to FFinder is under both licenses, without additional terms. Submit only work that you have the right to license this way.
