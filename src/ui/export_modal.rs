//! Modal xuất lịch sử trò chuyện ra file `.html` (đẹp, hỗ trợ dark mode / in ấn) hoặc `.txt`.

use gpui::prelude::*;
use gpui::{App, AsyncApp, Context, Entity, FontWeight, Subscription, Window, div, px};
use gpui_component::input::{Input, InputState};

use crate::api;
use crate::app::{AppStore, export, spawn_bg};
use crate::i18n::t;
use crate::system;
use crate::ui::common::{action_btn, modal_backdrop, modal_header};
use crate::ui::theme::{hex, palette};

#[derive(Clone, Copy, PartialEq, Eq)]
enum ExportFmt {
    Html,
    Txt,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ExportRange {
    All,
    Days7,
    Days30,
    Days90,
    Custom,
}

pub struct ExportChatModalView {
    store: Entity<AppStore>,
    fmt: ExportFmt,
    range: ExportRange,
    from_input: Entity<InputState>,
    to_input: Entity<InputState>,
    busy: bool,
    err: String,
    _sub: Subscription,
}

impl ExportChatModalView {
    pub fn new(store: Entity<AppStore>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let from_input = cx.new(|cx| InputState::new(window, cx).placeholder("YYYY-MM-DD"));
        let to_input = cx.new(|cx| InputState::new(window, cx).placeholder("YYYY-MM-DD"));
        let sub = cx.observe(&store, |_, _, cx| cx.notify());
        Self {
            store,
            fmt: ExportFmt::Html,
            range: ExportRange::All,
            from_input,
            to_input,
            busy: false,
            err: String::new(),
            _sub: sub,
        }
    }

