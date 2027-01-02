# FFinder Administration

This page is for people who install, upgrade, back up or remove copies of FFinder. For daily use, read the [user guide](21_user_guide.md).

FFinder works per Windows account. It installs no machine service, needs no administrator rights and shares nothing between accounts. `ffinder admin service install` and `start` are disabled. `stop` and `uninstall` remain, to remove a service of a very old build. They need an administrator.

## Where FFinder keeps things

Unless the table says otherwise, the files are in `%LOCALAPPDATA%\FFinder`.

| What | Where |
| --- | --- |
| Installed program | `%LOCALAPPDATA%\Programs\FFinder` |
| Indexed places and exclusions | `folder-roots.ffroots` |
| Saved index | `folder-roots.ffroots.cache` |
| Choice to save the index | `folder-roots.ffroots.cache-policy` |
| Times of the last complete scans | `folder-roots.ffroots.health` |
| File changes, if turned on | `folder-roots.ffroots.changes` |
| Preferences, saved searches, pins and opened files | `profile.ffprofile` |
| Folder sizes, if turned on | `profile.sizes` |
| Update choice and installer log | `updates.txt` and `updates\install.log` |
| Collections, tags, launcher choice and recovery records | `Tools` folder |

None of these files are encrypted. Most contain names and paths, so leave them out of shared backups and support files.

Keep `folder-roots.ffroots.cache-policy` when you back up or restore the settings. Without it, FFinder forgets that saving was turned off.

A `.lock` file can remain after FFinder ends. It does no harm and you do not need to delete it.

## Install

There are three ways. All of them are for the current account only.

| Way | Starts at sign-in | Updates itself |
| --- | --- | --- |
| [PowerShell script](../README.md#install) | Yes, in the background | Yes, if allowed |
| MSI | Only if turned on | Yes, if allowed |
| Portable ZIP | Only if turned on | No |

An upgrade keeps the choice you made. Do not put a portable copy in `%LOCALAPPDATA%\Programs\FFinder`, which belongs to the installer.

Only one copy can run at a time. An installed and a portable copy have separate settings for sign-in and for Explorer, but share the index and preferences of the account.

## Startup and shutdown

Use **Settings → Startup at Windows sign-in**, or these commands in the `bin` folder:

```powershell
.\ffinder.exe admin startup status
.\ffinder.exe admin startup enable    # in the background
.\ffinder.exe admin startup disable
.\ffinder.exe admin shutdown          # stops the background program
```

`shutdown` works only under the account that started FFinder. Exit the icon near the clock first, or it starts the background program again.

If FFinder reports that the sign-in setting does not match, close it and repair the installation with the original MSI. A repair also restores a missing program file.

## Saved index

Use **Settings → Faster start**. To change it from the command line, exit FFinder first:

```powershell
.\ffinder.exe admin cache status
.\ffinder.exe admin cache clear      # delete, but keep saving on
.\ffinder.exe admin cache disable    # delete and stop saving
.\ffinder.exe admin cache enable
```

These commands work on the default settings of the account. If FFinder cannot read the choice, stop it, move the damaged files to a private folder and set the choice again before you start it.

## Upgrade and rollback

**Installed copy.** Use the update in FFinder, run the PowerShell script again, or open the new MSI. Settings, saved searches and the index are kept.

**Portable copy:**

1. Exit FFinder. If it starts at sign-in, turn that off.
2. Copy `%LOCALAPPDATA%\FFinder` to a private place. Keep the old folder too.
3. [Verify](21_user_guide.md#verify-a-download) the new ZIP and extract it to a new folder.
4. Start it. Check a search, your places and your settings. Turn sign-in on again if you want it.
5. Delete the old folder when all is well.

**To go back,** finish or restore any [interrupted file change](23_troubleshooting.md#interrupted-file-change) first, because older versions cannot. Then exit FFinder, restore the copy of the settings and start the old version. Before you go back to a version without the setting **Faster start**, choose **Disable and clear**.

The window and the background program must be the same version. Version 0.8.7 uses protocol 9, like all versions since 0.7.0.

## Remove

1. Finish any interrupted file change.
2. Turn off **File changes** and **Folder sizes** if you used them, and choose **Disable and clear** under **Faster start**.
3. **Installed copy:** uninstall it in **Windows Settings → Apps → Installed apps**. This also removes its sign-in and Explorer entries.
   **Portable copy:** turn off sign-in and the Explorer option, exit FFinder and delete the folder.
4. Your settings stay in `%LOCALAPPDATA%\FFinder`. Delete that folder if you do not need them, your tags or your collections any more.

Deleting files is ordinary deletion. It does not erase them from backups.
