//! Màn hình khoá ứng dụng bằng mã PIN (`Ctrl+L` hoặc tự khoá khi rảnh).
//!
//! Xác thực mã PIN bằng **Argon2id** trên luồng nền (`spawn_bg`) theo hướng fail-closed,
//! phủ kín toàn bộ cửa sổ ở mức ưu tiên `deferred(90)` để che mọi nội dung chat phía sau.

use gpui::prelude::*;
use gpui::{
    div, img, px, AnyElement, Context, Entity, Focusable as _, FontWeight, ImageSource,
    KeyDownEvent, MouseButton, ObjectFit, Subscription, Window,
};
use gpui_component::input::{Input, InputEvent, InputState};

use crate::app::{media_cache, spawn_bg, AppEvent, AppStore};
use crate::i18n::t;
use crate::system;
use crate::ui::icons::{icon, IconKind};
use crate::ui::theme::{hexa, palette};

pub struct AppLockOverlayView {
    store: Entity<AppStore>,
    pin_input: Entity<InputState>,
    error_msg: String,
    verifying: bool,
    was_locked: bool,
    _subs: Vec<Subscription>,
}

impl AppLockOverlayView {
    pub fn new(store: Entity<AppStore>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let lang = store.read(cx).lang();
        let pin_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(t(lang, "Nhập mã PIN (4–8 chữ số)…", "Enter PIN (4–8 digits)…"))
                .masked(true)
        });

        let mut subs = Vec::new();
        subs.push(cx.observe(&store, |this, store, cx| {
            let locked = store.read(cx).app_locked;
            if locked != this.was_locked {
                this.was_locked = locked;
                this.error_msg.clear();
                this.verifying = false;
            }
            cx.notify();
        }));
        subs.push(cx.subscribe_in(
            &pin_input,
            window,
            |this, _, ev: &InputEvent, window, cx| {
                if matches!(ev, InputEvent::PressEnter { .. }) {
                    this.try_unlock(window, cx);
                }
            },
        ));

        Self {
            store,
            pin_input,
            error_msg: String::new(),
            verifying: false,
            was_locked: false,
            _subs: subs,
        }
    }

    fn try_unlock(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.verifying {
            return;
        }
        let stored_hash = self.store.read(cx).shell_settings.app_lock_pin_hash.clone();
        if stored_hash.is_empty() {
            self.store.update(cx, |s, cx| {
                s.set_app_locked(false);
                s.note_user_activity();
                cx.emit(AppEvent::FocusComposer);
                cx.notify();
            });
            return;
        }
        let pin = self.pin_input.read(cx).value().trim().to_string();
        if pin.is_empty() {
            return;
        }
        self.verifying = true;
        self.error_msg.clear();
        cx.notify();

        let pin_bg = pin;
        let win_handle = window.window_handle();
        cx.spawn(async move |weak, cx| {
            let ok = spawn_bg(async move {
                tokio::task::spawn_blocking(move || system::verify_app_lock_pin(&stored_hash, &pin_bg))
                    .await
                    .unwrap_or(false)
            })
            .await
            .unwrap_or(false);

            cx.update(|cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.verifying = false;
                    if ok {
                        this.error_msg.clear();
                        let _ = win_handle.update(cx, |_, window, cx| {
                            this.pin_input.update(cx, |inp, cx| {
                                inp.set_value(String::new(), window, cx);
                            });
                        });
                        this.store.update(cx, |s, cx| {
                            s.set_app_locked(false);
                            s.note_user_activity();
                            cx.emit(AppEvent::FocusComposer);
                            cx.notify();
                        });
                    } else {
                        let lang = this.store.read(cx).lang();
                        this.error_msg = t(
                            lang,
                            "Mã PIN không đúng, vui lòng thử lại",
                            "Incorrect PIN, please try again",
                        )
                        .to_string();
                        let _ = win_handle.update(cx, |_, window, cx| {
                            this.pin_input.update(cx, |inp, cx| {
                                inp.set_value(String::new(), window, cx);
                                inp.focus(window, cx);
                            });
                        });
                        cx.notify();
                    }
                });
            });
        })
        .detach();
    }

    fn handle_capture_key(
        &mut self,
        ev: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if ev.keystroke.key.eq_ignore_ascii_case("enter") {
            cx.stop_propagation();
            self.try_unlock(window, cx);
        } else if ev.keystroke.key.eq_ignore_ascii_case("escape") {
            cx.stop_propagation();
        }
    }
}

