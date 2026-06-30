# Phase 0 Project Shell Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Create the public-ready repository shell and minimal Rust workspace required by Phase 0.

**Architecture:** Keep implementation minimal: governance docs, policies, CI, and a compileable Rust workspace with one foundational `core-model` crate and one placeholder CLI crate. Do not implement Windows indexing yet.

**Tech Stack:** Markdown, GitHub Actions, Rust 2024 edition, Cargo workspace.

## Global Constraints

- Product name: FFinder.
- License: dual MIT/Apache-2.0.
- MVP platform: Windows.
- Do not add content indexing, remote API, AI, or proprietary compatibility claims.
- Keep unsafe Windows API work out of Phase 0 implementation.

---

### Task 1: Governance and Repository Shell

**Files:**
- Create: `README.md`
- Create: `CONTRIBUTING.md`
- Create: `SECURITY.md`
- Create: `.gitignore`
- Create: `docs/adr/0000-template.md`
- Create: `docs/16_unsafe_code_policy.md`
- Create: `docs/17_clean_room_policy.md`

**Verification:**
- Run `rg -n "FFinder|clean-room|unsafe|security|Apache-2.0|MIT" README.md CONTRIBUTING.md SECURITY.md docs`.

### Task 2: Minimal Rust Workspace

**Files:**
- Create: `rust-toolchain.toml`
- Create: `Cargo.toml`
- Create: `crates/core-model/Cargo.toml`
- Create: `crates/core-model/src/lib.rs`
- Create: `crates/ffinder-cli/Cargo.toml`
- Create: `crates/ffinder-cli/src/main.rs`

**Verification:**
- Run `cargo fmt --all -- --check`.
- Run `cargo test --workspace`.

### Task 3: CI Baseline and Docs Index

**Files:**
- Create: `.github/workflows/ci.yml`
- Modify: `docs/README.md`
- Modify: `docs/05_implementation_roadmap.md`
- Modify: `docs/08_backlog_epics_tasks.md`

**Verification:**
- Run `rg -n "ci.yml|core-model|ffinder-cli|unsafe-code policy|ADR|clean-room" .`.

