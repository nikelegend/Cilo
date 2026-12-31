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
- **Group 1 Daily Productivity Features:**
  - **Per-Thread Drafts (`src/app/store.rs`, `src/app/chat_actions.rs`, `src/ui/composer.rs`, `src/ui/sidebar.rs`):** Saves unsent drafts per `thread_id` in `AppStore.drafts` (synced without triggering global `cx.notify()` on keystrokes), restores them automatically on thread switch, clears on send, and displays a red **`[Bản nháp]`** prefix in sidebar rows.
  - **Quick Screenshot Capture (`src/app/chat_actions.rs`, `src/ui/composer.rs`, `src/ui/mod.rs`):** Composer camera button (`tool-screenshot`) and global shortcuts (`Ctrl+Alt+S` hides Cilo while snipping; `Ctrl+Alt+A` keeps Cilo visible) launch the OS native region capture tool on `spawn_bg` (`ms-screenclip:` + clipboard signature polling on Windows, `screencapture -i` on macOS, `grim+slurp`/`spectacle`/`gnome-screenshot`/`xfce4-screenshooter`/`scrot`/`import` on Linux) and queue the PNG directly into `pending_attachments`.
  - **Quick Conversation Switcher (`src/ui/quick_switcher.rs`, `src/ui/mod.rs`):** Spotlight-style `Ctrl+K` modal intercepted via `cx.intercept_keystrokes` (before `TextareaState` bindings), featuring accent-insensitive Vietnamese search (NFC + NFD), unread/draft/pinned prioritization, hidden PIN-locked thread exclusion, and `↑`/`↓`/`Enter`/`Esc` navigation.
  - **App Lock with PIN & Idle Auto-Lock (`src/system/mod.rs`, `src/system/window_state.rs`, `src/system/notification.rs`, `src/ui/app_lock.rs`, `src/ui/rail.rs`, `src/ui/settings.rs`):** Optional 4–8 digit PIN hashed with Argon2id (`<salt>|argon2id$<hash>`) on `spawn_bg`, fail-closed verification, full-screen `deferred(90)` lock overlay (`Ctrl+L` or rail lock button), configurable idle auto-lock (`Off` / `5` / `15` / `30` min), and automatic notification body masking while locked (`system::is_app_locked_flag()`).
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
  - Bundles pinned `ffmpeg` binary (without `ffprobe`, saving ~105 MB on Windows / ~70 MB on macOS) directly into Windows (`bin/ffmpeg.exe`, `FFMPEG-LICENSE.txt` in both `Cilo-Setup-x64.exe` and `.zip`, SHA-256 verified) and macOS (`Cilo.app/Contents/MacOS/bin/ffmpeg`); `src/app/video_player.rs` probes duration/dimensions/rotation/audio streams via `ffmpeg -i` stderr fallback (`probe_video_via_ffmpeg`).

## Group 2 Features (Multi-Account, Starred Browser, DND, Chat Export)
- **Multi-Account Support (Concurrent WebSockets, 0ms Hot-Switch):**
  - `crates/zalo-app/src/accounts.rs`: manages `<data_dir>/accounts.json` (`AccountMeta`, `AccountsIndex`), auto-migrates legacy `session.json` into `<data_dir>/accounts/<uid>/session.json`, and tracks `active_uid`.
  - `crates/zalo-app/src/core.rs` & `crates/zalo-app/src/session.rs`: `AppCore::new_for_account`, `restore_for_uid`, per-account session persistence in `complete_login` / cleanup on `logout` and `force_logout`.
  - `src/api.rs`: `AccountRegistry` holding `cores: RwLock<HashMap<String, ManagedCore>>`, `active_uid`, `login_core`, and tagged `(account_uid, event, payload)` channel (`take_tagged_events()`, `ADD_ACCOUNT_TAG = "__add_account__"`). Exposes `restore_all_accounts()`, `promote_login_core_to_active()`, `switch_active_account()`, `add_account_qr_start()`, `add_account_qr_cancel()`, `logout_account()`, `drop_expired_account()`, `update_account_meta()`.
  - `src/app/store.rs` & `src/app/events.rs`: `AccountUiItem`, `AccountUiSnapshot` RAM cache (`save_active_account_snapshot()` / `restore_account_snapshot()`), `total_unread_all_accounts()` across active + background accounts, background notification prefix `[<AccountName>]` with `__acc__:<uid>:<tid>` click routing (isolated per-account dedupe/cooldown + seamless account switch), incoming call tagging, expired-session failover to remaining accounts (plus multi-account guard on `data-wiped`/`logged-out`), and `account_uid`-aware `open-thread` switching.
  - `src/ui/rail.rs`, `src/ui/add_account.rs`, `src/ui/mod.rs`: inactive account avatar strip with unread badges, `+` button opening `AddAccountModalView` (`deferred(65)`) without logging out the current account, and `Ctrl+1..=9` hot-switch shortcuts.
