# FFinder Troubleshooting

Find your problem below. If nothing helps, [report it](https://github.com/AndriiLavrekha/FFinder/issues) with your FFinder version and Windows version. `.\ffinder.exe --version` in the `bin` folder shows the first.

| Problem | Go to |
| --- | --- |
| The window says that the service is unavailable | [Service unavailable](#service-unavailable) |
| I cannot find the icon, or FFinder does not stop | [Icon, window and exit](#icon-window-and-exit) |
| A file is missing, or an old one is still listed | [Missing or old results](#missing-or-old-results) |
| A folder is offline or `stale` | [A folder is offline or stale](#a-folder-is-offline-or-stale) |
| The shortcut does nothing | [Keyboard shortcut](#keyboard-shortcut) |
| A search is refused | [Invalid query](#invalid-query) |
| FFinder refuses to change files or to update | [Interrupted file change](#interrupted-file-change) |
| An update fails | [Updates](#updates) |
| Saved files cannot be cleared | [Clearing the saved index fails](#clearing-the-saved-index-fails) |
| Windows warns about the program | [Windows warning](#windows-warning) |

The commands below run in the `bin` folder of FFinder. For an installed copy, that is `%LOCALAPPDATA%\Programs\FFinder\bin`.

## Service unavailable

The "service" is FFinder's background program. The window connects again by itself, first after a second and later at most every 30 seconds. If that does not help:

1. Right-click the FFinder icon near the clock and choose **Start service** or **Refresh connection**.
2. Choose **Exit FFinder** and open it again.
3. Run `.\ffinder.exe status`. The command line must run under the same Windows account as FFinder. Exit code 3 with `code=service_unavailable` means that nothing answers.

If a start reports that `LOCALAPPDATA` is missing, your Windows profile has a problem. FFinder does not use a shared folder instead.

If this began after an upgrade, an older copy may still be running. Exit it, run `.\ffinder.exe admin shutdown` from the older copy, then start the new one.

## Icon, window and exit

- **No icon.** Look for a blue magnifier with an F under **Show hidden icons**. Opening FFinder again also brings back the window. The command `ffinder gui` opens a window without an icon.
- **The icon is gone after Explorer restarted.** FFinder tries three times to put it back. If that fails, the window offers **Exit FFinder**. Exit and open it again.
- **FFinder keeps running after I close the window.** That is intended. **Exit FFinder** in the icon's menu stops the window and the background program.
- **FFinder does not exit.** It refuses while it changes files. Let the change finish, then exit.

## Missing or old results

1. Open **Index status**. Check that the folder is listed and not offline, and that nothing was left out.
2. Check the exclusions of the place in Settings, and that indexing is not paused.
3. Wait a moment. The first scan of a large drive can take several minutes, and a search can miss its files until then. Later, changes can take a few seconds. During a full scan they wait until it ends.
4. Select **Rescan** next to the place, or **Rescan all**.

FFinder sees only what your account can open. It does not list files in folders that Windows refuses to show it.

From the command line, `.\ffinder.exe folders rebuild <id> --force` reads one place again. `.\ffinder.exe folders` shows the IDs.

## A folder is offline or stale

`offline` means that the folder cannot be reached. Connect the drive or network share under the same drive letter or path, then select **Refresh**. A mapped network drive must be available to your own Windows account.

`stale` on the command line means that FFinder cannot promise a complete list. The window says why:

- **Checking for changes:** a scan or check is running or waiting. Wait a moment and select **Refresh**. If it stays, FFinder cannot watch this place, as on some network shares, and checks it regularly instead.
- **Partly indexed:** some folders could not be read, or a limit was reached. A whole drive usually stays so, because Windows protects some system folders. A rescan does not change that, although `diagnostics repair-plan` suggests one.

## Keyboard shortcut

The shortcut works only while the FFinder icon is near the clock. **Settings → Keyboard shortcut** says if another program uses the same keys. Choose others there.

## Invalid query

The command line ends with exit code 4 if it cannot read the search.

- Known terms are `ext:`, `type:`, `size:`, `modified:`, `path:`, `in:`, `within:` and `regex:`. Any other word before a colon is refused. Put the text in quotes to search for it as it is.
- `in:` and `within:` need a full folder path, such as `within:"C:/Projects"`. For part of a path, use `path:`.
- `tag:` and `content:` work in the window only.
- Start with one word and add terms one at a time.

## Permission denied

Exit code 6 means that the background program refused the request. Use the Windows account that started FFinder, and do not mix a normal and an administrator window.

## Interrupted file change

After a crash or power cut during a rename, move or copy, FFinder refuses further changes, the Recycle Bin and updates. Search still works. Open **Tools → Review recovery…** and finish the change or restore the originals.

If a file was replaced or deleted in the meantime, FFinder cannot restore it. **Export and acknowledge…** saves the record with the names, so that you can sort it out by hand, and lets FFinder continue.

A copy that was cut off can leave a `.ffinder-*.tmp` file in the destination folder. You can delete it.

## Updates

- **FFinder finds no update.** Checks use `curl.exe` from Windows, which ignores the Windows proxy settings. On such a network, download the new version from [Releases](https://github.com/AndriiLavrekha/FFinder/releases/latest).
- **There is no Install button.** Only a copy installed with the MSI can update itself.
- **The update fails.** The old version stays. Close all FFinder windows and commands, also `ffinder mcp` in an AI client, and try again. The log is `%LOCALAPPDATA%\FFinder\updates\install.log`.

## Clearing the saved index fails

Another program may have a file open, for example a backup. Close it and try the same button in **Settings → Faster start** again. FFinder also continues an unfinished cleanup at its next start.

Do not delete the marker files in that folder yourself. They stop old results from coming back. Names and paths can stay on the disk until the cleanup succeeds.

## Windows warning

Windows may warn because the program has no Windows code-signing certificate. Download it only from the [project's releases](https://github.com/AndriiLavrekha/FFinder/releases) and [verify the download](21_user_guide.md#verify-a-download).

## Collect information for a report

```powershell
.\ffinder.exe diagnostics collect --output json
.\ffinder.exe diagnostics bundle .\ffinder-support
```

Add a log with `--include-log <file>`, up to 1 MiB each. **Read the result before you share it.** It can contain folder paths and the ID of your Windows account.
