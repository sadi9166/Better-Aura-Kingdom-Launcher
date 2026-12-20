# Better Aura Kingdom Launcher

A fast, online-verified replacement launcher and CLI tool for **Aura Kingdom Global (AKOS)**, built with Rust and Tauri.

## Screenshots

![Celestial Aether (OLED)](docs/screenshots/celestial-oled.jpg)

<details>
<summary><strong>More screenshots &amp; all 10 built-in themes</strong></summary>

| Official Classic (2014 Sorcerer — Set A) | In-Launcher News Reader (2015 Astraea — Set B) |
| --- | --- |
| ![Official Classic Sorcerer](docs/screenshots/official-sorcerer.jpg) | ![In-Launcher News Reader](docs/screenshots/official-news-reader.jpg) |

### All 10 Built-in Themes
![All 10 Built-in Themes](docs/screenshots/themes.png)

</details>

## Quick Start
1. Download `akos-launcher.exe` and `akos.exe` from the [Releases](https://github.com/sadi9166/Better-Aura-Kingdom-Launcher/releases) page.
2. Keep both `.exe` files in the **same folder** (required for Desktop direct-launch shortcuts).
3. Run `akos-launcher.exe` and select your Official Aura Kingdom client folder (containing `game.bin` and `pkg\`).

## Supported Platform
- **Windows 10 / 11 x64**
  - The GUI launcher (`akos-launcher.exe`) requires the **Microsoft Edge WebView2 Runtime (Evergreen)** (pre-installed on Windows 11 and most Windows 10 machines). WebView2 dropped Windows 7/8.1 support after v109.
  - On startup, `akos-launcher.exe` checks for WebView2 Runtime and displays a native Windows dialog with the Evergreen download link (`https://developer.microsoft.com/microsoft-edge/webview2/`) if it is missing.
  - The CLI tool (`akos.exe`) has **no WebView2 dependency** and runs standalone.

## Features
- **Online-verified patching & Full Scan** — checks both `pkg/*.pkg` archives and loose client files against the live patch server, with atomic staging, backup/rollback, `delfilelist.txt` execution, and stray `.pkg` cleanup.
- **Sequential PKG compaction** — reclaims dead space from bloated/empty `.pkg` files (`akos compact [--min-waste-mb N] [--apply]`).
- **Drive-aware I/O** — detects SSD vs. HDD rotational drives and switches to sequential `.pkg` reads on HDDs.
- **Account Profile Switcher** — stores raw-byte snapshots in `%LOCALAPPDATA%\AkosLauncher\accounts\` outside the game folder, with multi-boxing launch guards.
- **Options & presets** — exact official Video presets (`Low`, `Med`, `High`, `Max`, `Default`), Audio defaults, Language switching (`US`/`FR`/`DE`/`ES`), and safe Big5 `client.ini` editing.
- **Themes** — **7 historical Official Launcher skins (2014–2021)** with authentic Sprite Set A & B buttons/bars, plus **Celestial Aether** (**Midnight**, **OLED**, **Light**), synced across the news panel.
- **In-launcher News Reader** — fetches articles directly via `plus.get_news_detail` (`appid: 2007`) and links straight to the exact post on X-Legend's site.

## CLI Usage (`akos.exe`)
```powershell
# Verify pkg entries (and optionally loose files against the live server)
.\akos.exe verify --game "C:\path\to\AKOnlineEN" --loose

# Check for updates (dry run) or apply them
.\akos.exe update --game "C:\path\to\AKOnlineEN"
.\akos.exe update --game "C:\path\to\AKOnlineEN" --apply

# Reclaim dead space in dirty .pkg files
.\akos.exe compact --game "C:\path\to\AKOnlineEN" --min-waste-mb 1
.\akos.exe compact --game "C:\path\to\AKOnlineEN" --min-waste-mb 1 --apply

# Direct-launch shortcut (verifies/updates live first, switches profile, launches game.bin)
.\akos.exe launch --profile "Main" --keep-open --pause-on-error
```
In **Options → Accounts**, click **Shortcut** next to any profile to create a Desktop shortcut (`Aura Kingdom (<profile>).lnk`) pointing to `akos.exe launch`. Toggle **Auto-close shortcut console after game launches** (off by default, passing `--keep-open`). Both `akos-launcher.exe` and `akos.exe` should be kept in the same folder.

## Building & Packaging
```powershell
powershell -ExecutionPolicy Bypass -File .\scripts\package-release.ps1
```
Builds `akos-launcher.exe` and `akos.exe` in release mode, copies them into `dist\`, writes `dist\SHA256SUMS.txt`, and verifies that no sensitive/local files (`Account*.ini`, `accounts/`, `samples/`, `Assets/`, etc.) are tracked or bundled.

## Verify Release Checksums
Compare downloaded binaries against `SHA256SUMS.txt` from the release page:
```powershell
certutil -hashfile akos-launcher.exe SHA256
certutil -hashfile akos.exe SHA256
```

## Links
- **GitHub:** https://github.com/sadi9166/Better-Aura-Kingdom-Launcher
- **Discord (Feedback / DMs):** https://discord.com/users/250930704911826944
- **Ko-fi (Optional Support):** https://ko-fi.com/sadi9166

## Privacy & Automated Builds
- **Privacy:** This program contacts only X-Legend's official patch and news servers (plus external links explicitly clicked by the user, such as Discord, GitHub, Ko-fi, or news posts). It **never** collects telemetry, phones home, or transmits `Account.ini` or user credentials.
- **Automated Builds:** Release binaries are built directly from this repository via GitHub Actions (`.github/workflows/release.yml`) with `SHA256SUMS.txt` checksums.

## License
Source code is licensed under the **GNU General Public License v3.0 only (`GPL-3.0-only`)** — see [LICENSE](LICENSE).

Official Aura Kingdom artwork, sprites, and news feeds in `launcher/ui/` remain the property of **X-Legend Entertainment** and are excluded from the GPL-3.0 license.

## Disclaimer
Fan-made, non-commercial project. **Aura Kingdom** and all official game artwork, sprites, and news feeds belong to **X-Legend Entertainment**.