- **Starred Messages Browser:**
  - `crates/zalo-app/src/db.rs`: partial index `idx_messages_starred_ts`, `list_starred_messages(thread_id, query, limit)` with accent-insensitive Vietnamese search (`fold_vi_diacritics`) and `CASE WHEN c.conv_type = 'group' THEN 1 ELSE 0 END`.
  - `src/ui/starred.rs` (`StarredModalView`, `deferred(62)`): search, All/Current chat filter, jump to message (`select_thread_for_jump` + `jump_to`), and quick unstar. Accessible from the rail (`rail-btn-starred`) and chat Info panel (`info-btn-starred`).
- **Do Not Disturb (DND):**
  - `src/system/window_state.rs`: `dnd_until_ms`, `dnd_schedule_enabled`, `dnd_start_min` (default `1320` = 22:00), `dnd_end_min` (default `420` = 07:00), and overnight helpers (`is_dnd_active_at`, `is_dnd_active_now`, `next_morning_7am_ms`).
  - `src/system/notification.rs`, `src/system/sound.rs`, `src/system/dock_badge.rs`: silences desktop popups, alert sounds (`should_play_incoming_sound`), and taskbar flashes (`flash_taskbar`) while DND is active (checked both before firing and inside helpers).
  - `src/ui/rail.rs`, `src/ui/mod.rs`, `src/ui/settings.rs`: Moon rail button (`rail-btn-dnd`) with amber active dot + anchored popover (`deferred(55)`: 1h / 4h / until 07:00 / Off / Quiet hours schedule), plus Settings → Chung → Soạn thảo & thông báo DND card with `studio_switch` and 30-minute steppers.
- **Export Chat History (`.html` / `.txt`):**
  - `crates/zalo-app/src/db.rs`: `export_thread_messages(thread_id, from_ts, to_ts)` ordered chronologically ascending (excludes hidden/trashed messages).
  - `src/app/export.rs`: `ExportMessage`, `escape_html` (XSS-safe), `sanitize_export_filename`, `parse_ymd_bounds`, `format_chat_txt`, `format_chat_html`.
  - `src/ui/export_modal.rs` (`ExportChatModalView`, `deferred(63)`): HTML/TXT selector, All/7d/30d/90d/Custom `YYYY-MM-DD` filter, native `rfd::AsyncFileDialog` save on `spawn_bg`. Accessible from chat Info panel (`info-btn-export`).

## Calling / VoIP Fixes (Windows & Cross-Platform)
- **Windows Audio Engine (`crates/zalo-media/src/audio.rs`, `crates/zalo-media/Cargo.toml`):**
  - Uses RAII `HighResTimerGuard` (`winmm::timeBeginPeriod(1)` / `timeEndPeriod(1)`) inside both 1-on-1 (`AudioEngine`) and group (`GroupAudioEngine`) playback threads so 20 ms jitter-buffer pacing sleeps accurately on Windows instead of 31.25 ms.
  - Added continuous `StreamingResampler` (preserving `prev_sample` & fractional `phase` across 20 ms frames), `cpal::SampleFormat::I32` support, 40 ms pre-buffer priming (`primed: AtomicBool`) with underrun re-priming, automatic fallback to default OS input/output device when opening a saved device fails, and `default_device_names()`.
  - Emits Opus-encoded silence packets at 50 pkt/s for ~2 s before retrying when no microphone is available (non-Linux) so receive-only calls do not trigger poor-connection disconnects.
  - Moved `libc` under `[target.'cfg(unix)'.dependencies]` and gated `std::io::{Read, Write}` behind `#[cfg(target_os = "linux")]`.
- **FFmpeg 9.1 Video Decoding & Windows Self-Preview (`crates/zalo-media/src/video.rs`, `crates/zalo-app/src/call_video.rs`):**
  - Replaced `-fflags nobuffer -probesize 32` (which drops 100% of raw H.264 frames in FFmpeg 9.1) with `-nostdin -probesize 4096 -analyzeduration 0 -flags low_delay -threads 1` + `-strict unofficial -pix_fmt yuvj420p -flush_packets 1` in both `VideoDecoder::start` and `FfmpegMjpegPipe`.
  - Unified non-Linux remote decoding & local self-preview (`1v1-local`, `grp-local`) on `FfmpegMjpegPipe`, adding H.264/HEVC auto-respawn and clean `Drop` process termination (`kill` + `wait`) to eliminate zombie `ffmpeg.exe` processes.
- **Orphan `ring_ring` Filtering & Camera Hot-Swap (`crates/zalo-app/src/call_engine.rs`, `crates/zalo-app/src/call.rs`, `src/api.rs`, `src/ui/active_call_window.rs`):**
  - Ignores orphan `ring_ring` events that lack an existing incoming call, `session`, and `relays` (`should_ignore_orphan_ring_ring`) to prevent phantom incoming call popups from calls started on another device.
  - Fixed `preferred_camera_device()` on Windows/macOS to validate saved DirectShow/AVFoundation names against `list_video_devices()` instead of `Path::exists()`.
  - Added `system_default_audio_devices()` via `cpal` on non-Linux and async camera hot-swap (`Cmd::RestartCamera` + `api::call_set_video_device`) in `ActiveCallWindowView` for both 1-on-1 and group calls.