impl Render for AppLockOverlayView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (locked, lang, pal, me_name) = {
            let s = self.store.read(cx);
            (
                s.app_locked,
                s.lang(),
                palette(&s.shell_settings.theme),
                if s.me.name.trim().is_empty() {
                    "Cilo".to_string()
                } else {
                    s.me.name.clone()
                },
            )
        };

        if !locked {
            return div().into_any_element();
        }

        if !self.pin_input.focus_handle(cx).is_focused(window) {
            self.pin_input.update(cx, |inp, cx| inp.focus(window, cx));
        }

        let logo_el: AnyElement = if let Some(logo) = media_cache::cilo_logo() {
            div()
                .size(px(56.0))
                .rounded(px(14.0))
                .overflow_hidden()
                .child(
                    img(ImageSource::Render(logo))
                        .size(px(56.0))
                        .rounded(px(14.0))
                        .object_fit(ObjectFit::Cover),
                )
                .into_any_element()
        } else {
            div()
                .size(px(56.0))
                .rounded(px(14.0))
                .bg(pal.accent)
                .flex()
                .items_center()
                .justify_center()
                .child(icon(IconKind::Lock, 26.0, pal.accent_ink))
                .into_any_element()
        };

        let mut card = div()
            .id("app-lock-card")
            .w(px(360.0))
            .px(px(28.0))
            .py(px(28.0))
            .rounded(px(18.0))
            .bg(pal.glass)
            .border_1()
            .border_color(pal.border_strong)
            .shadow_lg()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(14.0))
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .capture_key_down(cx.listener(Self::handle_capture_key))
            .child(
                div()
                    .relative()
                    .child(logo_el)
                    .child(
                        div()
                            .absolute()
                            .bottom(px(-4.0))
                            .right(px(-4.0))
                            .size(px(22.0))
                            .rounded_full()
                            .bg(pal.accent)
                            .border_2()
                            .border_color(pal.glass)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icon(IconKind::Lock, 11.0, pal.accent_ink)),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(3.0))
                    .child(
                        div()
                            .text_size(px(17.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(pal.text)
                            .child(t(lang, "Cilo đang được khoá", "Cilo is locked")),
                    )
                    .child(
                        div()
                            .text_size(px(12.5))
                            .text_color(pal.muted)
                            .child(me_name),
                    ),
            )
            .child(
                div().w_full().child(
                    Input::new(&self.pin_input)
                        .w_full(),
                ),
            );

        if !self.error_msg.is_empty() {
            card = card.child(
                div()
                    .w_full()
                    .px(px(10.0))
                    .py(px(7.0))
                    .rounded(px(8.0))
                    .bg(hexa(0xf05d67, if pal.is_dark { 0.14 } else { 0.10 }))
                    .border_1()
                    .border_color(hexa(0xf05d67, 0.35))
                    .text_size(px(12.0))
                    .text_color(pal.danger)
                    .child(self.error_msg.clone()),
            );
        }

        let verifying = self.verifying;
        card = card.child(
            div()
                .id("app-lock-unlock-btn")
                .w_full()
                .py(px(9.0))
                .rounded(px(10.0))
                .bg(pal.accent)
                .text_color(pal.accent_ink)
                .text_size(px(13.5))
                .font_weight(FontWeight::SEMIBOLD)
                .flex()
                .items_center()
                .justify_center()
                .gap(px(6.0))
                .when(verifying, |d| d.opacity(0.65))
                .when(!verifying, |d| {
                    d.cursor_pointer()
                        .hover(move |s| s.bg(pal.accent2))
                        .on_click(cx.listener(|this, _, window, cx| {
                            cx.stop_propagation();
                            this.try_unlock(window, cx);
                        }))
                })
                .child(icon(IconKind::Unlock, 15.0, pal.accent_ink))
                .child(if verifying {
                    t(lang, "Đang kiểm tra…", "Verifying…")
                } else {
                    t(lang, "Mở khoá", "Unlock")
                }),
        );

        div()
            .id("app-lock-backdrop")
            .absolute()
            .inset_0()
            .bg(pal.bg)
            .flex()
            .items_center()
            .justify_center()
            .occlude()
            .on_scroll(|_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .child(card)
            .into_any_element()
    }
}
