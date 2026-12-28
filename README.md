# Better Aura Kingdom Launcher

Native replacement launcher and CLI tool for Aura Kingdom Global (AKOS), built with Rust and `egui`/`eframe` with no WebView2 dependency.

## Screenshots

<p align="center">
  <img src="docs/screenshots/celestial-oled.jpg" alt="Celestial Aether (OLED)"><br>
  <em>Celestial Aether (OLED) theme</em>
</p>

<details>
<summary>More screenshots &amp; all 10 built-in themes</summary>

| Official Classic (2014 Sorcerer — Set A) | In-Launcher News Reader (2015 Astraea — Set B) |
| --- | --- |
| ![Official Classic Sorcerer](docs/screenshots/official-sorcerer.jpg) | ![In-Launcher News Reader](docs/screenshots/official-news-reader.jpg) |

### All 10 Built-in Themes
![All 10 Built-in Themes](docs/screenshots/themes.png)

</details>

## Quick Start
Requires Windows 10 / 11 (x64). Both `akos-launcher.exe` (GUI) and `akos.exe` (CLI) are standalone native binaries with no WebView2 or external runtimes required.

1. Download `akos-launcher.exe` and `akos.exe` from the [Releases](https://github.com/sadi9166/Better-Aura-Kingdom-Launcher/releases) page.
2. Keep both executables in the same folder (required for desktop direct-launch shortcuts).
3. Run `akos-launcher.exe` and choose your Aura Kingdom client folder (containing `game.bin` and `pkg\`).

## Features
- Online-verified Full Scan and patching across `pkg/*.pkg` and loose client files, with atomic staging, backup/rollback, `delfilelist.txt` execution, and stray `.pkg` cleanup.
- Sequential PKG compaction (`akos compact [--min-waste-mb N] [--apply]`) to reclaim dead space from bloated or empty `.pkg` files.
- Drive-aware I/O that detects SSD vs. rotational HDD drives and switches to sequential `.pkg` reads on HDDs.
- Account profile switcher storing raw-byte snapshots in `%LOCALAPPDATA%\AkosLauncher\accounts\` outside the game folder, with reusable named `client.ini` settings presets (`Main Client`, `Sub Client`, etc.) assignable per account and multi-boxing launch guards.
- Options → Tweaks: built-in zero-DLL stutter and performance tweaks (read-only `error.log`/`UI.log`/`LoadFail.log`, `ClearProcessWorking=0`, `ParticlesInstancing=1`, `Direct3D=1`, `NoSceneTexPreLoad`) saved globally and automatically overlaid on top of any account or preset switch, plus opt-in `Better-Aura-Kingdom-Client-Fix` (`version.dll` + `ak-fix.ini`) integration with SHA-256 update checking.
- Rewrite-proof client auto-detection that identifies AKOS Global vs. other Aura Kingdom clients (AKTW, AKTO, AKAP) to prevent cross-patching and gate AKOS-only tweaks.
- Options and presets: official Video presets (`Low`, `Med`, `High`, `Max`, `Default`), Audio defaults, language switching (`US`/`FR`/`DE`/`ES`), safe Big5 `client.ini` editing, and automatic default `client.ini` generation when missing.
- Non-blocking login-gateway check before launch that probes `connects.ini`/`connect.ini` and blocks launching if all gateways are unreachable or down for maintenance.
- All 10 built-in themes: 7 Official skins (2014–2021) with Sprite Set A & B assets and pre-cropped 2x thumbnails, plus Celestial Aether (Midnight, OLED, Light) synced with the news panel.
- Native news reader fetching articles via `plus.get_news_detail` (`appid: 2007`) with direct links to posts on X-Legend's site.
- Built-in GitHub Releases updater (`Notify on launch`, `Auto-download & prompt to restart`, or `Manual only`) with SHA-256 verification against `SHA256SUMS.txt` and atomic swapping of both binaries.
- Dual-renderer support (`glow` and `wgpu`) in a single process (~16–30 MB idle), defaulting to OpenGL (`glow`) with automatic DirectX 12 / Vulkan / WARP (`wgpu`) fallback and a Win32 region mask. Configurable for the launcher UI only (not in-game graphics) under Options → Game or via `--renderer glow|wgpu`.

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

# Manage reusable client.ini settings presets (global tweaks are overlaid automatically)
.\akos.exe preset save "Sub Client"
.\akos.exe preset assign "Alt1" "Sub Client"
.\akos.exe launch --profile "Alt1" --preset "Main Client"
```
In Options → Accounts, click Shortcut next to any profile to create a desktop shortcut (`Aura Kingdom (<profile>).lnk`) pointing to `akos.exe launch`. Toggle Auto-close shortcut console after game launches (off by default, passing `--keep-open`). Keep both executables in the same folder.

## Building & Packaging
```powershell
powershell -ExecutionPolicy Bypass -File .\scripts\package-release.ps1
```
Builds `akos-launcher.exe` and `akos.exe` in release mode, writes them to `dist\` with `dist\SHA256SUMS.txt`, and checks that sensitive/local files (`Account*.ini`, `accounts/`, `samples/`, `Assets/`, etc.) are not tracked or bundled.

## Downloads & Verification
`akos-launcher.exe`, `akos.exe`, and `SHA256SUMS.txt` are built and attached by GitHub Actions (`.github/workflows/release.yml`) on each release. Verify downloaded binaries against `SHA256SUMS.txt` in PowerShell:
```powershell
certutil -hashfile akos-launcher.exe SHA256
certutil -hashfile akos.exe SHA256
```

## Privacy
This program contacts only X-Legend's official patch and news servers and GitHub Releases (`api.github.com`) for optional update checks (plus links you explicitly open). It does not collect telemetry, phone home, or transmit `Account.ini` or credentials.

## Links & License
- GitHub: https://github.com/sadi9166/Better-Aura-Kingdom-Launcher
- Discord: https://discord.com/users/250930704911826944 (`sadi9166`)
- Ko-fi: https://ko-fi.com/sadi9166
- License file: [LICENSE](LICENSE)

> *Fan-made, non-commercial project. Launcher code is licensed under GPL-3.0-only; Aura Kingdom, its live news feeds, and all official artwork and sprites in `crates/akos-gui/assets/ui/` belong to X-Legend Entertainment.*
