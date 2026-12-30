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
- **Base OS data dir (`base_data_dir()`):** `<OS data dir>/io.cilo.Cilo`
- **Custom data dir (`default_data_dir()`):**
  - Supports moving all Cilo data (`accounts/`, `zalo-lite.db*`, `thumbs/`, `rich-cache/`, `session.json`, `emoji-*`, logs, settings) to another drive/folder via Settings → **Chung → Tải xuống & lưu trữ → Thư mục dữ liệu (DB & cache)** (or `CILO_DATA_DIR` env var).
  - Stores a small pointer file `<base_data_dir>/data-dir.txt` pointing to the custom directory.
  - `migrate_data_dir()` copies only known Cilo data entries (`CILO_DATA_ENTRIES`) to the target folder, updates `data-dir.txt`, and writes `.cilo-cleanup-old.txt` so `cleanup_pending_old_data_dir()` safely frees old Cilo data on drive `C:` at the next startup (avoiding Windows SQLite/`app.log` file lock errors and never deleting unrelated user files).
- **OS Keyring service:** `io.cilo.Cilo` (single 32-byte `master_key_v1`, HKDF salt `cilo-vault-v1`)
- **Windows autostart:** `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\Cilo` (default: off)
- **Windows installer:** `packaging/windows/cilo.iss` (`AppId={{B80718AC-0E0C-404C-9B92-089F75B6F071}`)

## Auto-Updater Policy (Ed25519 + SHA-256 Verified)
- All links and update endpoints to the upstream `todo-laterx/zalux-r` repository have been removed.
- `src/system/updater.rs` is **opt-in at compile time only**: updates are enabled whenever **both** compile-time env vars are provided (automatically wired in `.github/workflows/release.yml` via `CILO_GITHUB_REPO` + `secrets.UPDATER_PUBLIC_KEY` and signed via `secrets.UPDATER_SIGNING_KEY`):
  - `CILO_GITHUB_REPO` (`owner/repo`, validated slug)
  - `CILO_UPDATER_PUBKEY` (Ed25519 public key in Base64)
- When either is missing (local unsigned builds): `updater::updates_enabled()` returns `false` and no network requests are ever made.
- When both are set (CI release builds):
  - `auto_check_updates` defaults to `true` in `src/system/window_state.rs`.
  - `updater_actions::start_background_update_check` checks GitHub Releases 12s after startup and every 2 hours; on self-replaceable installs (Windows user-local, Linux AppImage, macOS `.app`), it automatically downloads & verifies SHA-256 + Ed25519 in the background and notifies the user to 1-click restart & apply.

## Windows Notifications & Taskbar Integration
- **Toast Popup Notifications (`src/system/notification.rs`):**
  - Registers AppUserModelID `io.cilo.Cilo` in `HKCU\Software\Classes\AppUserModelId\io.cilo.Cilo` (`DisplayName = "Cilo"`, `IconUri = <exe_dir>/cilo.png`) and calls `SetCurrentProcessExplicitAppUserModelID("io.cilo.Cilo")` on startup via `SystemManager::install()` before creating the main window.
  - Sends native Windows 10/11 Toast popups via `notify_rust` using `.app_id("io.cilo.Cilo")` with automatic fallback if WinRT returns an error.
- **Taskbar Unread Badge & Flash (`src/system/dock_badge.rs`):**
  - `win_taskbar::publisher_loop()` locates the main visible window via `EnumWindows` and updates `WM_SETICON` (`ICON_BIG` 64×64 + `ICON_SMALL` 32×32) with pixel-baked red unread count badges whenever `tray::unread_total()` changes, destroying previous `HICON` handles cleanly.
  - `dock_badge::flash_taskbar()` invokes `FlashWindowEx` (`FLASHW_TRAY | FLASHW_TIMERNOFG`, 3 flashes) on incoming messages/calls when the window is unfocused.
- **Sync Modal Access & Startup Prompt (`src/ui/rail.rs`, `src/ui/settings.rs`, `src/app/events.rs`, `src/system/window_state.rs`):**
  - Dedicated **Sync (`rail-btn-sync`)** button on the left navigation rail above Settings (with live green dot & percentage tooltip while syncing) and a **Đồng bộ** shortcut in Settings → Chung → Tải xuống & lưu trữ so users can reopen the sync popup anytime.
  - On startup (`boot_session` when restoring an existing logged-in session), if `ShellSettings.prompt_sync_on_startup` (default `true`, configurable in Settings → Hệ thống) is enabled, Cilo automatically opens the Sync modal prompting the user to click **Bắt đầu đồng bộ** to pull missed messages sent/received on mobile while the PC was off.
- **Custom External Ringtones & Alert Sounds (`src/system/sound.rs`, `src/ui/settings.rs`):**
  - `sound::import_custom_sound()` validates (`.mp3`/`.wav`/`.ogg`, ≤ 20 MB), sanitizes filenames into `ringtone-<name>.<ext>` or `noti-<name>.<ext>`, copies into `sounds_dir()`, and avoids overwriting bundled sounds; `sound::delete_custom_sound()` deletes user-imported sounds while protecting bundled assets.
  - Settings → Âm thanh exposes an **"Thêm nhạc chuông ngoài / Thêm âm báo ngoài (.mp3, .wav, .ogg)"** native file picker (via `rfd::AsyncFileDialog` on `spawn_bg`) and a per-row delete button for custom sounds.
