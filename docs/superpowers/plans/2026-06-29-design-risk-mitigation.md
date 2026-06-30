# Design Risk Mitigation Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Convert the design review findings into repository documentation that reduces implementation ambiguity before Rust code begins.

**Architecture:** Add authoritative Phase 0 review, decision log, and open-question docs, then patch existing architecture, roadmap, security, and test documents so the repository has explicit defaults and gates. Keep this documentation-only and avoid inventing implementation code.

**Tech Stack:** Markdown, repository-local docs, Obsidian project memory.

## Global Constraints

- Use documented public Windows APIs only.
- MVP is Windows-only, NTFS-only, filename/path search only, local-machine only.
- No content indexing, remote API, AI, duplicate hashing, public plugin SDK, or Everything/Voidtools branding in MVP.
- Privileged indexing and unprivileged GUI/CLI must stay separated.
- Decisions that still need owner approval must be listed explicitly instead of silently guessed.

---

### Task 1: Add Phase 0 Baseline Docs

**Files:**
- Create: `docs/12_phase_0_review.md`
- Create: `docs/13_decision_log.md`
- Create: `docs/14_open_questions.md`

**Interfaces:**
- Consumes: existing design docs `docs/00` through `docs/11`.
- Produces: implementation gates and decision defaults referenced by later docs.

- [ ] **Step 1: Create Phase 0 review**
  - Add high-impact risks, mitigations, and pre-implementation gates.
- [ ] **Step 2: Create decision log**
  - Record accepted default decisions and decisions requiring human approval.
- [ ] **Step 3: Create open questions**
  - List remaining questions with recommended defaults, owners, and decision deadlines.
- [ ] **Step 4: Verify**
  - Run `rg -n "MVP security|checkpoint|hard link|IPC|query grammar" docs/12_phase_0_review.md docs/13_decision_log.md docs/14_open_questions.md`.

### Task 2: Patch Existing Design Pack

**Files:**
- Modify: `docs/README.md`
- Modify: `docs/03_architecture_design.md`
- Modify: `docs/05_implementation_roadmap.md`
- Modify: `docs/06_testing_and_quality_strategy.md`
- Modify: `docs/07_security_privacy_legal.md`

**Interfaces:**
- Consumes: Phase 0 baseline docs from Task 1.
- Produces: consistent project guidance for implementation agents.

- [ ] **Step 1: Update README index**
  - Add the new baseline docs to the file table.
- [ ] **Step 2: Add architecture gates**
  - Add MVP security mode, data model edge cases, persistence commit ordering, IPC defaults, and query MVP constraints.
- [ ] **Step 3: Re-sequence roadmap**
  - Clarify elevated CLI POC vs minimal service harness and move security/IPC gates earlier.
- [ ] **Step 4: Expand tests**
  - Add crash-order, ACL visibility, IPC compatibility, and query-cancellation tests.
- [ ] **Step 5: Verify**
  - Run `rg -n "system-wide|atomic|tombstone|version negotiation|minimal query" docs`.

### Task 3: Update External Memory And Final Verification

**Files:**
- Modify: `C:/obsidian-vaults/FFinder/Tasks.md`
- Modify: `C:/obsidian-vaults/FFinder/Decisions.md`
- Modify: `C:/obsidian-vaults/FFinder/Open Questions.md`
- Modify: `C:/obsidian-vaults/FFinder/Session Log.md`

**Interfaces:**
- Consumes: repository docs changed in Tasks 1-2.
- Produces: resumable project memory for future sessions.

- [ ] **Step 1: Record docs changed**
- [ ] **Step 2: Record remaining human decisions**
- [ ] **Step 3: Run final verification**
  - Run `rg --files docs`.
  - Run `git diff -- docs`.
  - Run `git status --short`.
