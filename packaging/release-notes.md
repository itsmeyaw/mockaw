Mockaw @VERSION@. Mockaw is not affiliated with Mockoon.

To install the latest release, or to update, run one line. It installs the app and the `mockaw`
command, and checks the downloads.

```sh
curl -fsSL https://mockaw.itsmeyaw.id/install.sh | sh     # macOS, Linux
```

```powershell
irm https://mockaw.itsmeyaw.id/install.ps1 | iex          # Windows, in PowerShell
```

Or take the files yourself:

| System | Desktop app | Command line |
|---|---|---|
| macOS 13 or later, Apple Silicon | `Mockaw-@VERSION@-macos-arm64.dmg` | `mockaw-cli-@VERSION@-macos-arm64.tar.gz` |
| Windows 10 or later, x64 | `Mockaw-@VERSION@-windows-x64-setup.exe`, or the portable `.zip` | `mockaw-cli-@VERSION@-windows-x64.zip` |
| Linux x64, glibc 2.35 or later | `mockaw-desktop_@VERSION@_amd64.deb` or `Mockaw-@VERSION@-linux-x86_64.AppImage` | `mockaw-cli-@VERSION@-linux-x64.tar.gz` (static) |
| Linux arm64 | none | `mockaw-cli-@VERSION@-linux-arm64.tar.gz` (static) |

The Windows setup file and the `.deb` also install the `mockaw` command; on Windows, open a new
terminal after Mockaw has started. With the macOS `.dmg`, move Mockaw to Applications, then choose
**Mockaw > Install the mockaw Command…**. If you delete the app, remove that link with
`sudo rm /usr/local/bin/mockaw`. The portable `.zip` and the AppImage do not bring the command.

The app updates itself from the `.tar.zst` files and `latest.json`, where this release has them;
you need none of them.

With Homebrew: `brew install --cask itsmeyaw/tap/mockaw` (app and command), or
`brew install itsmeyaw/tap/mockaw-cli` (only the command). With Scoop:
`scoop bucket add itsmeyaw https://github.com/itsmeyaw/scoop-bucket`, then
`scoop install itsmeyaw/mockaw` (app) or `itsmeyaw/mockaw-cli` (command). Like the script, both skip
the warning at the first start, [as their pages say](https://github.com/itsmeyaw/homebrew-tap). They
may get a new version up to a day later.

Container image: `ghcr.io/itsmeyaw/mockaw:@VERSION@` (linux/amd64, linux/arm64).

## Check your download

Each file has a SHA-256 checksum in `SHA256SUMS`. It shows that the file arrived as it was built;
it does not prove who built it. Download `SHA256SUMS` into the same folder, then:

- macOS: `shasum -a 256 --ignore-missing -c SHA256SUMS`
- Linux: `sha256sum --ignore-missing -c SHA256SUMS`
- Windows (PowerShell): `Get-FileHash .\Mockaw-@VERSION@-windows-x64-setup.exe` and compare the value
  with the line for that file in `SHA256SUMS`.

## First start: the releases are not signed

Mockaw has no Apple or Windows certificate, so your system warns you the first time you open a file
that you downloaded in a browser.

**macOS 15 and later.** Open the `.dmg` and drag Mockaw to Applications. Open Mockaw once; macOS
refuses. Then open **System Settings > Privacy & Security**, scroll down to **Security**, click
**Open Anyway** (shown for about an hour after the attempt), click **Open** and enter your password.
You do this once. ([Apple's steps](https://support.apple.com/guide/mac-help/mh40616/mac).) On macOS
13 and 14 the same button is there. The `mockaw` command is blocked the same way; or remove the
download mark with `xattr -d com.apple.quarantine mockaw`.

**Windows.** SmartScreen shows "Windows protected your PC". Click **More info**, then
**Run anyway**. The setup file installs for your user only, without administrator rights, and starts
Mockaw. If Windows 11 **Smart App Control** is on, it blocks unsigned apps and offers no exception
for one app; Mockaw cannot run there while it is on.

**Linux.** `sudo apt install ./mockaw-desktop_@VERSION@_amd64.deb`, or
`chmod +x Mockaw-@VERSION@-linux-x86_64.AppImage` and run it. The AppImage uses the libraries of
your system: `libxkbcommon0`, `libxkbcommon-x11-0`, `libwayland-client0`, `libx11-6`, `libfontconfig1`.

Licences of the included third party software are in `THIRD_PARTY_NOTICES.md` and
`THIRD_PARTY_LICENSES.txt` inside every package. The `.AppImage` also has
`appimage-runtime-licenses.txt`, for the runtime it starts with.
