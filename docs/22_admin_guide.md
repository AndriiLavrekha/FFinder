# FFinder per-user administration

Extract the ZIP to a directory controlled by the account using FFinder. Start `bin\ffinder.exe tray` without elevation. This version does not install or start a machine service. Existing installations are left untouched. If an earlier service is still running, it retains its previous access policy. Arrange to stop it separately before testing privacy.

## Startup and shutdown

Use **Settings → Startup at Windows sign-in** to [choose whether to open search, start in the background or stay off](21_user_guide.md#start-ffinder-with-windows). From the extracted folder, use `bin\ffinder.exe admin startup status` to check the current user's sign-in setting. Use `admin startup enable` for background startup or `admin startup disable` to turn it off. Exit the tray and use `bin\ffinder.exe admin shutdown` to stop a remaining background process. Use the same Windows account throughout.

## Installer readiness

The MSI installs under `%LOCALAPPDATA%\Programs\FFinder` and creates a Start menu shortcut. A manual MSI installation leaves the optional startup and Explorer features off. The PowerShell script enables startup on a fresh install and preserves existing choices on upgrade. The MSI owns its own sign-in and Explorer commands and removes them on uninstall. A portable copy registers separately. Disable its commands before moving or deleting it.

Version 0.7.0 uses IPC version 9. Upgrade the UI and background program together. File activity is stored beside the default folder configuration in `folder-roots.ffroots.changes`. Folder trends are in `profile.sizes`. The two options are independent and store unencrypted paths under the Windows profile. They require a local profile. Clear both in Settings before uninstalling if you do not want them retained.

The default MSI application directory is reserved for installed copies. Keep portable copies elsewhere. If the registration marker disagrees with that path, startup management stops and requests repair. The installed app checks that the actual sign-in command matches the Windows Installer feature state. If startup reports a mismatch, close FFinder and repair the installed package with its trusted original installer. Check startup status again. Repair can restore a missing application file and the per-user sign-in command. If the installer package is locked, release the lock and retry. Close the tray and background process before upgrades to avoid deferred file replacement. Real installation and removal still require clean-machine verification.

For a portable upgrade, first exit the tray and shut down the old host. Extract the new ZIP to a separate directory. Keep the previous ZIP and a backup of your profile until search, exclusions and settings are verified. If you enabled login startup, disable it before removing the old directory and re-enable it from the new location. Follow the [cache downgrade guidance](23_troubleshooting.md#returning-to-preview-10-or-11) before returning to older previews.

## Settings and migration

The background process stores folder roots in `%LOCALAPPDATA%\FFinder\folder-roots.ffroots`. The GUI stores preferences in `profile.ffprofile` in the same directory. Check permissions before using a redirected profile. Do not copy a shared root list into a user profile automatically. Review each path in Settings.

The optional `folder-roots.ffroots.health` file beside the root configuration stores last-successful scan summaries. Each record contains a root position, UTC time, entry count and duration. It contains no paths, queries or root names. Changing or restoring a configuration may invalidate the summary. If recovery history is unavailable, stop the application and move the checkpoint aside before restarting. The next complete scan recreates it. A custom root configuration reserves the corresponding `.health` sibling path.

The host reserves its per-user pipe and opens a sibling `.lock` file with exclusive sharing before reading settings. An empty lock file can remain after shutdown. The open handle determines ownership. If another host is active, reconnect or shut it down normally. Deleting a lock file is unnecessary.

### Snapshot storage and privacy

For the default local profile, cached search data is under `%LOCALAPPDATA%\FFinder\folder-roots.ffroots.cache`. The durable setting is in its sibling `folder-roots.ffroots.cache-policy`. Keep that policy file when backing up or restoring the configuration. Deleting the disposable directory alone never enables caching after opt-out. Exclude the cache directory from support bundles and shared backups.

Settings controls the running service. The command-line alternative is `bin\ffinder.exe admin cache status` or, after closing the tray and stopping the host, `admin cache enable`, `admin cache clear`, or `admin cache disable`. Disable clears saved indexes. These commands apply to the default configuration.

If the policy is unreadable, stop FFinder and inspect both paths. Preserve unrelated files. Move damaged data to a private location and choose the desired cache setting before restarting. A rollback to a version without cache controls leaves the new files behind. Disable and clear before rolling back if you do not want them retained.

### Upgrade and rollback

1. Record the current version and whether login startup is enabled. Exit the tray and use the old executable's `admin shutdown` to stop the background process. Check that the old service no longer answers `status`.
2. Back up the user profile and root configuration to a user-private location. Keep the existing portable folder. Extract the new ZIP separately and verify its checksum.
3. Open the new executable. Check one known filename, file size, UTC date, the tray icon and the root list. If the executable moved, update login startup with the new executable only if previously enabled.
4. If search, startup or settings fail, exit the new tray and stop its service. Restore the matching profile and root list, move the optional health checkpoint aside, then start the prior build. Recheck the same filename and restore the old startup path if needed.

Removing an extracted folder leaves profile data intact. Disable login startup before removing the application.

## Release Review

Before publishing a public alpha, review:

- package contents include license and notice files;
- release notes list known limitations;
- unsigned artifacts are clearly labeled;
- checksums are attached;
- telemetry remains absent;
- service/IPC/security limitations are explicit.
