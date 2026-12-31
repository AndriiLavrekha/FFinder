# Security Policy

FFinder is an early preview. It is made for personal use on a trusted PC, not for production or company-wide use.

## Supported versions

Only the [latest release](https://github.com/AndriiLavrekha/FFinder/releases/latest) gets security fixes.

## Report a vulnerability

Please report it privately with [GitHub's report form](https://github.com/AndriiLavrekha/FFinder/security/advisories/new). Do not open a public issue.

Tell us the FFinder version, the Windows version, the steps and what an attacker could do. Remove private paths and names first. Please give the project a reasonable time to fix the problem before you publish it.

## What to know before you use FFinder

- FFinder indexes the places that you choose, for the current Windows account. Run it without administrator rights.
- Any program under the same account can search the indexed names, change the places or stop FFinder.
- FFinder does not check file permissions for each result. A name can stay visible until the next scan. Exclude places whose names are private.
- The index, settings, tags and histories are not encrypted. **Disable and clear** under **Settings → Faster start** stops saving the index and deletes it. Check that no error is shown.
- File contents are read only for a preview or tool that you start, or by an AI client that you allowed. They are never put in the index.
- `ffinder mcp` is read-only and opens no network port. The AI client can send what it receives to its provider.
- There is no remote access and no telemetry.
- Update checks are off until you allow them. A check sends no file names, searches or identifiers, but GitHub can see your IP address. Installing updates is a separate choice, and FFinder installs only files signed with the project's update key.
- The program has no Windows code-signing certificate. [Verify your download](docs/21_user_guide.md#verify-a-download).
- Support bundles can contain folder paths and the ID of your Windows account. Check them before you share them.

The [security model](docs/25_security_model.md) has the details. Contributors should also read the [unsafe code policy](docs/16_unsafe_code_policy.md).
