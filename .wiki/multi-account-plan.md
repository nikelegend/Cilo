# Plan: Multi-Account Support (2+ Accounts in 1 App)

> Status: **Implemented** (verified with workspace checks, unit tests, and clippy)

## Implementation Summary
- **Phase 1 (Per-Account Storage):** `crates/zalo-app/src/accounts.rs` (`accounts.json`, auto-migration from legacy `session.json` into `accounts/<uid>/session.json`), `AppCore::new_for_account`, `restore_for_uid`, per-account save/cleanup in `session.rs`.
- **Phase 2 (`AccountRegistry`):** `src/api.rs` manages `cores: HashMap<String, ManagedCore>`, `active_uid`, `login_core`, `ADD_ACCOUNT_TAG = "__add_account__"`, and tagged `(account_uid, event, payload)` stream via `take_tagged_events()`.
- **Phase 3 (UI State & Event Routing):** `src/app/store.rs` (`AccountUiItem`, `AccountUiSnapshot`, `save_active_account_snapshot`, `restore_account_snapshot`, `total_unread_all_accounts`) and `src/app/events.rs` (`handle_tagged_event`, `handle_add_account_event`, `switch_account`, `logout_account`, `load_me` metadata sync).
- **Phase 4 (Switcher & Add-Account UI):** `src/ui/rail.rs` (inactive account avatars with unread badges + `+` button), `src/ui/add_account.rs` (`AddAccountModalView`, `deferred(65)`), and `Ctrl+1..=9` hot-switch in `src/ui/mod.rs`.
- **Phase 5 (OS Integration):** Total unread badge summed across all accounts, background notifications & incoming calls prefixed with `[<AccountName>]`, and `account_uid`-aware `open-thread` switching.

## Existing Multi-Account-Ready Foundations
- `crates/zalo-app/src/db.rs`: SQLCipher DB already isolated per account at `<data_dir>/accounts/<uid>/zalo-lite.db`.
- `crates/zalo-app/src/vault.rs`: Single `master_key_v1` in OS Keyring (`io.cilo.Cilo`) already derives per-account DB keys via `HKDF("db-v1:<uid>")` and encrypts session secrets with `AAD = uid`.
- `crates/zalo-app/src/core.rs`: `AppCore` is self-contained (owns its own `db`, `ctx`, `imei`, `cookies`, `ws_out`, `sync`, `call`, `group`).

## Current Bottlenecks to Refactor
1. Single `<data_dir>/session.json` file.
2. `src/api.rs` global singleton `static SHARED: OnceLock<Shared>` holding only 1 `Arc<AppCore>` and untagged `(String, Value)` events.
3. `src/app/store.rs` (`AppStore`) holds single-account UI state.

## Target Architecture: `AccountManager` + Concurrent WebSockets (0ms Hot-Switch)
- All logged-in accounts keep lightweight WebSocket connections alive simultaneously.
- Active account renders in the main window; background accounts receive messages, update unread badges, fire desktop notifications, and handle incoming call alerts.

## Implementation Phases

### Phase 1 — Per-Account Session Storage (`crates/zalo-app`)
- Add `<data_dir>/accounts.json` storing `[{ uid, name, avatar, added_at, order }]` + `active_uid`.
- Move session file to `<data_dir>/accounts/<uid>/session.json` (auto-migrate legacy `session.json` once).
- Persist a distinct `imei` per account (critical so Zalo never treats two accounts as the same device and kicks a session).
- Namespace auxiliary caches (e.g., `cilo-packs.json`, recent stickers, drafts) by `uid`.

### Phase 2 — Replace `SHARED` Singleton with `AccountRegistry` (`src/api.rs`)
- Hold `cores: RwLock<HashMap<AccountId, Arc<AppCore>>>`, `active_account: RwLock<Option<AccountId>>`, plus a temporary `"__pending_login__"` slot during QR add-account flow.
- Tag all emitted events as `(AccountId, String, Value)` into a unified event pump.
- Keep existing `api::*` methods delegating to `active_core()`, and add `list_accounts()`, `switch_account(uid)`, `start_add_account_qr()`, `complete_add_account()`, `logout_account(uid, wipe)`.

### Phase 3 — Split `AppStore` into Global + Per-Account State (`src/app/store.rs`, `src/app/events.rs`)
- **Global:** `active_uid`, `accounts`, `shell_settings`, `update_state`, `settings_open`, `add_account_modal`.
- **Per-account (`HashMap<String, AccountState>`):** `threads`, `active`, `messages`, `draft`, `pending_attachments`, `search`, `conv_labels`, `unread_total`, `sync_progress`, `session_gen`.
- Route incoming events by `ev_uid`: direct UI update if active, background state update + unread/notification if inactive.

### Phase 4 — Account Switcher & Add-Account UI (`src/ui/rail.rs`, `src/ui/login.rs`)
- Left rail: vertical list of account avatars with active highlight + per-account unread badges + `+` button to open QR login modal without logging out current account.
- Right-click context menu per account: switch, mute notifications, logout.
- Keyboard shortcuts: `Ctrl+1`, `Ctrl+2`, ..., `Ctrl+Tab`.

### Phase 5 — Shared OS Resources (Notifications, Tray, Calls)
- **Notifications (`src/system/notification.rs`):** Include account label when ≥2 accounts are logged in; clicking switches account and opens the thread.
- **Tray / Dock badge (`src/system/tray.rs`, `src/system/dock_badge.rs`):** Sum unread counts across all accounts.
- **Calls (`call_engine.rs`, `group_engine.rs`):** Show receiving account on `IncomingCallWindowView`; guard mic/camera so an incoming call on account B cleanly warns/handles when account A is already in a call.
