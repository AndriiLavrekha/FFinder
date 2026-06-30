# Product Scope and Differentiation

Status: [Inference-heavy design guidance]

## Strategic scope

The project should compete on category outcome, not visual imitation. The category outcome is simple: users type part of a filename/path and get useful results immediately.

The open-source product should focus on these differentiators:

1. Transparent implementation.
2. Documented architecture.
3. Strong security posture.
4. ACL-aware service boundary.
5. Extensible Rust core.
6. Developer automation through CLI/API.
7. Observable index health.
8. Safer remote/federated indexing model.
9. Open plugin architecture.
10. Modern test and benchmark discipline.

## Similarity boundary

Acceptable similarity:

- Fast filename search.
- Search-as-you-type.
- Boolean query concepts.
- Fielded filters.
- Sortable result table.
- File actions.
- CLI/API access.
- Local-first indexing.

Risky similarity:

- Confusable name.
- Confusable logo/icon.
- Pixel-level UI resemblance.
- Copying documentation wording.
- Copying query examples wholesale.
- Copying proprietary database layout.
- Reusing private protocols.
- Reverse engineering non-public behavior.

## Product name

The product name is **FFinder**.

Avoid names, subtitles, package IDs, icons, screenshots, or website copy that imply affiliation with Everything, Voidtools, or any other existing file-search product.

## MVP scope

The MVP must be brutally narrow:

- Windows only.
- NTFS only.
- Filename/path search only.
- Local machine only.
- No content search.
- No remote API.
- No duplicate hashing.
- No AI.
- No plugin system exposed publicly yet.

The MVP is successful only if it can:

1. Enumerate a real NTFS volume.
2. Build a persistent index.
3. Start quickly after index exists.
4. Replay journal changes after downtime.
5. Search millions of entries with low latency.
6. Show results in a basic GUI and CLI.
7. Rebuild safely after journal mismatch.

## V1 scope

- ReFS support.
- Folder indexing fallback.
- More query fields.
- Search history and run history.
- Bookmarks/filters.
- Better sorting.
- Shell actions.
- Installer and service management.
- Basic diagnostic UI.

## V2 scope

- Content indexing for selected folders.
- Property indexing.
- Duplicate discovery.
- HTTP local API.
- Remote indexer prototype.
- Plugin SDK experimental.
- ACL-aware enterprise mode.

## V3 scope

- Cross-machine index federation.
- NAS/server-side indexing agents.
- Policy management.
- Admin dashboard.
- Team deployment.
- Semantic metadata/tags.
- Advanced cleanup workflows.

## Current tool pain points to improve

[Inference]

Potential improvement areas:

1. Security model should be explicit and documented.
2. Remote access should be off by default and TLS-first when enabled.
3. ACL filtering should be designed as a core feature, not an afterthought.
4. Content extraction should use isolated worker processes.
5. Index health should be visible and explainable.
6. Query execution should expose latency and match explanation for debugging.
7. Settings should be versioned and policy-friendly.
8. Enterprise deployment should support config-as-code.
9. Public APIs should be stable and documented.
10. Test corpus and benchmarks should be part of the repo.

## Positioning statement for repository

[Inference]

> This project is an independent open-source Windows file indexing and search engine. It uses documented Windows filesystem APIs to build and maintain a local metadata index for fast filename and path search. The project is not affiliated with Voidtools or Everything.

## Key anti-goals

- Do not start with a web app.
- Do not start with AI or semantic search.
- Do not index content by default.
- Do not require administrator UI sessions.
- Do not mix privileged indexing and normal UI in one process.
- Do not make network file download features default.
- Do not claim compatibility before legal and technical review.
