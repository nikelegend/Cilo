//! Huy hiệu số tin chưa đọc trên **icon dock / taskbar** Linux thông qua giao thức DBus
//! chuẩn `com.canonical.Unity.LauncherEntry`.
//!
//! Dù tên có "Unity", signal này là **de facto protocol** cho badge count /
//! progress trên Linux: GNOME (Dash-to-Dock, Ubuntu Dock, Dash-to-Panel),
//! KDE Plasma (libtaskmanager `SmartLauncherBackend`), Plank, Latte, COSMIC
//! taskbar đều lắng nghe đặc tả D-Bus này trên Linux desktop.
//! đúng payload này. Chạy được trên cả X11 lẫn **Wayland** (thuần DBus session,
//! không đụng X properties).
//!
//! Định dạng tín hiệu D-Bus:
//!
//! ```text
//! signal com.canonical.Unity.LauncherEntry.Update(s app_uri, a{sv} props)
//!   app_uri = "application://cilo.desktop"
//!   props   = { "count": int64, "count-visible": bool }   (count != 0 → true)
//!   path    = /com/canonical/unity/launcherentry/<pid>    (AppArmor snap-safe)
//! ```
//!
//! Dash-to-Dock nghe mọi sender/path (`launcherAPI.js` subscribe với
//! sender/path null) rồi map `app_uri` → `app.id` của icon dock
//! (`appIconIndicators.js:756 lookupById(app.id)`); Plasma cũng match theo
//! desktop id. Vì thế **app phải có .desktop** (window-backed app của GNOME có
//! id `window:<n>`, không match được): `crate::system::appicon` cài
//! `cilo.desktop` + icon hicolor khi chạy, id trùng WM_CLASS/app_id
//! (`cilo`, tên binary) → shell gắn đúng icon.
//!
//! Độ bền:
//! - publisher poll `tray::unread_total()` (nguồn única, cùng static với bake
//!   tray/icon cửa sổ) mỗi `POLL` ms; chỉ emit khi count **đổi** so với lần
//!   emit trước (không spam bus, không stale).
//! - thread resync nghe `NameOwnerChanged` của `com.canonical.Unity` (tên mà
//!   Dash-to-Dock/Ubuntu Dock tự own): dock bật lại/restart → re-emit state
//!   hiện tại ngay, badge không mất cho tới lần thay đổi unread kế tiếp.
//! - DBus fail (không session bus, bus rớt) → thread im lặng rút lui: fallback
//!   tray bake + icon cửa sổ + title vẫn chạy (xem tray.rs).
//!
//! Không cài method `Query` (protocol gốc khuyến nghị nhưng Dash-to-Dock lẫn
//! hầu hết trình quản lý dock hiện đại đều chỉ lắng nghe tín hiệu `Update`).

#[cfg(target_os = "linux")]
use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::time::Duration;

/// Nhận diện app — phải trùng id `.desktop`, `StartupWMClass` và WM_CLASS/app_id
/// cửa sổ (binary name `cilo`). Sửa một chỗ nào đó phải sửa cả `appicon.rs`.
pub const DESKTOP_ID: &str = "cilo.desktop";
/// Tên bus mà dock (Dash-to-Dock/Ubuntu Dock) tự own khi sống; owner change
/// của nó = dock (re)start → re-emit.
pub const UNITY_NAME: &str = "com.canonical.Unity";
pub const IFACE: &str = "com.canonical.Unity.LauncherEntry";
/// Nhịp đọc static unread — cùng tần số với tick bake của tray.rs (400 ms).
pub const POLL: Duration = Duration::from_millis(400);

/// URI app cho app_uri — dash-to-dock bỏ scheme rồi key theo đuôi này.
pub fn app_uri() -> String {
    format!("application://{DESKTOP_ID}")
}

/// Object path phát signal: base + pid (chữ số thuần — pattern AppArmor của
/// snapd `unity7` là `/com/canonical/unity/launcherentry/[0-9]*`).
pub fn object_path() -> String {
    format!("/com/canonical/unity/launcherentry/{}", std::process::id())
}

