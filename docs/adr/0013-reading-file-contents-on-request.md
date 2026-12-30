# ADR 0013: Reading File Contents on Request

- Status: Accepted
- Date: 2026-12-24
- Related: ADR 0012 (file actions boundary)

## Context

Two features need more than names, sizes and dates. A preview shows a picture
or the start of a text file. A duplicate check has to compare contents,
because files of equal size are often different. The files can come from
anywhere, so decoding pictures is a risk.

## Decision

1. Only the window reads contents, with the rights of the signed-in user, and
   only after the user asks: one file for a preview, one folder for a duplicate
   check. The service and the index never do.
2. Contents stay in memory. They are not saved, logged or sent.
3. **Windows makes the pictures.** `IThumbnailCache::GetThumbnail` runs with
   `WTS_REQUIRESURROGATE`, so that the decoder works in a separate Windows
   process and not in FFinder. `WTS_FORCEEXTRACTION` with
   `WTS_EXTRACTDONOTCACHE` keeps the result out of the thumbnail cache of
   Windows. FFinder gets finished pixels and checks their size.
4. The text preview reads at most 64 KB.
5. **Duplicates are compared byte by byte.** A hash of the first and last 64 KB
   only sorts out files that differ. Nothing is called a duplicate because of a
   hash.
6. Several names of one file (hard links) are not duplicates, because removing
   one frees nothing. `GetFileInformationByHandleEx` with `FileIdInfo` tells
   them apart.
7. Files that are only online are skipped, because reading them would download
   them.
8. One copy of every file always stays unselected in the duplicate list. Files
   go only to the Recycle Bin, after the question of ADR 0012.
9. The new unsafe calls are in `crates/ffinder-app/src/file_actions.rs`, behind
   the same safe trait.

## Alternatives considered

- **A picture decoder in FFinder:** a new dependency that would read untrusted
  files in the process of FFinder, and without videos or PDF files.
- **`IShellItemImageFactory`:** simpler, but it stores every preview in the
  thumbnail cache.
- **A cryptographic hash:** also reads every byte, needs a new dependency, and
  proves less than a comparison.

## Consequences

- A file type has a picture preview only if Windows can show a thumbnail of it.
- The duplicate check covers files of at least 1 MB and leaves out folders of
  Windows and of programs, unless the user starts inside one.
- In 0.7.0 the minimum size is adjustable. The search starts at 1 MB.
  The worker verifies distinct identities and matching contents again after
  confirmation. Any failed verification stops the batch. A path can still
  change between the last check and the Windows shell operation.

## 0.7.0 document previews

The window reads at most 8 MiB of an archive or document plus one byte for
the size check. It limits expansion of the selected XML or PDF text stream
to 1 MiB and displays at most 64 KiB of text. ZIP and JAR previews list up
to 200 names. Office and OpenDocument previews read selected XML parts.
The PDF reader handles simple literal text in supported streams. It does
not execute embedded code, write archive members to disk or follow links.

## 0.8.0 milestone B amendment (2026-12-30)

1. **On-demand content search (B3).** Content scans run only after the user explicitly clicks **Start** on a reviewed scope and never during live typing, tab restore, smart-folder evaluation, or preview. Plain-text matching streams UTF-8 and BOM-marked UTF-16 incrementally up to 32 MiB per file, 1 GiB read per job, 10,000 candidates, 1,000 hits, and 4 KiB per snippet. Supported document formats (`pdf`, `docx`, `pptx`, `xlsx`, `odt`, `ods`, `odp`) run strictly inside the restricted out-of-process extraction worker governed by [ADR 0015](0015-isolated-extraction-and-local-search.md) (5 s per-document deadline, 128 MiB Job Object memory limit, 8 MiB input, 1 MiB expanded text, 64 KiB excerpt). Partial excerpts report **No match in excerpt** rather than claiming a whole-document miss. No `content:` query, document text, or snippet is persisted, logged, or sent over IPC.
2. **Explicit comparison (B4).** File and folder comparison runs only on two explicitly chosen local entries. Text diff caps at 2 MiB per side, 20,000 lines per side, and 2,000,000 edit steps. Streamed byte verification caps at 4 GiB per job. Same size and modified time never count as verified equal. Denied, excluded, ambiguous, or interrupted descendants propagate as **Unknown**, never missing. JSON reports exclude absolute root paths, raw OS errors, and file contents, and publish without replacement under [ADR 0014](0014-local-file-tools.md).

## 0.8.0 milestone C amendment (2026-12-30)

Cleanup suggestions (passive `.lnk` parsing and single-file Recycle Bin writes with the documented check-to-shell race), orientation-aware similar photo review (session-only fingerprints and at most 32 cached `256 x 256` RGBA thumbnails cleared on close), and streaming ZIP/JAR inspection, integrity testing, creation, and extraction follow [ADR 0016](0016-cleanup-similar-photos-and-archives.md). All untrusted `.lnk`, image, and ZIP decoding executes inside the B3 Low-IL restricted worker (`crates/ffinder-app/src/extract.rs`).
