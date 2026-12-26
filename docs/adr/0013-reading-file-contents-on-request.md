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