/// State đếm cho properties: clamp ≥ 0, `count-visible` chỉ khi > 0
/// (`count == 0` → `count-visible = false` để ẩn huy hiệu trên dock).
pub fn badge_state(count: i64) -> (i64, bool) {
    let c = count.max(0);
    (c, c > 0)
}

/// Chỉ emit khi count đổi so với lần emit trước (`None` = chưa emit lần nào →
/// emit luôn ở tick đầu: dock học được state ngay khi app mở, kể cả 0).
pub fn should_emit(last: Option<i64>, count: i64) -> bool {
    last != Some(count)
}

/// Predicate resync: owner mới **không rỗng** = có dock vừa own tên
/// (old→""→new = restart dock; new→"" = dock tắt, không cần gì).
pub fn resync_needed(new_owner: &str) -> bool {
    !new_owner.is_empty()
}

/// Bật publisher (lazy, một lần/process). Gọi thoải mái từ `set_unread`:
/// gọi thứ hai là no-op. Thread chết khi DBus lỗi — fallback tray/title vẫn chạy.
pub fn ensure_publisher() {
    static STARTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    let started = std::thread::Builder::new()
        .name("dock-badge".into())
        .spawn(publisher_loop);
    if started.is_err() {
        STARTED.store(false, Ordering::SeqCst);
    }
}

/// Publisher: một connection session dài hạn, mỗi `POLL` đọc static unread và
/// emit khi đổi. `zbus::block_on` theo operation (pattern notify-rust);
/// socket reader của connection chạy trên task riêng nên vẫn sống giữa các
/// block_on. Blocking sleep nằm NGOÀI future — không nghẽn reader.
#[cfg(target_os = "linux")]
fn publisher_loop() {
    use zbus::Connection;

    use crate::system::tray;

    let Ok(conn) = zbus::block_on(Connection::session()) else {
        tracing::debug!("[shell] không có session bus — dock badge tắt");
        return;
    };
    spawn_resync_watcher();

    let mut last: Option<i64> = None;
    loop {
        let count = tray::unread_total();
        if should_emit(last, count) {
            if zbus::block_on(emit_update(&conn, count)).is_err() {
                // Bus rớt/conn chết → degrade: tray + icon cửa sổ + title còn.
                tracing::debug!("[shell] dock badge: bus mất — ngừng publisher");
                return;
            }
            last = Some(count);
        }
        std::thread::sleep(POLL);
    }
}

#[cfg(target_os = "windows")]
mod win_taskbar {
    use std::ptr;
    use std::sync::atomic::{AtomicIsize, Ordering};

