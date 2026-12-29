# SaveDock

**SaveDock** is a native Windows Direct2D 1.1 + XInput launcher and **encrypted, versioned cloud save sync wrapper** for any non-Steam game, emulator, DRM-free title, or desktop application.

It acts like a personal, controller-first **Steam Cloud**: syncing saves before launch, handling offline/conflict scenarios cleanly with a gamepad, keeping up to 30 immutable versioned snapshots with 1-click rollback, releasing 100% of its GPU resources while your application runs, and uploading a fresh snapshot when you exit.

## Highlights

- **Controller-First Direct2D UI (60 FPS, DPI-aware)**: Smooth hardware-accelerated interface with automatic Gamepad (XInput) ↔ Keyboard/Mouse glyph switching, Windows 11 rounded corners, exit confirmation modal, and zero VRAM/CPU overhead while the target app runs.
- **Least-Privilege Google Drive Isolation (`drive.appfolder`)**: Uses `rclone` restricted exclusively to Google Drive's private `appDataFolder` sandbox — the token **cannot view, list, modify, or delete any other file** in your Google Drive, Gmail, or Photos.
- **Defense-in-Depth Local Vault (Windows DPAPI + NaCl)**:
  - `rclone.conf` is encrypted with NaCl (`RCLONE_ENCRYPT_V0`) **before** any OAuth token is ever written to disk.
  - The 256-bit passphrase is generated via `BCryptGenRandom` and sealed per-user with **Windows DPAPI (`CryptProtectData`)** outside the game directory (`%LOCALAPPDATA%\SaveDock\vault\`).
  - Automatic detection and post-login shredding of Google Desktop OAuth `client_secret_*.json` files from `Downloads`.
- **Immutable Versioned Snapshots & Safe Rollback**:
  - Deterministic **BLAKE3** content hashing skips redundant downloads/uploads.
  - Every session creates an immutable `.tar.gz` snapshot (`<timestamp>_<device>_<hash>.tar.gz`) up to `max_snapshots` (default `30`).
  - Every restore creates a local safety backup in `saves-backup/` and performs an atomic staging directory swap.
  - Side-by-side **Conflict Resolution** screen when local and cloud saves diverge.
- **Separate Save Profiles & 1-Click Save Import**:
  - Maintain multiple isolated playthroughs or downloaded saves (e.g. *Main Story*, *Endgame 100%*, *Modded Sandbox*) — each with its own local slot, its own Google Drive namespace, and its own 30-snapshot rollback history.
  - Atomic profile switching creates a local backup in `saves-backup/` and safely parks outgoing saves in `profiles/<id>/saves/` before activating the target profile.
  - Built-in Windows file/folder picker to import downloaded `.zip` / `.tar.gz` archives or folders (with smart root-folder unwrapping) or spin up a fresh empty playthrough directly from the launcher UI.
  - Shared `profiles-index.json` syncs newly created profiles across all your linked PCs automatically.
- **100% Configurable, Themeable & Localized**:
  - External `savedock.json` defines target executable, arguments, `.env` file, save directory, device label (defaults automatically to your Windows hostname `COMPUTERNAME`), and color palette.
  - Drop optional `hero.png`, `logo.png`, and `icon.ico` into `theme/` at runtime — or leave `theme/` empty to enjoy SaveDock's built-in procedural aurora backdrop and free geometric icon.
  - External JSON translation files in `locales/` (ships with built-in English and Italian, auto-detected from Windows UI language).

## Quick Start

1. Download or build `SaveDock.exe` and place a verified copy of [`rclone.exe`](https://rclone.org/downloads/) at `tools/rclone.exe`.
2. Copy [`examples/savedock.example.json`](examples/savedock.example.json) beside `SaveDock.exe` as `savedock.json` and edit `app` / `launch` paths.
3. *(Optional)* Drop custom `hero.png`, `logo.png`, and `icon.ico` into `theme/` (see [`examples/theme/README.md`](examples/theme/README.md)).
4. Launch `SaveDock.exe` (or add it to Steam as a Non-Steam Game).
5. On first launch, sign in to Google Drive (optional personal Google Cloud Desktop OAuth JSON in `Downloads` is detected, sealed into DPAPI, and securely shredded automatically).

### CLI Flags

| Flag | Description |
| --- | --- |
| `--config <path>` | Load an alternate `savedock.json` configuration file |
| `--setup-cloud` | Open the Google Drive link screen directly |
| `--preview` | Open an interactive UI preview with sample timeline data (no cloud or target launch) |
| `--no-sync` | Bypass cloud sync and launch the target directly |
| `--self-test` | Run DPAPI round-trip and local save hashing diagnostics into `logs/self-test.txt` |

Any other command-line arguments are forwarded to the target executable when `launch.pass_extra_args` is `true`.

## Controls

| Action | Gamepad (XInput) | Keyboard | Mouse |
| --- | --- | --- | --- |
| Confirm / Launch | `A` / `Start` | `Enter` / `Space` | Click button / Double-click card |
| History / Rollback | `Y` | `R` / `Y` | Click History |
| Save Profiles / Secondary | `X` | `X` | Click Profiles / button |
| Back / Exit (with confirm) | `B` | `Esc` | Click Back/Exit or `×` |
| Navigate / Scroll | `D-Pad` / `Left Stick` / `LB` `RB` | Arrow keys / `PgUp` `PgDn` | Scroll wheel / Click |

## Building from Source

Requires Rust (`1.88+`) with the `x86_64-pc-windows-msvc` target:

```bash
cargo build --release --target x86_64-pc-windows-msvc
```

To embed a custom PE icon at compile time instead of the built-in SaveDock icon, set `SAVEDOCK_ICON_ICO=/path/to/icon.ico`.

## License

GNU General Public License v3.0 or later ([`LICENSE`](LICENSE)).