- **Windows Vietnamese IME / EVKey Input Hardening (`src/ui/composer.rs`, `crates/gpui-pre-windows-patch`):**
  - Guards instant emoticon conversion (`convert_instant_shortcode`) so it only runs when typing forward (`val.len() > prev_len`) after a whitespace delimiter (never during fast Backspace or mid-syllable EVKey `SendInput` bursts).
  - Skips `sync_editor_decorations` and redundant `ComposerView::cx.notify()` on plain-text keystrokes (while preserving live `@mention` popup updates whenever `@` is present).
  - Patches `gpui-pre-windows` via `[patch.crates-io]` (`crates/gpui-pre-windows-patch/src/platform.rs`) for EVKey/UniKey `SendInput(KEYEVENTF_UNICODE)` bursts:
    - Calls `TranslateMessage` **immediately** on `WM_KEYDOWN(VK_PACKET)` without any intervening `PeekMessageW` so Windows `win32k.sys` never overwrites the single per-thread `wchInjected` slot across consecutive `VK_PACKET` characters (which previously turned `'i' + U+0300` into `U+0300 + U+0300` → `m̀̀`).
    - Scopes all `WM_CHAR..=WM_UNICHAR` draining to `PM_REMOVE | PM_QS_POSTMESSAGE` in both `GetMessageW` and `run_foreground_task` so draining posted chars never scans the hardware keyboard queue while still preserving strict FIFO ordering between `VK_BACK` and Unicode `WM_CHAR`.
  - Handles **Unicode tổ hợp (NFD)** combining diacritical marks (`U+0300..=U+036F`, `U+1AB0..=U+1AFF`, `U+1DC0..=U+1DFF`, `U+20D0..=U+20FF`, `U+FE20..=U+FE2F`) via **`cx.intercept_keystrokes(...)`** in `ComposerView::new` (running *before* GPUI's `KeyBinding` `Backspace` action, whereas `capture_key_down` runs after): when Backspace hits a collapsed cursor immediately after a combining mark, it deletes only that single UTF-16 code point (matching Chromium/Notepad/VS Code) instead of `gpui-base`'s default full grapheme-cluster deletion, preventing EVKey NFD from over-deleting preceding base letters and spaces (`per` → `er`, `Chời` → `cời`, `@Tà` → `@T̀`). Also strips combining marks in `fold_vi_ascii` so NFD `@mention` queries match NFC member names in the popup.
- **Group `@mention` Sending (`src/app/chat_actions.rs`, `src/api.rs`, `src/ui/composer.rs`):**
  - Resolves `@Name` (longest-name-first, word-boundary safe) and `@All` (`uid: "-1", type: 1`) against the active group's member list into Zalo PC's UTF-16 `mentionInfo` JSON array (`[{pos, len, uid, type}]`) and passes it through `api::send_text_full` → `AppCore::send_text_with_styles` → `/api/group/mention` (or `/api/group/quote` with `mentionInfo`), so tagged members receive real Zalo notifications and highlight properly on Zalo Mobile/PC.
  - Also adds `@All` suggestion to the group `@mention` popup in `src/ui/composer.rs`.

## Release CI & QR Login Flow
- **QR Login (`crates/zalo-core/src/qr.rs`, `crates/zalo-core/src/webqr.rs`, `crates/zalo-app/src/session.rs`):**
  - Synced with upstream `zalux-r` v1.1.2 QR fixes (`1b3026c`, `facd1fb`, `e7d2524`, `ddd7561`, `7a22342`).
  - Handles Zalo's 2-step QR rotation (`error_code: -20`, `"Vui lòng thử lại QR mới."` returning `ntk` token without `base64_qr` alongside `uid`): classifies as `QrStatus::NewQr` first, wraps `ntk` into `http://zaloapp.com/qr/l?tk=<ntk>`, renders PNG locally via `qrcode` + `image`, updates UI immediately, and polls the rotated `chk_wait_scan` without delay.
  - Clears stale cookies before `request_qr`, sanitizes hostname, strips `Max-Age<=0`/`Expires=1970` cookies in `absorb_cookies`, omits empty `cookie:` header on `poll_scan`, treats `error_code: 18012` (`"Invalid status"` on `pc-status` right after scan) as `Waiting` instead of `Expired`, handles iOS `classify_scan_response` + `classify_confirm_response`, and logs QR state transitions to `app.log`.
- **Release CI (`.github/workflows/release.yml`):**
  - Builds 4 targets on `v*` tag push (public repo = unlimited GitHub Actions minutes): `linux-deb-appimage`, `linux-rpm`, `windows` (x64), and `macos-arm64` (Apple Silicon). macOS Intel (`x64`) remains removed.
  - Bundles pinned `ffmpeg` + `ffprobe` binaries directly into Windows (`bin/ffmpeg.exe`, `bin/ffprobe.exe` in both `Cilo-Setup-x64.exe` and `.zip`, SHA-256 verified) and macOS (`Cilo.app/Contents/MacOS/bin/`) so video playback works out of the box without installing system FFmpeg.