    use windows_sys::Win32::Foundation::{HWND, LPARAM};
    use windows_sys::core::BOOL;
    use windows_sys::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS,
        DeleteObject,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateIconIndirect, DestroyIcon, EnumWindows, FLASHW_TIMERNOFG, FLASHW_TRAY, FLASHWINFO,
        FlashWindowEx, GW_OWNER, GetWindow, GetWindowThreadProcessId, HICON, ICON_BIG, ICON_SMALL,
        ICONINFO, IsWindowVisible, SendMessageW, WM_SETICON,
    };

    use crate::system::tray::{
        badge_label, bake_badge, base_icon_rgba, rgba_to_premultiplied_bgra, unread_total,
    };

    use super::POLL;

    static LAST_BIG_ICON: AtomicIsize = AtomicIsize::new(0);
    static LAST_SMALL_ICON: AtomicIsize = AtomicIsize::new(0);

    unsafe extern "system" fn enum_find_main_wnd(hwnd: HWND, lparam: LPARAM) -> BOOL {
        if IsWindowVisible(hwnd) == 0 {
            return 1;
        }
        // Bỏ qua cửa sổ con/owned (tooltip, popup, tray message window).
        if !GetWindow(hwnd, GW_OWNER).is_null() {
            return 1;
        }
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == std::process::id() {
            let out = lparam as *mut HWND;
            if !out.is_null() {
                *out = hwnd;
            }
            return 0; // dừng duyệt
        }
        1
    }

    pub(super) fn find_main_hwnd() -> HWND {
        let mut found: HWND = ptr::null_mut();
        unsafe {
            EnumWindows(
                Some(enum_find_main_wnd),
                (&mut found as *mut HWND) as LPARAM,
            );
        }
        found
    }

    unsafe fn create_hicon(base_rgba: &[u8], size: usize, unread: i64) -> HICON {
        let mut rgba = base_rgba.to_vec();
        let lbl = badge_label(unread);
        if !lbl.is_empty() {
            bake_badge(&mut rgba, size, &lbl);
        }
        let bgra = rgba_to_premultiplied_bgra(&rgba);

        let mut bmi: BITMAPINFO = core::mem::zeroed();
        bmi.bmiHeader = BITMAPINFOHEADER {
            biSize: core::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size as i32,
            biHeight: -(size as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            biSizeImage: bgra.len() as u32,
            ..Default::default()
        };

        let mut bits: *mut core::ffi::c_void = ptr::null_mut();
        let hbm_color = CreateDIBSection(
            ptr::null_mut(),
            &bmi,
            DIB_RGB_COLORS,
            &mut bits,
            ptr::null_mut(),
            0,
        );
        if hbm_color.is_null() || bits.is_null() {
            if !hbm_color.is_null() {
                DeleteObject(hbm_color);
            }
            return ptr::null_mut();
        }
        ptr::copy_nonoverlapping(bgra.as_ptr(), bits as *mut u8, bgra.len());

        let mask_bytes = vec![0u8; (size * size) / 8];
        let hbm_mask = CreateBitmap(
            size as i32,
            size as i32,
            1,
            1,
            mask_bytes.as_ptr() as *const core::ffi::c_void,
        );
        if hbm_mask.is_null() {
            DeleteObject(hbm_color);
            return ptr::null_mut();
        }

        let ii = ICONINFO {
            fIcon: 1,
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: hbm_mask,
            hbmColor: hbm_color,
        };
        let hicon = CreateIconIndirect(&ii);
        DeleteObject(hbm_color);
        DeleteObject(hbm_mask);
        hicon
    }

    pub(super) fn publisher_loop() {
        let Some((base_big, big_sz)) = base_icon_rgba(64) else {
            return;
        };
        let Some((base_small, small_sz)) = base_icon_rgba(32) else {
            return;
        };
        let mut last_count: Option<i64> = None;
        let mut last_hwnd: isize = 0;

        loop {
            let hwnd = find_main_hwnd();
            let count = unread_total().max(0);
            if !hwnd.is_null() && (last_count != Some(count) || last_hwnd != hwnd as isize) {
                unsafe {
                    let hbig = create_hicon(&base_big, big_sz, count);
                    if !hbig.is_null() {
                        SendMessageW(hwnd, WM_SETICON, ICON_BIG as usize, hbig as isize);
                        let prev = LAST_BIG_ICON.swap(hbig as isize, Ordering::SeqCst);
                        if prev != 0 && prev != hbig as isize {
                            DestroyIcon(prev as HICON);
                        }
                    }
                    let hsmall = create_hicon(&base_small, small_sz, count);
                    if !hsmall.is_null() {
                        SendMessageW(hwnd, WM_SETICON, ICON_SMALL as usize, hsmall as isize);
                        let prev = LAST_SMALL_ICON.swap(hsmall as isize, Ordering::SeqCst);
                        if prev != 0 && prev != hsmall as isize {
                            DestroyIcon(prev as HICON);
                        }
                    }
                }
                last_count = Some(count);
                last_hwnd = hwnd as isize;
            }
            std::thread::sleep(POLL);
        }
    }

    pub(super) fn flash_taskbar() {
        let hwnd = find_main_hwnd();
        if hwnd.is_null() {
            return;
        }
        unsafe {
            let info = FLASHWINFO {
                cbSize: core::mem::size_of::<FLASHWINFO>() as u32,
                hwnd,
                dwFlags: FLASHW_TRAY | FLASHW_TIMERNOFG,
                uCount: 3,
                dwTimeout: 0,
            };
            FlashWindowEx(&info);
        }
    }
}

