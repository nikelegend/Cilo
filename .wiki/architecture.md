# Cilo — Architecture & Branding Notes

## Overview
- **Product:** Cilo (`cilo`), native Pure Rust + GPUI desktop client for Zalo (forked from Zalux under `GPL-3.0-only`).
- **Repository:** `https://github.com/nikelegend/Cilo`
- **App ID:** `io.cilo.Cilo`
- **Workspace crates:**
  - `cilo` (root binary, `src/`): GPUI UI, `AppStore`, system integrations (tray, notifications, sound, autostart, updater).
  - `crates/zalo-core`: Zalo protocol, crypto, WebSocket, sync-v2, VoIP transport.
  - `crates/zalo-app`: `AppCore`, SQLCipher encrypted DB (`zalo-lite.db`), OS Keyring vault (`io.cilo.Cilo`), sync, chat, media, call engines.
  - `crates/zalo-media`: Opus / H264 / audio & video device capture.

## Data & Keyring Paths
- **App data dir:** `<OS data dir>/io.cilo.Cilo`
- **OS Keyring service:** `io.cilo.Cilo` (single 32-byte `master_key_v1`, HKDF salt `cilo-vault-v1`)
- **Windows autostart:** `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\Cilo` (default: off)
- **Windows installer:** `packaging/windows/cilo.iss` (`AppId={{B80718AC-0E0C-404C-9B92-089F75B6F071}`)

## Auto-Updater Policy (Disabled by Default)
- All links and update endpoints to the upstream `todo-laterx/zalux-r` repository have been removed, and the old `origin` git remote was detached.
- `src/system/updater.rs` is **opt-in at compile time only**: updates are completely disabled unless **both** compile-time env vars are provided:
  - `CILO_GITHUB_REPO` (`owner/repo`, validated slug)
  - `CILO_UPDATER_PUBKEY` (Ed25519 public key in Base64)
- When either is missing (all default local builds):
  - `updater::updates_enabled()` returns `false`.
  - No background check or HTTP request to GitHub is ever made.
  - `auto_check_updates` defaults to `false` in `src/system/window_state.rs`.
  - Update buttons, auto-check toggle, and GitHub footer links are hidden in Settings (`src/ui/settings.rs`).
- When both are set (e.g. in `.github/workflows/release.yml` on your own repo), both SHA-256 and Ed25519 signature verification are strictly mandatory.
