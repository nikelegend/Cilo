//! Modal quét mã QR để thêm tài khoản Zalo thứ 2/3 song song mà không đăng xuất tài khoản hiện tại.

use std::sync::Arc;

use gpui::prelude::*;
use gpui::{
    App, AsyncApp, Context, Entity, FontWeight, ImageSource, ObjectFit, RenderImage, Subscription,
    Window, div, img, px,
};

use crate::app::{AppEvent, AppStore, events, media_cache};
use crate::i18n::t;
use crate::ui::common::{action_btn, modal_backdrop, modal_header, render_avatar};
use crate::ui::theme::{hex, palette};

fn decode_qr(store: &Entity<AppStore>, raw: &str, cx: &mut App) -> Option<Arc<RenderImage>> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let src = if trimmed.starts_with("data:image/") {
        trimmed.to_string()
    } else {
        format!("data:image/png;base64,{trimmed}")
    };
    let (tx, rx) = tokio::sync::oneshot::channel::<String>();
    if let Some(hit) = media_cache::request_image(src, 0, 0, move |key| {
        let _ = tx.send(key);
    }) {
        return Some(hit);
    }
    let weak = store.downgrade();
    cx.spawn(async move |cx: &mut AsyncApp| {
        if let Ok(key) = rx.await {
            let _ = weak.update(cx, |s, cx| {
                s.media_cache_rev = s.media_cache_rev.wrapping_add(1);
                cx.emit(AppEvent::MediaCacheUpdated(key));
                cx.notify();
            });
        }
    })
    .detach();
    None
}

pub struct AddAccountModalView {
    store: Entity<AppStore>,
    _sub: Subscription,
}

impl AddAccountModalView {
    pub fn new(store: Entity<AppStore>, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let sub = cx.observe(&store, |_, _, cx| cx.notify());
        Self { store, _sub: sub }
    }
}

impl Render for AddAccountModalView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (open, lang, theme, qr_raw, qr_msg, qr_err, qr_busy, qr_name, qr_avatar) = {
            let s = self.store.read(cx);
            (
                s.add_account_open,
                s.lang(),
                s.shell_settings.theme.clone(),
                s.add_qr_image.clone(),
                s.add_qr_msg.clone(),
                s.add_qr_err,
                s.add_qr_busy,
                s.add_qr_name.clone(),
                s.add_qr_avatar.clone(),
            )
        };
        if !open {
            return div().into_any_element();
        }
        let pal = palette(&theme);
        let qr_img = qr_raw.as_deref().and_then(|r| decode_qr(&self.store, r, cx));
        let st_close = self.store.clone();
        let st_close2 = self.store.clone();
        let st_cancel = self.store.clone();
        let st_refresh = self.store.clone();

        let qr_box = div()
            .size(px(216.0))
            .rounded(px(14.0))
            .bg(hex(0xffffff))
            .border_1()
            .border_color(pal.border_strong)
            .flex()
            .items_center()
            .justify_center()
            .p(px(10.0))
            .child(if let Some(im) = qr_img {
                img(ImageSource::Render(im))
                    .size(px(196.0))
                    .object_fit(ObjectFit::Contain)
                    .into_any_element()
            } else {
                div()
                    .text_size(px(12.5))
                    .text_color(hex(0x475569))
                    .text_center()
                    .child(if qr_busy {
                        t(lang, "Đang tạo mã QR…", "Generating QR…")
                    } else {
                        t(lang, "Bấm Tạo mã mới", "Click Refresh QR")
                    })
                    .into_any_element()
            });

        let mut body = div()
            .p(px(18.0))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(12.0))
            .child(qr_box);

        if !qr_name.is_empty() || !qr_avatar.is_empty() {
            let av = render_avatar(&self.store, &qr_avatar, &qr_name, 30.0, false, pal, cx);
            body = body.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .px(px(12.0))
                    .py(px(6.0))
                    .rounded_full()
                    .bg(pal.surface2)
                    .border_1()
                    .border_color(pal.border)
                    .child(av)
                    .child(
                        div()
                            .text_size(px(12.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(pal.text)
                            .child(qr_name),
                    ),
            );
        }

        if !qr_msg.is_empty() {
            body = body.child(
                div()
                    .text_size(px(12.5))
                    .text_color(if qr_err { pal.danger } else { pal.muted })
                    .text_center()
                    .child(qr_msg),
            );
        }

        body = body.child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(action_btn(
                    "add-acc-refresh",
                    t(lang, "Tạo mã mới", "Refresh QR"),
                    false,
                    false,
                    pal,
                    move |_, cx| {
                        events::start_add_account_qr(st_refresh.clone(), cx);
                    },
                ))
                .child(action_btn(
                    "add-acc-cancel",
                    t(lang, "Đóng", "Close"),
                    false,
                    false,
                    pal,
                    move |_, cx| {
                        events::cancel_add_account_qr(st_cancel.clone(), cx);
                    },
                )),
        );

        let card = div()
            .w(px(360.0))
            .max_w_full()
            .rounded(px(16.0))
            .bg(pal.surface)
            .border_1()
            .border_color(pal.border_strong)
            .shadow_lg()
            .overflow_hidden()
            .flex()
            .flex_col()
            .child(modal_header(
                t(lang, "Thêm tài khoản Zalo", "Add Zalo account"),
                pal,
                move |_, cx| {
                    events::cancel_add_account_qr(st_close2.clone(), cx);
                },
            ))
            .child(body);

        modal_backdrop(
            "add-account-backdrop",
            pal,
            move |_, cx| {
                events::cancel_add_account_qr(st_close.clone(), cx);
            },
            card,
        )
    }
}