#[cfg(target_os = "windows")]
fn publisher_loop() {
    win_taskbar::publisher_loop();
}

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
fn publisher_loop() {}

/// Nhấp nháy icon Cilo trên thanh Taskbar Windows khi có tin nhắn mới lúc cửa sổ không focus.
pub fn flash_taskbar() {
    if crate::system::window_state::settings().is_dnd_active_now() {
        return;
    }
    #[cfg(target_os = "windows")]
    win_taskbar::flash_taskbar();
}

/// Watcher resync: nghe dock bật lại (`com.canonical.Unity` có owner mới) và
/// re-emit state hiện tại — badge sống qua restart dock/re-login mà không cần
/// đợi lần đổi unread kế tiếp. Connection riêng + block_on một future dài hạn
/// (stream phải được poll liên tục — không dùng `Connection::spawn`: API
/// doc(hidden) của zbus, không phụ thuộc).
#[cfg(target_os = "linux")]
fn spawn_resync_watcher() {
    use futures_lite::stream::StreamExt;
    use zbus::{Connection, Proxy};

    use crate::system::tray;

    let started = std::thread::Builder::new()
        .name("dock-badge-resync".into())
        .spawn(|| {
            zbus::block_on(async {
                let Ok(conn) = Connection::session().await else {
                    return;
                };
                let Ok(proxy) = Proxy::new(
                    &conn,
                    "org.freedesktop.DBus",
                    "/org/freedesktop/DBus",
                    "org.freedesktop.DBus",
                )
                .await
                else {
                    return;
                };
                let Ok(mut stream) = proxy
                    .receive_signal_with_args("NameOwnerChanged", &[(0, UNITY_NAME)])
                    .await
                else {
                    return;
                };
                while let Some(msg) = stream.next().await {
                    // Signature NameOwnerChanged = (sss): name, old, new (rỗng = none).
                    let gained = msg
                        .body()
                        .deserialize::<(String, String, String)>()
                        .ok()
                        .map(|(_, _old, new)| resync_needed(&new))
                        .unwrap_or(false);
                    if gained {
                        let count = tray::unread_total();
                        if emit_update(&conn, count).await.is_err() {
                            return; // bus rớt — publisher tự degrade.
                        }
                    }
                }
            });
        });
    if started.is_err() {
        // Không tài nguyên thread → chấp nhận: badge chỉ mất khi dock restart.
    }
}

#[cfg(not(target_os = "linux"))]
fn spawn_resync_watcher() {}

