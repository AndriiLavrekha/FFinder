# Repository Guidelines

## Project Structure & Module Organization

This repository is currently a Phase 0 project shell for an independent Windows file indexer. The active design content lives in `docs/`, and the initial Rust workspace lives under `crates/`:

- `docs/README.md` summarizes the design pack.
- `docs/00_project_statement.md` through `docs/10_sources_and_research_map.md` cover scope, architecture, roadmap, testing, security, backlog, and research.
- `crates/core-model/` contains foundational identity/model types.
- `crates/ffinder-cli/` contains the placeholder CLI entry point.

The proposed future layout in `docs/03_architecture_design.md` expands the Rust workspace with modules such as `winfs-usn`, `index-store`, `query-parser`, `query-engine`, `daemon`, `ipc`, and `gui`.

## Build, Test, and Development Commands

- `cargo fmt --all` - format the workspace.
- `cargo clippy --workspace --all-targets` - run Rust lint checks.
- `cargo test --workspace` - run unit and integration tests.
- `cargo run -p ffinder-cli` - run the current placeholder CLI.

Document any new command in the relevant docs file when adding tooling.

## Coding Style & Naming Conventions

For Markdown, use clear headings, short paragraphs, fenced code blocks with language tags, and relative links when referencing repository files. Keep design claims labeled when they are assumptions or inferences, matching the existing docs style.

For future Rust code, use standard `rustfmt` formatting, `snake_case` for functions and modules, `PascalCase` for types, and explicit error types for Windows API and IPC boundaries.

## Testing Guidelines

Follow `docs/06_testing_and_quality_strategy.md`. Planned coverage includes unit tests, parser golden tests, property tests, Windows filesystem integration tests, IPC/service tests, benchmarks, fuzzing, migration tests, and manual release checks.

Name tests by behavior, for example `parses_quoted_phrase_query` or `replays_rename_after_restart`.

## Commit & Pull Request Guidelines

This repository has no commit history yet, so no existing convention is established. Use concise, imperative commit subjects, for example `Add query parser design notes`.

Pull requests should include a short summary, files changed, validation performed, linked issues if any, and screenshots only when UI work is added.

## Security & Clean-Room Guidance

Do not copy proprietary names, UI assets, documentation wording, database formats, or private protocol behavior from other tools. Use public Windows APIs, original docs, original examples, and the security guidance in `docs/07_security_privacy_legal.md`.
