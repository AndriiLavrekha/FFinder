<img src="https://raw.githubusercontent.com/AndriiLavrekha/FFinder/main/assets/ffinder.svg" width="112" alt="FFinder logo">

# FFinder

Find files on Windows as you type.

FFinder keeps an index of the names and folders on the drives you choose, so results appear while you type. It is free, open source and works on your PC only. It needs no account and sends no telemetry.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/AndriiLavrekha/FFinder/main/assets/screenshot-search-dark.png">
  <img src="https://raw.githubusercontent.com/AndriiLavrekha/FFinder/main/assets/screenshot-search-light.png" alt="The FFinder window with the results of a search for report">
</picture>

> **Early preview.** Expect bugs, and read the [known limitations](docs/26_known_limitations.md) before you rely on it.

[Install](#install) · [First steps](#first-steps) · [Search examples](#search-examples) · [Privacy](#privacy-and-safety) · [User guide](docs/21_user_guide.md) · [Report a problem](https://github.com/AndriiLavrekha/FFinder/issues)

## What it does

- **Search as you type.** The best match comes first. Small typos are corrected if nothing matches.
- **Filter** by type, size, date or folder, with buttons or short terms such as `ext:pdf`.
- **Preview** a picture or text file with **Space**, without opening it.
- **See what fills a drive** as bars or a map, and find duplicate files.
- **Work with the results.** Press **Ctrl+K** to rename, move, copy, compare, tag, pack or convert them. FFinder shows every change first and never overwrites a file.
- **Look inside files** when you ask for it, including PDF and Office documents.
- **Open it anywhere** with **Ctrl+Alt+F**, or use it from the [command line](docs/18_cli_reference.md).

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

## Search examples

| Type | To find |
| --- | --- |
| `report 2026` | Both words, in the name or folder |
| `"annual report"` | Exactly this text |
| `report -draft` | Names and folders without a word |
| `ext:pdf,docx` | Some file types |
| `type:picture size:>5MB` | Large pictures |
| `modified:week` | Files changed in the last 7 days |
| `within:"C:/Projects"` | Everything inside a folder |

The **?** button in the window shows more. Everyday words such as `last week` or `big videos` work too: FFinder offers the matching filter. The [user guide](docs/21_user_guide.md#search) has the full list.

## See what fills a drive

<img src="https://raw.githubusercontent.com/AndriiLavrekha/FFinder/main/assets/screenshot-space.png" alt="The disk space page as a map. Larger rectangles are larger files, and colors show the file types.">

Select the pie chart button next to the search box. From here you can also find duplicates, similar photos and files that may be worth cleaning up. Nothing goes to the Recycle Bin until you select it and confirm.

## Privacy and safety

- **Your files stay on your PC.** There is no telemetry and no remote access.
- **The index holds names, folders, sizes and dates.** It never holds file contents. FFinder reads contents only for a preview or a tool that you start, or for an AI client that you allowed.
- **It runs as you.** FFinder sees only what your Windows account can open. Any program under your account can also ask it for names, so leave out folders whose names are private.
- **The saved index and settings are not encrypted.** You can turn saving off under **Settings → Faster start**.
- **Updates are your choice.** FFinder asks before it contacts GitHub. It installs only updates signed with the project's key.
- **AI access is off.** `ffinder mcp` gives an AI client that you set up read-only access. The client may send names and text to its provider, so limit it with `--root`.

See the [security model](docs/25_security_model.md). To report a vulnerability, follow the [security policy](SECURITY.md).

## What is new

The latest release is described in the [0.8.4 release notes](docs/0.8.4.md). Earlier: [0.8.3](docs/0.8.3.md), [0.8.2](docs/0.8.2.md), [0.8.1](docs/0.8.1.md), [0.8.0](docs/0.8.0.md), [0.7.0](docs/0.7.0.md) and [all releases](https://github.com/AndriiLavrekha/FFinder/releases).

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

FFinder is available under the [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE) license, at your option. The libraries and fonts in the program have their own licenses. Every download from 0.8.4 on lists them in `THIRD-PARTY-LICENSES.txt`.

FFinder is an independent project. It is not affiliated with, endorsed by, or sponsored by Voidtools, Everything, Microsoft, or any other file-search product vendor.
