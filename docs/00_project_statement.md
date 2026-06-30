# Project Statement

Status: [Inference-heavy draft]

## Refined project objective

Build **FFinder**, an independent, open-source, Windows-native file indexing and search utility that delivers Everything-class speed for filename and path search while improving transparency, security, extensibility, and developer usability.

The product should provide near-instant search across large local Windows filesystems by using documented Windows filesystem APIs, especially NTFS/ReFS metadata enumeration and change journals, instead of relying on slow recursive directory scans. It should expose a fast GUI, a scriptable CLI, a local API, and eventually secure remote/federated indexing capabilities.

The goal is not to copy Everything. The goal is to create a legally and technically distinct open-source search/indexing platform that serves the same user need: finding files and folders immediately, at scale, with low resource usage and predictable behavior.

## Product identity

The project should have its own name, visual identity, query language documentation, data model, IPC protocol, database format, settings model, website copy, and UI decisions.

The product name is **FFinder**.

[Inference] A safe positioning statement:

> A privacy-first, open-source Windows file indexer and launcher built for instant local search, developer workflows, automation, and secure team-scale indexing.

## User problems to solve

1. Native Windows Search can feel slow, opaque, and unreliable for developer and power-user workflows.
2. Existing fast file search utilities are not fully open-source or easily extensible.
3. Teams need scriptable, observable, policy-controlled indexing for local disks, network shares, build artifacts, large codebases, and asset repositories.
4. Users want instant filename search without handing file metadata to a cloud service.
5. Developers need CLI/API integration for build systems, automation, log discovery, cache inspection, and file lifecycle tooling.

## Product principles

- Fast by architecture, not by UI trickery.
- Local-first and private by default.
- Open-source implementation using documented public APIs.
- Service/client separation for privilege boundary and operational control.
- Filename/path search excellence before content/semantic features.
- Clear degradation modes for unsupported filesystems, offline volumes, and stale network paths.
- Auditable security model for local and remote access.
- Extensible architecture without requiring plugins to run inside the trusted core.

## What success looks like

[Inference]

A first credible release should be able to index millions of local NTFS file/folder entries, restart quickly, replay filesystem changes made while the app was closed, update visible results while typing, and expose the same core engine through GUI and CLI.

A later mature release should support ReFS, network/folder indexes, property indexing, content indexing, duplicate discovery, secure remote access, plugin-based extractors, and enterprise deployment patterns.

## Core technical bet

[Inference]

The project should use Rust for the core indexing engine, query engine, persistent metadata store, service, CLI, and most system integration. Windows-specific API calls should use the `windows` or `windows-sys` crate. UI can initially use a pragmatic Rust-friendly toolkit, while the backend remains UI-independent.

## Primary risk

The primary risk is not writing the search box. The primary risk is safely and correctly maintaining a large, mutable filesystem index across volume changes, journal resets, renames, moves, ACL changes, removable disks, network shares, crashes, migrations, and mixed privilege contexts.
