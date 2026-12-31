# Repository Guidelines

FFinder is a Windows file search program in Rust. Releases are public. Read `project-progress/Progress.md` for the current state, and [CONTRIBUTING.md](CONTRIBUTING.md) for the rules that apply to everyone.

## Structure

- `crates/` holds the Rust workspace. [docs/README.md](docs/README.md#how-the-code-is-organized) lists each crate.
- `docs/` holds the documents. The index separates current documents from historical ones. Do not update the historical ones.
- `docs/adr/` holds the architecture decisions.
- `installer/` and `scripts/` build, check, package and sign releases.

## Commands

- `.\scripts\verify-rust.ps1` runs the format check, Clippy and all tests with the rustup toolchain. Run nothing else beside it.
- `cargo test -p ffinder-query-engine parses_quoted_phrase_query` runs one test.
- `.\scripts\test-release-packaging.ps1` checks the ZIP and MSI. Run it after changes to packaging, packaged documents, workflows or issue templates.

## Style

- Rust: standard `rustfmt`, explicit error types at Windows and pipe boundaries, tests named by behavior such as `replays_rename_after_restart`.
- Documents: plain words, short paragraphs, relative links, and the exact labels of the window in bold. Mark what is not tested.
- Commits: short and imperative, such as `Add query parser design notes`.
- Pull requests: summary, checks that ran, linked issue, and a screenshot with invented files if the window changed.

## Security and clean-room

- Only the service role reads the index. Clients ask it over the named pipe.
- New unsafe code needs an ADR first, see `docs/16_unsafe_code_policy.md`.
- Never commit secrets, private paths or the update key.
- Do not copy names, assets, texts, formats or private protocols of other products, see `docs/17_clean_room_policy.md`.
