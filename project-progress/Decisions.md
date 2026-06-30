---
project: FFinder
updated: 2026-06-30
---

# Decisions

## 2026-06-30: Initialize Project Progress

Use `project-progress/` as the project-local source of progress state for this multi-step documentation task.

## 2026-06-30: Documentation-Only Scope

The implementation phase guide will create planning artifacts and cross-references only. It will not implement Rust features or change the workspace crates.

## 2026-06-30: First Phase 01 Slice Avoids Unsafe Code

Start Phase 01 with safe Rust scaffolding for USN record parsing and parent/name path reconstruction only. Do not add Windows API calls or unsafe Rust until the Windows API sequence is documented and an unsafe-boundary ADR is accepted.

## 2026-06-30: Project-Owned Rust Verification Path

Use `scripts/verify-rust.ps1` for local verification on machines where PATH resolves non-rustup Rust or MinGW tools first. The script pins rustup stable `RUSTC`, `RUSTDOC`, and a stable target directory without changing machine-global PATH.