    fn run_export(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some((tid, name, is_group)) = self.store.read(cx).export_modal.clone() else {
            return;
        };
        let now_ms = system::unix_ms();
        let (from_ts, to_ts) = match self.range {
            ExportRange::All => (None, None),
            ExportRange::Days7 => (Some(now_ms - 7 * 86_400_000), Some(now_ms)),
            ExportRange::Days30 => (Some(now_ms - 30 * 86_400_000), Some(now_ms)),
            ExportRange::Days90 => (Some(now_ms - 90 * 86_400_000), Some(now_ms)),
            ExportRange::Custom => {
                let f = self.from_input.read(cx).value().to_string();
                let t = self.to_input.read(cx).value().to_string();
                match export::parse_ymd_bounds(&f, &t) {
                    Ok(pair) => pair,
                    Err(e) => {
                        self.err = e;
                        cx.notify();
                        return;
                    }
                }
            }
        };
        let ext = if self.fmt == ExportFmt::Html {
            "html"
        } else {
            "txt"
        };
        let default_name = format!("{}.{ext}", export::sanitize_export_filename(&name));
        let is_html = self.fmt == ExportFmt::Html;
        self.err.clear();
        self.busy = true;
        cx.notify();

        let store_c = self.store.clone();
        cx.spawn(async move |this, cx: &mut AsyncApp| {
            let pick = spawn_bg(async move {
                rfd::AsyncFileDialog::new()
                    .set_file_name(&default_name)
                    .add_filter(if is_html { "HTML" } else { "Text" }, &[ext])
                    .save_file()
                    .await
                    .map(|h| h.path().to_path_buf())
            })
            .await
            .ok()
            .flatten();

            let Some(out_path) = pick else {
                let _ = this.update(cx, |v, cx| {
                    v.busy = false;
                    cx.notify();
                });
                return;
            };

            let name_bg = name.clone();
            let res = spawn_bg(async move {
                let msgs = tokio::task::spawn_blocking(move || {
                    api::export_thread_messages(&tid, from_ts, to_ts)
                })
                .await
                .map_err(|e| e.to_string())?;
                let count = msgs.len();
                let content = if is_html {
                    export::format_chat_html(&name_bg, is_group, &msgs)
                } else {
                    export::format_chat_txt(&name_bg, &msgs)
                };
                tokio::task::spawn_blocking(move || std::fs::write(&out_path, content))
                    .await
                    .map_err(|e| e.to_string())?
                    .map_err(|e| format!("Không ghi được file: {e}"))?;
                Ok::<usize, String>(count)
            })
            .await
            .unwrap_or_else(|e| Err(e.to_string()));

            let _ = this.update(cx, |v, cx| {
                v.busy = false;
                match res {
                    Ok(count) => {
                        store_c.update(cx, |s, cx| {
                            s.export_modal = None;
                            let msg = if s.lang().is_en() {
                                format!("Exported {count} messages")
                            } else {
                                format!("Đã xuất {count} tin nhắn thành công")
                            };
                            s.show_toast(msg, false, cx);
                        });
                    }
                    Err(e) => v.err = e,
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl Render for ExportChatModalView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (target, lang, theme_name) = {
            let s = self.store.read(cx);
            (
                s.export_modal.clone(),
                s.lang(),
                s.shell_settings.theme.clone(),
            )
        };
        let Some((_tid, name, _is_group)) = target else {
            return div().into_any_element();
        };
        let pal = palette(&theme_name);
        let st_close = self.store.clone();
        let st_close2 = self.store.clone();
        let st_cancel = self.store.clone();

        let chip = |id: &'static str,
                    label: &'static str,
                    active: bool,
                    on_click: Box<dyn Fn(&mut Window, &mut App) + 'static>| {
            div()
                .id(id)
                .px(px(11.0))
                .py(px(6.0))
                .rounded(px(8.0))
                .bg(if active { pal.accent } else { pal.surface2 })
                .border_1()
                .border_color(if active { pal.accent } else { pal.border })
                .text_size(px(12.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(if active { hex(0xffffff) } else { pal.text })
                .cursor_pointer()
                .hover(|s| s.opacity(0.9))
                .on_click(move |_, w, cx| {
                    cx.stop_propagation();
                    on_click(w, cx);
                })
                .child(label)
        };

        let weak_h = cx.entity().downgrade();
        let weak_t = cx.entity().downgrade();
        let fmt_row = div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(chip(
                "exp-fmt-html",
                t(lang, "HTML đẹp (in/lưu trữ)", "Rich HTML"),
                self.fmt == ExportFmt::Html,
                Box::new(move |_, cx| {
                    let _ = weak_h.update(cx, |v, cx| {
                        v.fmt = ExportFmt::Html;
                        cx.notify();
                    });
                }),
            ))
            .child(chip(
                "exp-fmt-txt",
                t(lang, "TXT thuần", "Plain TXT"),
                self.fmt == ExportFmt::Txt,
                Box::new(move |_, cx| {
                    let _ = weak_t.update(cx, |v, cx| {
                        v.fmt = ExportFmt::Txt;
                        cx.notify();
                    });
                }),
            ));

        let mut range_row = div().flex().flex_wrap().items_center().gap(px(6.0));
        for (id, lbl, val) in [
            ("exp-r-all", t(lang, "Tất cả", "All"), ExportRange::All),
            ("exp-r-7", t(lang, "7 ngày", "7 days"), ExportRange::Days7),
            ("exp-r-30", t(lang, "30 ngày", "30 days"), ExportRange::Days30),
            ("exp-r-90", t(lang, "90 ngày", "90 days"), ExportRange::Days90),
            ("exp-r-c", t(lang, "Tuỳ chọn", "Custom"), ExportRange::Custom),
        ] {
            let weak = cx.entity().downgrade();
            range_row = range_row.child(chip(
                id,
                lbl,
                self.range == val,
                Box::new(move |_, cx| {
                    let _ = weak.update(cx, |v, cx| {
                        v.range = val;
                        v.err.clear();
                        cx.notify();
                    });
                }),
            ));
        }

        let mut body = div()
            .p(px(16.0))
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(
                div()
                    .text_size(px(12.5))
                    .text_color(pal.muted)
                    .child(format!(
                        "{}: {name}",
                        t(lang, "Hội thoại", "Conversation")
                    )),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        div()
                            .text_size(px(12.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(pal.text)
                            .child(t(lang, "Định dạng", "Format")),
                    )
                    .child(fmt_row),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        div()
                            .text_size(px(12.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(pal.text)
                            .child(t(lang, "Khoảng thời gian", "Date range")),
                    )
                    .child(range_row),
            );

        if self.range == ExportRange::Custom {
            body = body.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(pal.muted)
                                    .child(t(lang, "Từ ngày", "From")),
                            )
                            .child(Input::new(&self.from_input)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(pal.muted)
                                    .child(t(lang, "Đến ngày", "To")),
                            )
                            .child(Input::new(&self.to_input)),
                    ),
            );
        }

        if !self.err.is_empty() {
            body = body.child(
                div()
                    .text_size(px(12.0))
                    .text_color(pal.danger)
                    .child(self.err.clone()),
            );
        }

        let weak_go = cx.entity().downgrade();
        let footer = div()
            .px(px(16.0))
            .py(px(12.0))
            .border_t_1()
            .border_color(pal.border)
            .flex()
            .items_center()
            .justify_end()
            .gap(px(8.0))
            .child(action_btn(
                "exp-cancel-btn",
                t(lang, "Huỷ", "Cancel"),
                false,
                false,
                pal,
                move |_, cx| {
                    st_cancel.update(cx, |s, cx| {
                        s.export_modal = None;
                        cx.notify();
                    });
                },
            ))
            .child(action_btn(
                "exp-save-btn",
                if self.busy {
                    t(lang, "Đang xuất…", "Exporting…")
                } else {
                    t(lang, "Xuất file…", "Export file…")
                },
                true,
                false,
                pal,
                move |_, cx| {
                    let _ = weak_go.update(cx, |v, cx| v.run_export(cx));
                },
            ));

        let card = div()
            .w(px(460.0))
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
                t(lang, "Xuất lịch sử trò chuyện", "Export chat history"),
                pal,
                move |_, cx| {
                    st_close2.update(cx, |s, cx| {
                        s.export_modal = None;
                        cx.notify();
                    });
                },
            ))
            .child(body)
            .child(footer);

        modal_backdrop(
            "export-modal-backdrop",
            pal,
            move |_, cx| {
                st_close.update(cx, |s, cx| {
                    s.export_modal = None;
                    cx.notify();
                });
            },
            card,
        )
    }
}
