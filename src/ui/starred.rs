//! Modal xem & tìm kiếm tất cả tin nhắn đã đánh dấu sao (⭐) lưu cục bộ trong SQLite.

use gpui::prelude::*;
use gpui::{
    AnyElement, App, AsyncApp, Context, ElementId, Entity, FontWeight, SharedString, Subscription,
    Window, div, px,
};
use gpui_component::input::{Input, InputEvent, InputState};

use crate::api;
use crate::app::{AppStore, chat_actions, spawn_bg};
use crate::i18n::t;
use crate::ui::common::{fmt_time, modal_backdrop, modal_header, render_avatar};
use crate::ui::icons::{IconKind, icon};
use crate::ui::theme::{hex, hexa, palette};

pub struct StarredModalView {
    store: Entity<AppStore>,
    search_input: Entity<InputState>,
    items: Vec<api::StarredMessage>,
    loading: bool,
    only_active_thread: bool,
    load_gen: u64,
    last_open: bool,
    _subs: Vec<Subscription>,
}

impl StarredModalView {
    pub fn new(store: Entity<AppStore>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Tìm trong tin nhắn đã lưu…")
        });
        let mut subs = Vec::new();
        subs.push(cx.subscribe(&search_input, |this, _, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                this.reload(cx);
            }
        }));
        subs.push(cx.observe(&store, |this, store, cx| {
            let (open, filter_tid) = {
                let s = store.read(cx);
                (s.starred_open, s.starred_filter_tid.clone())
            };
            if open && !this.last_open {
                this.only_active_thread = filter_tid.is_some();
                this.reload(cx);
            }
            this.last_open = open;
            cx.notify();
        }));
        Self {
            store,
            search_input,
            items: Vec::new(),
            loading: false,
            only_active_thread: false,
            load_gen: 0,
            last_open: false,
            _subs: subs,
        }
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        self.load_gen = self.load_gen.wrapping_add(1);
        let my_gen = self.load_gen;
        let q = self.search_input.read(cx).value().to_string();
        let tid = if self.only_active_thread {
            self.store.read(cx).active.clone()
        } else {
            None
        };
        self.loading = true;
        cx.notify();
        cx.spawn(async move |this, cx: &mut AsyncApp| {
            let list = spawn_bg(async move {
                let q_opt = (!q.trim().is_empty()).then_some(q);
                tokio::task::spawn_blocking(move || {
                    api::starred_messages(tid.as_deref(), q_opt.as_deref(), 200)
                })
                .await
                .unwrap_or_default()
            })
            .await
            .unwrap_or_default();
            let _ = this.update(cx, |v, cx| {
                if v.load_gen == my_gen {
                    v.items = list;
                    v.loading = false;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn close(&self, cx: &mut App) {
        self.store.update(cx, |s, cx| {
            s.starred_open = false;
            s.starred_filter_tid = None;
            cx.notify();
        });
    }
}

impl Render for StarredModalView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (open, lang, theme_name, has_active) = {
            let s = self.store.read(cx);
            (
                s.starred_open,
                s.lang(),
                s.shell_settings.theme.clone(),
                s.active.is_some(),
            )
        };
        if !open {
            return div().into_any_element();
        }
        let pal = palette(&theme_name);
        let st_close = self.store.clone();
        let st_close2 = self.store.clone();

        let chip_all = div()
            .id("star-filter-all")
            .px(px(11.0))
            .py(px(5.0))
            .rounded_full()
            .bg(if !self.only_active_thread {
                pal.accent
            } else {
                pal.surface2
            })
            .text_size(px(12.0))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(if !self.only_active_thread {
                hex(0xffffff)
            } else {
                pal.text
            })
            .cursor_pointer()
            .on_click(cx.listener(|this, _, _, cx| {
                this.only_active_thread = false;
                this.reload(cx);
            }))
            .child(t(lang, "Tất cả hội thoại", "All chats"));

        let chip_cur: Option<AnyElement> = has_active.then(|| {
            div()
                .id("star-filter-cur")
                .px(px(11.0))
                .py(px(5.0))
                .rounded_full()
                .bg(if self.only_active_thread {
                    pal.accent
                } else {
                    pal.surface2
                })
                .text_size(px(12.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(if self.only_active_thread {
                    hex(0xffffff)
                } else {
                    pal.text
                })
                .cursor_pointer()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.only_active_thread = true;
                    this.reload(cx);
                }))
                .child(t(lang, "Hội thoại hiện tại", "Current chat"))
                .into_any_element()
        });

        let mut list = div()
            .id("star-list-scroll")
            .flex_1()
            .min_h(px(260.0))
            .max_h(px(460.0))
            .overflow_y_scroll()
            .px(px(14.0))
            .pb(px(14.0))
            .flex()
            .flex_col()
            .gap(px(8.0));

        if self.loading {
            list = list.child(
                div()
                    .py(px(28.0))
                    .text_center()
                    .text_size(px(13.0))
                    .text_color(pal.muted)
                    .child(t(lang, "Đang tải tin nhắn đã lưu…", "Loading starred messages…")),
            );
        } else if self.items.is_empty() {
            list = list.child(
                div()
                    .py(px(36.0))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(8.0))
                    .child(icon(IconKind::Star, 28.0, pal.muted))
                    .child(
                        div()
                            .text_size(px(13.0))
                            .text_color(pal.muted)
                            .child(t(
                                lang,
                                "Chưa có tin nhắn nào được đánh dấu sao",
                                "No starred messages yet",
                            )),
                    ),
            );
        } else {
            for (idx, item) in self.items.iter().enumerate() {
                let title = if !item.thread_name.trim().is_empty() {
                    item.thread_name.clone()
                } else if !item.sender.trim().is_empty() {
                    item.sender.clone()
                } else {
                    item.thread_id.clone()
                };
                let av = render_avatar(
                    &self.store,
                    &item.thread_avatar,
                    &title,
                    32.0,
                    item.is_group,
                    pal,
                    cx,
                );
                let who = if item.mine {
                    t(lang, "Bạn", "You").to_string()
                } else if !item.sender.trim().is_empty() {
                    item.sender.clone()
                } else {
                    title.clone()
                };
                let preview = if !item.text.trim().is_empty() {
                    item.text.clone()
                } else {
                    format!("[{}]", item.kind)
                };

                let tid_j = item.thread_id.clone();
                let mid_j = item.msg_id.clone();
                let cid_j = item.cli_id.clone();
                let ts_j = item.ts;
                let st_j = self.store.clone();

                let tid_u = item.thread_id.clone();
                let ts_u = item.ts;
                let txt_u = item.text.clone();
                let store_u = self.store.clone();
                let idx_u = idx;

                list = list.child(
                    div()
                        .id(ElementId::Name(SharedString::from(format!("star-row-{idx}"))))
                        .w_full()
                        .p(px(10.0))
                        .rounded(px(10.0))
                        .bg(pal.surface2)
                        .border_1()
                        .border_color(pal.border)
                        .hover(move |s| s.bg(pal.surface3))
                        .flex()
                        .items_start()
                        .gap(px(10.0))
                        .cursor_pointer()
                        .on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            let same_thread = st_j.read(cx).active.as_deref() == Some(tid_j.as_str());
                            st_j.update(cx, |s, cx| {
                                s.starred_open = false;
                                s.starred_filter_tid = None;
                                cx.notify();
                            });
                            chat_actions::select_thread_for_jump(st_j.clone(), tid_j.clone(), cx);
                            if same_thread {
                                chat_actions::jump_to(
                                    st_j.clone(),
                                    mid_j.clone(),
                                    cid_j.clone(),
                                    ts_j,
                                    cx,
                                );
                            } else {
                                let st_delay = st_j.clone();
                                let mid_d = mid_j.clone();
                                let cid_d = cid_j.clone();
                                cx.spawn(async move |cx: &mut AsyncApp| {
                                    cx.background_executor()
                                        .timer(std::time::Duration::from_millis(100))
                                        .await;
                                    cx.update(|cx| {
                                        chat_actions::jump_to(st_delay, mid_d, cid_d, ts_j, cx);
                                    });
                                })
                                .detach();
                            }
                        })
                        .child(av)
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(3.0))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap(px(8.0))
                                        .child(
                                            div()
                                                .text_size(px(12.5))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(pal.text)
                                                .truncate()
                                                .child(title),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(11.0))
                                                .text_color(pal.muted)
                                                .flex_shrink_0()
                                                .child(fmt_time(item.ts)),
                                        ),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.5))
                                        .text_color(pal.text2)
                                        .child(format!("{who}: {preview}")),
                                ),
                        )
                        .child(
                            div()
                                .id(ElementId::Name(SharedString::from(format!(
                                    "star-unstar-{idx_u}"
                                ))))
                                .size(px(28.0))
                                .rounded(px(7.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .flex_shrink_0()
                                .hover(|s| s.bg(hexa(0xf59e0b, 0.16)))
                                .cursor_pointer()
                                .on_click(cx.listener(move |_this, _, _, cx| {
                                    cx.stop_propagation();
                                    let t_bg = tid_u.clone();
                                    let tid_u2 = tid_u.clone();
                                    let tx_bg = txt_u.clone();
                                    let store_sync = store_u.clone();
                                    cx.spawn(async move |this, cx: &mut AsyncApp| {
                                        let _ = spawn_bg(async move {
                                            let _ = tokio::task::spawn_blocking(move || {
                                                api::star(&t_bg, ts_u, &tx_bg)
                                            })
                                            .await;
                                        })
                                        .await;
                                        store_sync.update(cx, |s, cx| {
                                            if s.active.as_deref() == Some(tid_u2.as_str()) {
                                                let mut changed = false;
                                                for m in &mut s.messages {
                                                    if m.ts == ts_u && m.starred {
                                                        m.starred = false;
                                                        changed = true;
                                                    }
                                                }
                                                if changed {
                                                    cx.notify();
                                                }
                                            }
                                        });
                                        let _ = this.update(cx, |v, cx| v.reload(cx));
                                    })
                                    .detach();
                                }))
                                .child(icon(IconKind::StarFilled, 15.0, hex(0xf59e0b))),
                        ),
                );
            }
        }

        let card = div()
            .w(px(560.0))
            .max_w_full()
            .max_h(px(620.0))
            .rounded(px(16.0))
            .bg(pal.surface)
            .border_1()
            .border_color(pal.border_strong)
            .shadow_lg()
            .overflow_hidden()
            .flex()
            .flex_col()
            .child(modal_header(
                format!(
                    "{} ({})",
                    t(lang, "Tin nhắn đã đánh dấu sao", "Starred messages"),
                    self.items.len()
                ),
                pal,
                move |_, cx| {
                    st_close2.update(cx, |s, cx| {
                        s.starred_open = false;
                        s.starred_filter_tid = None;
                        cx.notify();
                    });
                },
            ))
            .child(
                div()
                    .p(px(14.0))
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .child(Input::new(&self.search_input).cleanable(true))
                    .child({
                        let mut bar = div().flex().items_center().gap(px(8.0)).child(chip_all);
                        if let Some(c) = chip_cur {
                            bar = bar.child(c);
                        }
                        bar
                    }),
            )
            .child(list);

        modal_backdrop(
            "starred-modal-backdrop",
            pal,
            move |_, cx| {
                st_close.update(cx, |s, cx| {
                    s.starred_open = false;
                    s.starred_filter_tid = None;
                    cx.notify();
                });
            },
            card,
        )
    }
}