/// Phát `Update` với properties `{count, count-visible}` — payload giống hệt
/// đặc tả `com.canonical.Unity.LauncherEntry` mà KDE Plasma và GNOME Dock hỗ trợ.
#[cfg(target_os = "linux")]
async fn emit_update(conn: &zbus::Connection, count: i64) -> zbus::Result<()> {
    use zbus::Variant;

    let (count, visible) = badge_state(count);
    let mut props: HashMap<&str, Variant> = HashMap::new();
    props.insert("count", Variant::new(count));
    props.insert("count-visible", Variant::new(visible));
    conn.emit_signal(
        None::<()>,
        object_path(),
        IFACE,
        "Update",
        &(app_uri(), props),
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_uri_matches_desktop_id() {
        assert_eq!(app_uri(), "application://cilo.desktop");
        // Dash-to-dock strip scheme: `appUri.replace(/(^\w+:|^)\/\//, '')`
        // → key = "cilo.desktop" — phải khớp DESKTOP_ID.
        let key = app_uri().replace("application://", "");
        assert_eq!(key, DESKTOP_ID);
    }

    #[test]
    fn object_path_is_apparmor_safe() {
        // Pattern snapd unity7: path suffix chỉ được là chữ số.
        let path = object_path();
        let base = "/com/canonical/unity/launcherentry/";
        assert!(path.starts_with(base));
        let suffix = &path[base.len()..];
        assert!(!suffix.is_empty());
        assert!(suffix.chars().all(|c| c.is_ascii_digit()), "{path}");
    }

    /// Unread total / reset setting: âm và 0 → badge ẩn; dương → hiện.
    #[test]
    fn badge_state_clamps_and_hides_zero() {
        assert_eq!(badge_state(0), (0, false));
        assert_eq!(badge_state(-5), (0, false)); // negative → 0 + ẩn
        assert_eq!(badge_state(1), (1, true));
        assert_eq!(badge_state(42), (42, true));
        assert_eq!(badge_state(i64::MAX), (i64::MAX, true));
    }

    /// No stale count: cùng giá trị → không emit lại; đổi → emit; None (chưa
    /// emit) → luôn emit để dock học state thật ngay cả khi đó là 0.
    #[test]
    fn should_emit_dedupes_and_syncs_initial() {
        assert!(should_emit(None, 0));
        assert!(should_emit(None, 3));
        assert!(should_emit(Some(0), 1));
        assert!(!should_emit(Some(3), 3));
        assert!(!should_emit(Some(0), 0)); // reset về 0 lặp lại → im
        assert!(should_emit(Some(3), 0)); // reset setting/logout → emit clear
    }

    #[test]
    fn resync_only_when_owner_gained() {
        assert!(resync_needed(":1.42"));
        assert!(!resync_needed("")); // owner biến mất = dock tắt
    }

    /// Sống: emit thật qua session bus và nghe lại từ connection khác — chứng
    /// wire format đúng `(sa{sv})` với đúng app_uri/keys mà dock đọc. Rule
    /// chỉ lọc interface+member (mọi sender/path) — đúng cách dash-to-dock
    /// subscribe; Proxy-based receive không dùng được vì match rule kèm
    /// `sender=` destination mà signal không mang destination.
    /// Chạy tay (cần session DBus):
    /// `cargo test dock_badge::emit_update_live -- --ignored --nocapture`
    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "cần session DBus thật: cargo test emit_update_live -- --ignored --nocapture"]
    fn emit_update_live_signal_roundtrip() {
        use futures_lite::stream::StreamExt;
        use std::time::Duration;

        // Receiver trước (match rule kịp đăng ký trước khi emit).
        let rx = std::thread::spawn(|| {
            zbus::block_on(async {
                let conn = zbus::Connection::session().await?;
                let rule = zbus::match_rule::MatchRule::builder()
                    .msg_type(zbus::message::Type::Signal)
                    .interface(IFACE)
                    .member("Update")
                    .build()?;
                let mut stream = zbus::MessageStream::for_match_rule(rule, &conn, None).await?;
                let Some(Ok(msg)) = stream.next().await else {
                    return Err(zbus::Error::InputOutput(
                        std::io::Error::other("stream đóng giữa chừng").into(),
                    ));
                };
                let body = msg.body();
                let (uri, props): (String, HashMap<String, zbus::Variant>) = body.deserialize()?;
                let count: i64 = props["count"].downcast_ref::<i64>()?;
                let visible: bool = props["count-visible"].downcast_ref::<bool>()?;
                Ok::<_, zbus::Error>((uri, count, visible))
            })
        });

        std::thread::sleep(Duration::from_millis(300)); // cho match rule vào
        let conn = zbus::block_on(zbus::Connection::session()).expect("session bus");
        zbus::block_on(emit_update(&conn, 7)).expect("emit");

        let (uri, count, visible) = rx.join().expect("receiver sống").expect("nhận được signal");
        assert_eq!(uri, app_uri());
        assert_eq!((count, visible), badge_state(7));
    }
}
