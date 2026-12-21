# Better Aura Kingdom Launcher

A fast, online-verified native replacement launcher and CLI tool for **Aura Kingdom Global (AKOS)**, built with pure Rust and `egui`/`eframe` (**zero WebView2 dependency**).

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
  - Both the GUI launcher (`akos-launcher.exe`) and CLI tool (`akos.exe`) are **fully standalone native binaries** with **no WebView2 or external runtime dependency**.

## Features
- **Online-verified patching & Full Scan** — checks both `pkg/*.pkg` archives and loose client files against the live patch server, with atomic staging, backup/rollback, `delfilelist.txt` execution, and stray `.pkg` cleanup.
- **Sequential PKG compaction** — reclaims dead space from bloated/empty `.pkg` files (`akos compact [--min-waste-mb N] [--apply]`).
- **Drive-aware I/O** — detects SSD vs. HDD rotational drives and switches to sequential `.pkg` reads on HDDs.
- **Account Profile Switcher** — stores raw-byte snapshots in `%LOCALAPPDATA%\AkosLauncher\accounts\` outside the game folder, with multi-boxing launch guards.
- **Options & presets** — exact official Video presets (`Low`, `Med`, `High`, `Max`, `Default`), Audio defaults, Language switching (`US`/`FR`/`DE`/`ES`), and safe Big5 `client.ini` editing.
- **Themes** — **7 historical Official Launcher skins (2014–2021)** with authentic Sprite Set A & B buttons/bars, plus **Celestial Aether** (**Midnight**, **OLED**, **Light**), synced across the news panel.
- **In-launcher News Reader** — native reader fetching articles directly via `plus.get_news_detail` (`appid: 2007`) and linking straight to the exact post on X-Legend's site.
- **Built-in GitHub Releases Self-Updater** — checks for new stable releases (`Notify on launch`, `Auto-download & prompt to restart`, or `Manual only`), verifies SHA-256 against `SHA256SUMS.txt`, and atomically swaps both binaries.
- **Dual-Renderer (`glow` + `wgpu`) & Ultra-Low Footprint** — single native process (~16–30 MB idle), defaulting to OpenGL (`glow`) with automatic DirectX 12 / Vulkan / WARP (`wgpu`) fallback and Win32 window-region transparency masking. Configurable for the **launcher UI only** (does not affect in-game graphics) in **Options → Game** or via `--renderer glow|wgpu`.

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
- **Privacy:** This program contacts only X-Legend's official patch and news servers and GitHub Releases (`api.github.com`) for optional launcher update checks (plus external links explicitly clicked by the user, such as Discord, GitHub, Ko-fi, or news posts). It **never** collects telemetry, phones home, or transmits `Account.ini` or user credentials.
- **Automated Builds:** Release binaries are built directly from this repository via GitHub Actions (`.github/workflows/release.yml`) with `SHA256SUMS.txt` checksums.

## License
Source code is licensed under the **GNU General Public License v3.0 only (`GPL-3.0-only`)** — see [LICENSE](LICENSE).

Official Aura Kingdom artwork, sprites, and news feeds in `crates/akos-gui/assets/ui/` remain the property of **X-Legend Entertainment** and are excluded from the GPL-3.0 license.

## Disclaimer
Fan-made, non-commercial project. **Aura Kingdom** and all official game artwork, sprites, and news feeds belong to **X-Legend Entertainment**.
