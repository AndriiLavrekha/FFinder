# FFinder User Guide

This guide describes FFinder 0.8.5. FFinder is an early preview, so read the [known limitations](26_known_limitations.md) before you rely on it.

- **Start:** [Install and open](#install-and-open) · [Choose what to index](#choose-drives-and-exclusions) · [Start with Windows](#start-ffinder-with-windows)
- **Search:** [Search](#search) · [Results and keyboard](#results-and-keyboard-shortcuts) · [Tabs and saved searches](#tabs-filters-and-saved-searches) · [Explorer](#search-from-explorer)
- **Work with files:** [Disk space](#disk-space) · [File tools](#file-tools) · [Compact launcher](#compact-launcher) · [AI clients](#mcp-server--local-read-only-api)
- **Look after it:** [Index status](#index-status-and-rescans) · [Faster start](#faster-start) · [History](#history-and-opened-files) · [Updates](#updates) · [Settings file](#settings-file) · [Diagnostics](#diagnostics) · [Verify a download](#verify-a-download)

## Install and open

The [README](../README.md#install) explains the installer. Use a standard Windows account and do not run FFinder as administrator. Each Windows account has its own index and settings in `%LOCALAPPDATA%\FFinder`.

To use the portable ZIP, extract all of it to a local folder and open `bin\ffinder.exe`. Keep the files next to the program where they are.

FFinder has two parts: the window, and a background program that indexes your files.

- **Closing the window hides it.** Indexing goes on.
- **To open it again,** click the blue magnifier with an F near the clock, or press **Ctrl+Alt+F**. Windows may put the icon under **Show hidden icons**.
- **To stop FFinder,** right-click the icon and choose **Exit FFinder**. This stops the background program too.

The icon's menu also has **Index status**, **Refresh connection**, **Restart service** and **Shut down server**. The "service" and "server" are the background program.

### Start FFinder with Windows

In **Settings → Startup at Windows sign-in**, choose what happens each time you sign in to this account:

- **Open the search window** starts FFinder and shows search.
- **Run in the background** starts indexing and shows only the icon near the clock.
- **Off** leaves FFinder closed until you start it.

The change applies from your next sign-in. If you use the portable ZIP, choose **Off** before you move or delete it, and turn it on again from the new place.

## Choose drives and exclusions

FFinder asks what to index when you open it for the first time. To come back later, select **Settings → Add drives or folders**.

1. **Drives.** Fixed drives are selected and removable drives are not. Windows may call an external SSD a fixed drive. FFinder remembers the drive letter, so another disk with the same letter is indexed too.
2. **Folders.** To index only some folders, clear the drive and drop the folders on the window. You can also paste full paths such as `D:\Photos`, one per line. Do not add a folder that is already inside another one.
3. **Exclusions.** The list starts with `$Recycle.Bin` and `System Volume Information`. The rules apply to every place you add now.
4. Select **Start indexing**. You can search at once. **Found so far** counts the files until the first scan ends.

| Rule | What FFinder skips |
| --- | --- |
| `Private` | Files or folders named Private, at any depth |
| `*.tmp` | Names that end in .tmp |
| `Users\Shared` | Paths that start with Users\Shared, which includes Users\SharedOld |

Upper and lower case do not matter. To change the rules later, select **Exclusions** next to a place in Settings. Its results disappear until FFinder has read it again.

**Remove** in Settings stops indexing a place. It never deletes your files.

To let the PC rest, go to **Settings** and choose **Pause for 15 min**, **Pause for 1 hour** or **Pause until resumed**. Search still works, but results can be out of date until you select **Resume indexing** or the time is over.

FFinder reads only what your account can open. One place can hold up to 20 million entries and 64 folder levels, and all places share a memory limit. **Index status** tells you if something was left out.

## Search

Type part of a name or folder. Results change as you type, and several words must all match. If the box is empty, you see all files, sorted by folder.

| Type | To find |
| --- | --- |
| `report 2026` | Both words, in the name or folder |
| `"annual report"` | Exactly this text |
| `report -draft` | Names and folders without a word |
| `ext:pdf,docx` | Some file types |
| `type:folder` | Folders. Also `file`, `document`, `picture`, `video`, `audio`, `archive`, `app` and `code` |
| `size:>100MB` | Larger files and folders. Units are B, KB, MB, GB and TB. 1 KB is 1000 bytes |
| `size:big` | At least 100 MB. Also `huge` for 1 GB, and `empty` |
| `modified:week` | Changed in the last 7 days. Also `today`, `yesterday`, `month` for 30 days and `year` for 365 |
| `modified:>=2026-01-01` | Files changed since a date, in local time |
| `path:projects` | Files inside folders with this name |
| `in:"C:/Projects"` | Directly inside this folder. Needs the full path |
| `within:"C:/Projects"` | Anywhere inside this folder. Needs the full path |
| `tag:invoices` | Files with one of your [tags](#tags) |
| `content:"payment due"` | Text inside files. FFinder [asks first](#search-file-contents) |
| `regex:^report-[0-9]+` | A pattern for names and folders, up to 128 bytes |

The **?** button shows examples. The buttons under the search box, such as **Pictures**, add the matching `type:` term.

**Everyday words.** Type `report last week` or `big videos`, and FFinder offers the filter as a button. It does not apply it by itself, because the words can also be part of a name.

**Typos.** If nothing matches, FFinder looks for a word that is one typo away: `reprot` finds `report`. A line above the results says which words it used. Text in quotes is never corrected.

**Order.** The best match comes first. That means names equal to your words, then names that start with them, then the rest. Files in `AppData`, `Windows`, `node_modules` and folders that start with a dot come after your own. Files that you opened from FFinder before come first if their name matches. Select a column heading to sort by it, and **Sort → Best match** to go back.

**Live results.** Leave a search open to follow changes. The list refreshes when the index changes and keeps your selected file if it is still there.

## Results and keyboard shortcuts

Double-click a result to open it, or right-click it for all actions.

| Key | Action |
| --- | --- |
| **Ctrl+Alt+F** | Open or hide FFinder from any program |
| **Down** / **Up** | Select a result |
| **Enter** | Go to the best match. Again: open it |
| **Ctrl+Enter** | Show the file in its folder |
| **Space** | Preview the file. **Up** and **Down** go on to others |
| **Ctrl+C** | Copy the files. In a text field you get their paths |
| **Ctrl+Shift+C** | Copy the path as text |
| **F2** | Rename |
| **Delete** | Move to the Recycle Bin, after a question |
| **Ctrl+K** | Open **Tools** |
| **Ctrl+T**, **Ctrl+Tab**, **Ctrl+W** | New tab, next tab, close tab |
| **Escape** | Back to the search box. Again: clear it |

Hold **Ctrl** to select several results, or **Shift** to select a range. You can drag them into a folder, an email or a chat. FFinder copies them and never moves them.

**Preview** shows the start of a text file, a picture, the list of files in a ZIP or JAR, or text from PDF, Office and OpenDocument files up to 8 MiB. Files that are only online are not downloaded.

**Recycle Bin.** FFinder never deletes a file for good. If Windows cannot put a file in the Recycle Bin, for example on a network share, it stays where it is.

**Columns.** Right-click a column heading to choose columns, and drag its edge to change the width. In a narrow window, each result takes two lines instead. For a folder, **Size** is the total of all indexed files inside.

**The shortcut.** Change **Ctrl+Alt+F** or turn it off in **Settings → Keyboard shortcut**, which also says if another program uses the same keys. It works while the FFinder icon is near the clock. On keyboards with AltGr, AltGr+F counts as Ctrl+Alt+F.

## Tabs, filters and saved searches

- **Tabs.** Each tab keeps its own search and order while FFinder runs.
- **Filters** combines file type, extensions, folder, size and dates, and adds the terms to your search. You can edit them there.
- **Saved** keeps the current search under a name and runs it again when you open it. For example, save `type:document modified:week` for the documents of the last seven days. It also lists files and folders that you pinned with **Pin or unpin** in the right-click menu.

## Search from Explorer

Turn this on under **Settings → File Explorer**. Then right-click a folder and choose **Search with FFinder**. On Windows 11 it may be under **Show more options**. FFinder finds only files in places that you indexed. Turn the option off before you move or delete a portable copy.

## Disk space

Select the pie chart button next to the search box, or right-click a folder and choose **Show what fills it**.

- **Bars** lists the largest folders and files. Select a folder to look inside. **Backspace** goes up one folder.
- **Map** shows every file as a rectangle inside its folders. Larger means more space, and colors show the type. Point at one for its size and path, and double-click it to open the file.
- **Review files** runs ready-made searches, for example for older downloads.
- **Where did my disk space go?** compares folder sizes over time. It needs [folder sizes](#history-and-opened-files) turned on.

### Find duplicates

**Find duplicates** compares files of the same size byte by byte, in the folder you see or in all places. It starts at 1 MB, and you can change that. Folders of Windows and of programs are left out unless you start inside one. Select the copies you do not need, or **Select all but the oldest copy**. One copy always stays, and FFinder compares the files again just before it moves anything to the Recycle Bin.

### Cleanup suggestions

**Cleanup suggestions…** has six lists. Check each file before you remove it.

| List | What it finds | What you can do |
| --- | --- | --- |
| Empty folders | Folders with nothing in them | Show in Explorer |
| Broken shortcuts | Shortcuts to a missing file on a fixed drive | Recycle the shortcut |
| Large temporary files | 100 MB or more | Recycle |
| Old installers | 90 days or older | Recycle |
| Older downloads | 90 days or older, in the Downloads folder you enter | Recycle |
| Build directories | `target`, `bin` and `obj` in the project folders you enter | Show in Explorer |

### Similar photos

**Similar photos…** groups pictures that look alike. Move the slider to be stricter or looser. Nothing is selected for you, and one picture of each group must stay. The match is an estimate, so look at the pictures first.

## File tools

Select results and press **Ctrl+K**, or choose **Tools**. Type to find an action. If nothing is selected, some tools ask what to work on: the shelf, a folder or the current search.

Three rules apply to all tools:

- They read or change files only after you start them.
- They never overwrite a file.
- They check each file again just before they change it. If it was replaced in the meantime, they stop.

### File shelf

The shelf collects files from several tabs. Use **Add to shelf** in the right-click menu, then reorder, drag or copy them, or save the list as a collection. Clearing the shelf never touches the files.

### Rename, move and copy

**Rename…**, **Move to…** and **Copy to…** show every new name before anything happens. Rename can find and replace text, add a prefix, a date or numbers, and change upper and lower case.

- **Undo last rename…** takes the last rename back. If one of the files was edited since, it refuses the whole undo.
- **Review recovery…** appears in Tools for a change that was interrupted, for example by a power cut. Finish it or restore the originals. Until you decide, FFinder refuses other changes and updates.
- **Copy to…** leaves out what your exclusions leave out, and shows how many items that is.
- **Use current query** works on all results of the search, up to 1,000. Every place must be **Up to date**, so that no file is left out. If a place is **Partly indexed**, as whole drives usually are, select the files instead.

### What's using this file?

This lists the programs that keep one file open, as far as Windows knows them. It sees only programs in your own Windows session. An empty list does not prove that the file is free.

### Tags

**Tags…** gives files your own labels. The files are not changed. Search with `tag:name` or `tag:"two words"`. Tags follow a file that you rename or move in FFinder. If another program moved it, open **Missing items** and choose **Relink**.

### Search file contents

**Search file contents…** looks for exact text in the files you choose. You can also type `content:"text"` in the search box and press **Enter**. FFinder shows which files it would read and waits for **Start**.

It reads plain text files and PDF, Word, PowerPoint, Excel and OpenDocument files. What you typed and what was found are forgotten when you close the dialog. Many PDFs cannot be read, and only the first slide of a PowerPoint file is. See [the limits](26_known_limitations.md#file-tools).

### Compare

**Compare…** shows the differences between two files or two folders.

- For folders it first compares size and date. Files of equal size are marked **Unverified** until you select **Verify bytes**.
- You can copy what is missing to either side. A different file gets a new name next to the old one.
- **Export JSON report** saves the result without full paths.

### ZIP and JAR files

**Inspect archive…** lists and searches the names inside a ZIP or JAR, tests it, and extracts the files that are listed to a new folder. **Create ZIP…** packs the selected files. Files that came from the internet keep that mark when you extract them.

### Convert pictures

**Convert images / PDF…** turns PNG into JPEG or WebP, JPEG into PNG or WebP, or up to 64 pictures into one PDF. The result is a new file, and FFinder opens it once to check it.

### Limits

| Tool | Limit |
| --- | --- |
| Rename, move, copy | 1,000 items at once. Rename and move: single files on one local NTFS drive |
| File contents | Text files up to 32 MiB and documents up to 8 MiB each. 1 GiB, 10,000 files and 1,000 hits in all |
| Compare | Text up to 2 MiB and 20,000 lines per side. Byte check up to 4 GiB |
| Similar photos | 2,000 pictures |
| Archives | Under 4 GiB and up to 4,096 files. No password, split or ZIP64 archives |
| Pictures to PDF | 64 pictures, 24 MiB in all |
| Tags | 512 tags on 10,000 files |

## Compact launcher

The launcher is a small version of the search. To use it, go to **Settings → Keyboard shortcut** and change **Shortcut opens:** to **Compact launcher**. Your shortcut then opens it instead of the full search.

It finds files, installed apps, FFinder's tools and pages of Windows Settings. Type `=` first to calculate, for example `=(12 + 8) * 3` or `=5 GB in MiB`. Calculations stay on your PC and are not saved.

Programs, scripts and unknown files are shown in their folder instead of being started.

## MCP server & local read-only API

`ffinder mcp` lets an AI client that you set up search your index. MCP is a standard way to connect such clients to tools. The server cannot change files, opens no network port and runs only while the client runs it.

> **The client may send what it receives to its provider.** That can include file names, folders and text. Give it the smallest folder that works.

Start FFinder, then add this to the configuration of your client:

```json
{
  "mcpServers": {
    "ffinder": {
      "command": "C:\\Users\\You\\AppData\\Local\\Programs\\FFinder\\bin\\ffinder.exe",
      "args": ["mcp", "--root", "C:\\Users\\You\\Projects"]
    }
  }
}
```

| Option | What the client gets |
| --- | --- |
| none | `index_status`, `list_roots` and `search_files` for every indexed place |
| `--root <dir>` | Only this folder. Repeat it for more folders. It must be on a local NTFS drive. `C:/Users/You/Projects` works too |
| `--allow-content` | `search_content`: exact text in up to 200 files per request |
| `--allow-archives` | `inspect_archive`: the names inside ZIP and JAR files |
| `--allow-tags` | `list_tags` and `search_by_tag` |

While a place in reach is still being read, search answers say so in `stale_warning` or `warnings`. Files can be missing until then.

FFinder's own data folders are always left out. A `--root` that contains them, such as `C:\` or your user folder, is refused with exit code 2. Help and error messages go to `stderr`. See [ADR 0018](https://github.com/AndriiLavrekha/FFinder/blob/main/docs/adr/0018-read-only-api-and-mcp-server.md) for the design.

## Index status and rescans

Select the number of locations at the bottom of the window to open **Index status**. It shows for each place when it was last read completely, and warns if a folder is offline or was left out.

- **Up to date:** everything was read, and FFinder watches for changes.
- **Checking for changes:** a scan or check is running or waiting, or changes cannot be watched at the moment.
- **Partly indexed:** some folders could not be read, or a limit was reached. This is normal for a whole drive, because Windows protects some system folders. Your own files can be found.
- **Offline:** the place cannot be reached.

What you can do:

- **A folder is offline.** Connect the drive again and select **Refresh**. Other places stay searchable.
- **A few results are wrong.** Select **Rescan** next to the place in Settings.
- **Everything looks wrong.** Select **Rescan all**. Keep FFinder running until the summary appears. You can go on searching.

A failed scan can leave the old results in place. Solve the problem that FFinder names, then select **Rescan** again.

## Faster start

FFinder saves the index, so that search is ready soon after a start. It holds names, folders, sizes, dates and types, but no file contents. It is not encrypted. **Settings → Faster start** shows where it is.

- **Clear saved files** deletes the saved index. FFinder saves it again later.
- **Disable and clear** deletes it and stops saving. Search still works, but each start reads the drives again.
- **Turn on** starts saving again.

These buttons leave your files, places and settings alone. After a start, FFinder shows the saved results first and then checks what changed, so old names can appear for a moment.

## History and opened files

- **Opened files** remembers the last 200 files that you opened with FFinder, to show them first. It is on. Turn it off or clear it under **Settings → Opened files**.
- **File changes** keeps new, changed, renamed and deleted files for up to 7 days. It is off.
- **Folder sizes** measures large folders every hour and keeps the sizes for 30 days. It is off.

All three stay on this PC and are not encrypted. Turning **File changes** or **Folder sizes** off deletes its history. Your searches are not recorded.

## Updates

FFinder asks once whether it may look for new versions on GitHub. It contacts nobody before you agree. After that, it checks each time FFinder starts, also when it starts with Windows, and once a day while it keeps running. Without a connection at the start, it tries again up to four times, a minute apart. Change this under **Settings → Updates**, or select **Check now**.

- **Installed copy:** choose **Install and restart** when a new version is found. You can also turn on **Install updates automatically**. They are then installed after you close the window.
- **Portable copy:** download the new ZIP. See [how to upgrade a portable copy](22_admin_guide.md#upgrade-and-rollback).

FFinder installs only files signed with the project's update key. If an update fails, the old version stays and FFinder shows the reason. The log is `%LOCALAPPDATA%\FFinder\updates\install.log`.

## Settings file

Your preferences, saved searches and pins are in `%LOCALAPPDATA%\FFinder\profile.ffprofile`. To use another file, enter its path under **Settings → Advanced** and select **Load**. FFinder leaves a file that it cannot read unchanged and tells you so.

To reset the preferences, exit FFinder, delete this file and start FFinder again. Your places and the index stay.

You can also read and write such files, and lists of files, from the [command line](18_cli_reference.md#profiles-and-file-lists).

## Diagnostics

These commands help when something is wrong. They change nothing in the index. Run them in the `bin` folder of FFinder.

```powershell
.\ffinder.exe status
.\ffinder.exe diagnostics collect --output json
.\ffinder.exe diagnostics repair-plan --output human
.\ffinder.exe diagnostics bundle .\ffinder-support --include-log .\my.log
```

`repair-plan` only suggests what to do. It suggests a rescan for every place that it calls `stale`. A whole drive [usually stays so](23_troubleshooting.md#a-folder-is-offline-or-stale), and a rescan does not change that. `bundle` writes the state of the background program to a folder, with the logs that you name, up to 1 MiB each.

**Check the files before you share them.** They can contain folder paths and the ID of your Windows account. See [troubleshooting](23_troubleshooting.md) for common problems.

## Verify a download

Each release has a `SHA256SUMS.txt`. This check finds a damaged download:

```powershell
Get-FileHash .\FFinder-0.8.5-windows-x64.msi -Algorithm SHA256
Get-Content .\SHA256SUMS.txt
```

The two values for the file must be equal. To check that the installer comes from this project, use [minisign](https://jedisct1.github.io/minisign/) with the [update key](https://github.com/AndriiLavrekha/FFinder/blob/main/assets/update-key.pub) and the `.minisig` file of the release:

```powershell
minisign -V -p update-key.pub -m FFinder-0.8.5-windows-x64.msi
```

The answer must be `Signature and comment signature verified`, and the comment must name the version you downloaded. Only the MSI is signed this way. The ZIP has checksums only.
