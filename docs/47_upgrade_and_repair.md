# Phase 18 upgrade and repair

December 22, 2026 · Windows x64 · private Preview 18

## Live evidence

The non-elevated local Windows account passed the clean-state checks in [the lifecycle harness](../scripts/test-msi-lifecycle.ps1). No existing app, service, profile, shortcut, product marker or startup command was present. The VM remained off. Both real MSI packages were generated locally and checked against their manifests. The installed executables matched these SHA-256 digests.

| Product version | Executable SHA-256 |
| --- | --- |
| 0.0.17 | `30d1d9ee5e39dff1c35bead3bb2d773832d59ccf622be78aa0de36472d2061c3` |
| 0.0.18 | `988959b7cf8ae595ff45d79c17e90a691c31927b7e4a8883fcbd9614bb03d04e` |

| Step | Result |
| --- | --- |
| Install 17 | Exit 0. Startup was off and enabling it succeeded. |
| Lock the installed executable | The test harness detected sharing violation 32 before attempting replacement. |
| Hold the incoming MSI open exclusively | Windows Installer returned 1619. Preview 17 still matched its hash and the startup setting and test profile were intact. |
| Release and upgrade | Exit 0. The installed hash changed to Preview 18 and startup remained enabled. |
| Damage the installed sign-in command | Startup status returned an error with repair guidance despite the enabled MSI feature. |
| Move the installed executable aside and repair | Windows Installer /fpu returned 0 and restored the exact executable, quoted login command and startup state. |
| Attempt downgrade | Exit 1603 with the expected newer-version message. Preview 18 stayed intact. |
| Uninstall, reinstall, uninstall | All three exited 0. Reinstall defaulted to startup off. Enable and disable both worked. |

The filter profile and cache opt-out hashes were preserved. After uninstall, all three retained settings files matched a known test profile and were moved under the temporary evidence directory. Final checks found no active app, profile, installer marker, shortcut, startup value or service. Windows logs and the temporary evidence, including the pre-repair binary, remain local.

The executable check belongs to the test harness. A direct MSI launch with a running app may still prompt or defer replacement until reboot. The locked source package failed before installation began, so rollback after a mid-transaction failure remains unverified.

## Other checks

Formatting, strict Clippy and 537 active tests passed. Eleven were ignored. All four optimized service integration tests passed. Eight MSI fixtures passed database checks. Preflight rejects identical executable hashes when recovery testing is requested. The portable ZIP passed access-denial recovery, rename, delete, shutdown and Preview 17 → 18 → 17 checks with two synthetic locations, exclusions, a saved filter and caching.

## Reproduction

Read-only preflight with the two trusted local test builds

```powershell
.\scripts\test-msi-lifecycle.ps1 -Before target/phase17-msi-test -After target/phase18-msi-test -ExerciseRecovery
```

Adding `-Execute` installs software, sets the optional login entry, simulates damage, repairs, and removes the test installation. Use a clean test account, preferably on a disposable system. The first package must support the installed startup feature and the second must support startup command verification. The harness stops on failures for inspection. Keep verbose logs private.

The unsigned MSI remains withheld. Additional gates include clean OS prerequisites, actual sign-in, running-process upgrade behavior, two-account isolation, long endurance, independent review and trusted signing.
