# Phase 20 security review and signing handoff

December 22, 2026 · Windows x64 · private Preview 20

**Public release is on hold.** No independent human approval or publisher signature has been obtained. No source, artifacts or signing credentials were sent to a reviewer or a signing service.

## Candidate identity

| Item | Identifier |
| --- | --- |
| Source for review | `d74565d69272fba6fb5b6b606977abe22dfe77c3` |
| Unsigned ffinder.exe SHA-256 | `317eb81909fb9bc1d01616a59578a93bc807d90bf7e5b538412f447fa750df69` |
| Private ZIP SHA-256 | `c77055b387b289801f2ad131f75c5a1cbe3e10a73b083924f5598f305e3f648d` |
| RustSec advisory database | `29d9e4e844651b31bd6068413007e75158cdb6e4` |

These hashes apply before signing. Freeze the reviewed revision, approve the actual input executable and record new hashes after signing. The private checksums cannot authenticate a publisher.

## Automated review and corrections

A separate AI reviewer examined release controls and policy consistency. This was a targeted check, not an independent human security audit of the full application.

| Finding | Change and evidence |
| --- | --- |
| Shipped policy described system-wide indexing | Updated the policy to describe per-account access, folder management, stale metadata and cache privacy. Packaging checks the extracted policy. |
| A damaged installation marker could route an installed startup operation to portable settings | Cross-check the registered path against the reserved user installation location. Resolve alternate path spellings locally. Tests include missing, conflicting and extended Windows paths. Verify live coexistence in a clean account before MSI distribution. |
| Publisher checks stopped before ZIP extraction | Official mode requires a pre-signed executable and separately approved signer thumbprint. It checks the source, staged file, extracted executable hash and signature, and Microsoft runtime signatures. Private packaging remains unsigned. |

Workspace verification passed formatting, strict Clippy and 539 tests, with 11 ignored. All four optimized service integration tests and packaging tests passed. All 24 extracted private ZIP files matched staging. SignTool accepted the six Microsoft runtime DLLs. The unsigned application was rejected by the official gate. A trusted Microsoft DLL served as a positive signature-validation fixture. Wrong signer and missing timestamp checks failed as expected. The full signed application path needs a real publisher-signed candidate.

The full lockfile audit still reports RUSTSEC-2026-0194 and RUSTSEC-2026-0195 for quick-xml 0.38.4 in a Unix dependency branch. Neither matched the resolved Windows x64 application build tree. Of five maintenance warnings, chrono and ttf-parser are in the Windows tree. Recheck the audit at release.

## Independent reviewer checklist

- [ ] Record reviewer identity, review date, source revision, reviewed files, build environment and the executable hash.
- [ ] Verify the [IPC and metadata boundary](25_security_model.md) against the app, IPC and service host sources. Check two real user accounts, elevated clients and sign-out.
- [ ] Review exclusions, folder ownership, cache permissions, interrupted cleanup and diagnostics against the [crash recovery](40_crash_recovery.md) and [local privacy](41_local_security_and_compatibility.md) evidence.
- [ ] Check the tray, Explorer actions, startup registration, installer ownership, repair, and concurrent portable and installed copies. Use the [upgrade report](47_upgrade_and_repair.md) as baseline evidence.
- [ ] Review dependency warnings and Windows unsafe boundaries. Record findings by severity, follow-up owner, retest evidence and any accepted residual risk.
- [ ] Review the [publisher workflow](15_release_distribution.md#publisher-handoff) and release automation. Verify the approved identity independently of the files to be signed.
- [ ] Record an explicit approval or rejection. Reopen review for material code or dependency changes.

## Signing status

The local Windows SDK provides SignTool. Neither Windows personal certificate store contained an in-date code-signing certificate with a private key. The current Azure CLI session required authentication, so managed signing availability remains unknown. No self-signed certificate was generated. Use the approved publisher's signing environment and keep all private keys and credentials there.

The [release checklist](24_alpha_release_checklist.md) still applies. The eight-hour run, two-account verification and clean OS/reboot checks are separate gates.
