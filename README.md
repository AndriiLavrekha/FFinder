<img src="https://raw.githubusercontent.com/AndriiLavrekha/FFinder/main/assets/ffinder.svg" width="112" alt="FFinder logo">

# FFinder

Find files on Windows as you type.

FFinder keeps an index of the names and folders on the drives you choose, so results appear while you type. It is free, open source and works on your PC only. It needs no account and sends no telemetry.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/AndriiLavrekha/FFinder/main/assets/demo-search-dark.gif">
  <img src="https://raw.githubusercontent.com/AndriiLavrekha/FFinder/main/assets/demo-search-light.gif" alt="Typing report and lisbon in FFinder. The results change with every letter, and the misspelled word reprot still finds the reports.">
</picture>

> **Early preview.** Expect bugs, and read the [known limitations](docs/26_known_limitations.md) before you rely on it.

[Install](#install) · [First steps](#first-steps) · [Use it with an AI agent](#drive-full-ask-your-ai-agent) · [What it does](#what-it-does) · [Privacy](#privacy-and-safety) · [User guide](docs/21_user_guide.md) · [Report a problem](https://github.com/AndriiLavrekha/FFinder/issues)

## Install

You need 64-bit Windows. Administrator rights are not needed. Open PowerShell and run:

```powershell
irm https://raw.githubusercontent.com/AndriiLavrekha/FFinder/main/scripts/install.ps1 | iex
```

[The script](scripts/install.ps1) installs the latest release for your Windows account, starts FFinder in the background at each sign-in and opens the search window. Run it again to update. Your settings and your startup choice are kept.

You can also download the installer (MSI) or a portable ZIP from [Releases](https://github.com/AndriiLavrekha/FFinder/releases/latest). Installed this way, FFinder starts at sign-in only if you turn it on.

To uninstall, open **Windows Settings → Apps → Installed apps**.

> **Windows may show a warning**, because FFinder has no Windows code-signing certificate yet. The script compares the download with the release's `SHA256SUMS.txt`. That catches a damaged file, but does not prove who published it. For proof, download the MSI and its `.minisig` file and check them with [minisign](https://jedisct1.github.io/minisign/) and the project's [update key](assets/update-key.pub). See [Verify a download](docs/21_user_guide.md#verify-a-download).

## First steps

1. Check the drives in the first window, add folders or exclusions if you like, and select **Start indexing**. You can search while FFinder reads them.
2. Type part of a name. **Enter** goes to the best match, and **Enter** again opens it.
3. Close the window when you are done. FFinder stays near the clock as a blue magnifier with an F. Windows may hide it under **Show hidden icons**.
4. Press **Ctrl+Alt+F** in any program to bring it back.

To stop FFinder completely, right-click its icon and choose **Exit FFinder**. To choose what happens at sign-in, open **Settings → Startup at Windows sign-in**.

## Drive full? Ask your AI agent

An AI agent can use FFinder to see what fills your drive, without scanning it first. Connect it once. For Claude Code, run this in PowerShell:

```powershell
claude mcp add --scope user ffinder "$env:LOCALAPPDATA\Programs\FFinder\bin\ffinder.exe" mcp
```

For other clients, see the [setup guide](docs/21_user_guide.md#mcp-server--local-read-only-api). Then start a new session and ask:

> My C: drive is full. Use the FFinder MCP tools to find what I can safely remove. Show me a list with sizes and reasons, and do not delete anything until I approve it.

The agent asks FFinder for the largest folders and files, and sorts them into what is safe to remove, what you should decide, and what to leave alone. In one real cleanup, a drive went from 8 GB to 135 GB free. Most of it was old build files, caches and test copies.

- **FFinder only reads.** It cannot delete anything through MCP. If you approve the list, the agent deletes with its own tools, so check the list first.
- **Sizes and names do not prove that a file is safe to remove.** Ask the agent to check for unsaved work and running programs as well.
- **The agent may send file names and folders to its provider.** This setup covers every place that FFinder indexes. To share less, [limit it to some folders](docs/21_user_guide.md#mcp-server--local-read-only-api).

## What it does

The recordings show invented files.

**Find:** [filters](#filter-the-results) · [preview](#preview-without-opening) · [quick launcher](#open-it-from-any-program)<br>
**Free up space:** [disk map](#see-what-fills-a-drive) · [duplicates](#find-duplicates) · [similar photos](#find-similar-photos) · [cleanup](#get-cleanup-suggestions)<br>
**Work with files:** [rename](#rename-many-files) · [search contents](#search-inside-files) · [compare](#compare-two-files-or-folders) · [tags](#tag-files) · [convert](#convert-pictures) · [ZIP](#pack-and-check-zip-files)<br>
**Automate:** [command line](#use-the-command-line) · [AI clients](#connect-an-ai-client)

### Filter the results

<img src="https://raw.githubusercontent.com/AndriiLavrekha/FFinder/main/assets/demo-filters.gif" alt="Typing report last week. FFinder offers the filter Changed in the last 7 days. Selecting it and then Documents leaves three files. Then size:big lists large items.">

Use the buttons under the search box, everyday words such as `last week`, or short terms:

| Type | To find |
| --- | --- |
| `report 2026` | Both words, in the name or folder |
| `"annual report"` | Exactly this text |
| `report -draft` | Names and folders without a word |
| `ext:pdf,docx` | Some file types |
| `type:picture size:>5MB` | Large pictures |
| `modified:week` | Files changed in the last 7 days |
| `within:"C:/Projects"` | Everything inside a folder |

The **?** button in the window shows more. The [user guide](docs/21_user_guide.md#search) has the full list.

### Preview without opening

<img src="https://raw.githubusercontent.com/AndriiLavrekha/FFinder/main/assets/demo-preview.gif" alt="Pressing Space shows a photo. The Down key goes to the next photos. Then Space shows a text file.">

Press **Space** to look at a picture or text file. The arrow keys go to the next one.

### Open it from any program

<img src="https://raw.githubusercontent.com/AndriiLavrekha/FFinder/main/assets/demo-launcher.gif" alt="The quick launcher finds the folder Lisbon, then converts 5 GB to MiB.">

**Ctrl+Alt+F** brings up the search window from anywhere. If you prefer something smaller, the same keys can open this [compact launcher](docs/21_user_guide.md#compact-launcher), which also calculates and converts units.

### See what fills a drive

<img src="https://raw.githubusercontent.com/AndriiLavrekha/FFinder/main/assets/demo-space.gif" alt="The disk space page shows folders as bars, then as a map. Larger rectangles are larger files, and colors show the file types.">

Select the pie chart button next to the search box.

### Find duplicates

<img src="https://raw.githubusercontent.com/AndriiLavrekha/FFinder/main/assets/demo-duplicates.gif" alt="Find duplicates lists three files that have copies. One button selects every copy except the oldest.">

FFinder compares the contents, not only the names. Nothing goes to the Recycle Bin until you select it and confirm.

### Find similar photos

<img src="https://raw.githubusercontent.com/AndriiLavrekha/FFinder/main/assets/demo-similar.gif" alt="Scan photos finds two pairs of photos that look almost the same and shows them side by side.">

This finds pictures that look alike but are not identical, such as several shots of one scene.

### Get cleanup suggestions

<img src="https://raw.githubusercontent.com/AndriiLavrekha/FFinder/main/assets/demo-cleanup.gif" alt="Cleanup suggestions lists three downloads that are older than 90 days, with their sizes.">

Look through old downloads and installers, large temporary files, empty folders, broken shortcuts and build folders.

### Rename many files

<img src="https://raw.githubusercontent.com/AndriiLavrekha/FFinder/main/assets/demo-rename.gif" alt="Four photos are selected. Ctrl+K opens the tools. IMG_ is replaced with Lisbon_, every new name is shown, and then the files are renamed.">

**Ctrl+K** opens the tools for the selected files. You see every new name before anything changes, and you can undo the last rename. Copying and moving work the same way. FFinder never overwrites a file.

### Search inside files

<img src="https://raw.githubusercontent.com/AndriiLavrekha/FFinder/main/assets/demo-contents.gif" alt="Searching four invoices for payment due finds the line in two PDF files and a text file.">

Find text in the selected files, including PDF and Office documents. FFinder reads them only after you select **Start**.

### Compare two files or folders

<img src="https://raw.githubusercontent.com/AndriiLavrekha/FFinder/main/assets/demo-compare.gif" alt="Comparing two versions of settings.json shows the removed and added lines.">

See which lines differ, or which files are missing on one side.

### Tag files

<img src="https://raw.githubusercontent.com/AndriiLavrekha/FFinder/main/assets/demo-tags.gif" alt="Three invoices get the tag to pay. The search tag:to pay then lists them.">

Give files your own labels and search for them with `tag:`. The files themselves are not changed.

### Convert pictures

<img src="https://raw.githubusercontent.com/AndriiLavrekha/FFinder/main/assets/demo-convert.gif" alt="Two photos are combined into one PDF.">

Turn PNG and JPEG pictures into another format, or combine them into one PDF. The originals stay as they are.

### Pack and check ZIP files

<img src="https://raw.githubusercontent.com/AndriiLavrekha/FFinder/main/assets/demo-archive.gif" alt="Two spreadsheets are packed into a new ZIP file.">

Create a ZIP, search the names inside one, test it or extract files from it.

### Use the command line

<img src="https://raw.githubusercontent.com/AndriiLavrekha/FFinder/main/assets/demo-command-line.gif" alt="Three ffinder search commands in a terminal. They print matching paths and a JSON result.">

`ffinder search` prints text, JSON, CSV or only paths. See the [command line reference](docs/18_cli_reference.md).

### Connect an AI client

<img src="https://raw.githubusercontent.com/AndriiLavrekha/FFinder/main/assets/demo-ai-client.gif" alt="The question is which invoices still have to be paid. The AI client searches the names and contents through FFinder and answers with the invoice numbers and dates.">

`ffinder mcp` lets an AI client that you set up, such as Claude Code, search your files. It is off until you add it, and it can only read. The recording is redrawn from a real answer. [Set it up](docs/21_user_guide.md#mcp-server--local-read-only-api), and limit it to one folder with `--root`.

## Privacy and safety

- **Your files stay on your PC.** There is no telemetry and no remote access.
- **The index holds names, folders, sizes and dates.** It never holds file contents. FFinder reads contents only for a preview or a tool that you start, or for an AI client that you allowed.
- **It runs as you.** FFinder sees only what your Windows account can open. Any program under your account can also ask it for names, so leave out folders whose names are private.
- **The saved index and settings are not encrypted.** You can turn saving off under **Settings → Faster start**.
- **Updates are your choice.** FFinder asks before it contacts GitHub. It installs only updates signed with the project's key.
- **AI access is off.** `ffinder mcp` gives an AI client that you set up read-only access. The client may send names and text to its provider, so limit it with `--root`.

See the [security model](docs/25_security_model.md). To report a vulnerability, follow the [security policy](SECURITY.md).

## What is new

The latest release is described in the [0.8.7 release notes](docs/0.8.7.md). Earlier: [0.8.6](docs/0.8.6.md), [0.8.5](docs/0.8.5.md), [0.8.4](docs/0.8.4.md), [0.8.3](docs/0.8.3.md), [0.8.2](docs/0.8.2.md), [0.8.1](docs/0.8.1.md), [0.8.0](docs/0.8.0.md), [0.7.0](docs/0.7.0.md) and [all releases](https://github.com/AndriiLavrekha/FFinder/releases).

## Documentation

| I want to | Read |
| --- | --- |
| Use FFinder | [User guide](docs/21_user_guide.md) |
| Fix a problem | [Troubleshooting](docs/23_troubleshooting.md) |
| Know what does not work yet | [Known limitations](docs/26_known_limitations.md) |
| Write scripts | [Command line reference](docs/18_cli_reference.md) |
| Connect an AI client | [MCP server](docs/21_user_guide.md#mcp-server--local-read-only-api) |
| Manage, upgrade or back up a copy | [Administration](docs/22_admin_guide.md) |
| Understand or change the code | [Documentation index](docs/README.md) |

## Build from source

You need Windows, [Rust](https://rustup.rs) stable with the MSVC toolchain, and a Windows SDK.

```powershell
git clone https://github.com/AndriiLavrekha/FFinder.git
cd FFinder
cargo run --release -p ffinder-app --bin ffinder
```

Exit an installed FFinder first, because only one copy can run per account. Before you send a change, run `.\scripts\verify-rust.ps1`, which checks formatting, lints and tests. [Contributing](CONTRIBUTING.md) explains the rules.

## License

FFinder is available under the [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE) license, at your option. The libraries and fonts in the program have their own licenses. Every download lists them in `THIRD-PARTY-LICENSES.txt`.

FFinder is an independent project. It is not affiliated with, endorsed by, or sponsored by Voidtools, Everything, Microsoft, or any other file-search product vendor.
