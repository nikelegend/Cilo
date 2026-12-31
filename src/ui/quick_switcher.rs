//! Hộp thoại nhảy nhanh hội thoại (`Ctrl+K` Quick Switcher) kiểu Spotlight.
//!
//! Hỗ trợ tìm tiếng Việt không dấu (cả NFC lẫn NFD tổ hợp), ưu tiên hội thoại có tin chưa đọc,
//! bản nháp chưa gửi hoặc được ghim, điều hướng bằng phím `↑`/`↓`/`Enter`/`Esc`.

use std::collections::HashMap;

use gpui::prelude::*;
use gpui::{
    div, px, AnyElement, Context, Entity, Focusable as _, FontWeight, KeyDownEvent,
    MouseButton, SharedString, Subscription, Window,
};
use gpui_component::input::{Input, InputEvent, InputState};

use crate::api;
use crate::app::{chat_actions, AppStore};
use crate::i18n::t;
use crate::ui::common::{count_badge, fmt_rel_time, render_avatar, render_group_avatar};
use crate::ui::composer::fold_vi_ascii;
use crate::ui::icons::{icon, IconKind};
use crate::ui::theme::{hex, hexa, palette};

const MAX_RESULTS: usize = 12;

/// Lọc và xếp hạng danh sách hội thoại cho Quick Switcher (`Ctrl+K`).
/// - Loại trừ hội thoại ẩn đã khoá PIN (`hidden && pin_protected`).
/// - Khớp không phân biệt hoa/thường & dấu tiếng Việt (hỗ trợ cả NFD).
/// - Khi rỗng: ưu tiên ghim, bản nháp chưa gửi, chưa đọc, rồi mới nhất.
/// - Khi có từ khoá: ưu tiên khớp tiền tố, sau đó khớp chuỗi con, rồi mới nhất.
pub(crate) fn filter_quick_switcher_threads<'a>(
    threads: &'a [api::Thread],
    drafts: &HashMap<String, String>,
    query: &str,
) -> Vec<&'a api::Thread> {
    let q_trim = query.trim();
    let q_ascii = fold_vi_ascii(q_trim);

    let mut scored: Vec<(u8, i64, &'a api::Thread)> = Vec::new();
    for th in threads {
        if th.hidden && th.pin_protected {
            continue;
        }
        if q_ascii.is_empty() {
            let has_draft = drafts
                .get(&th.id)
                .is_some_and(|d| !d.trim().is_empty());
            let tier = if th.unread > 0 {
                0
            } else if has_draft {
                1
            } else if th.pinned {
                2
            } else {
                3
            };
            scored.push((tier, -th.last_ts, th));
        } else {
            let name_ascii = fold_vi_ascii(&th.name);
            let tier = if name_ascii.starts_with(&q_ascii) {
                0
            } else if name_ascii
                .split_whitespace()
                .any(|w| w.starts_with(&q_ascii))
            {
                1
            } else if name_ascii.contains(&q_ascii) {
                2
            } else {
                continue;
            };
            scored.push((tier, -th.last_ts, th));
        }
    }

    scored.sort_by_key(|(tier, neg_ts, _)| (*tier, *neg_ts));
    scored.into_iter().take(MAX_RESULTS).map(|(_, _, th)| th).collect()
}

pub struct QuickSwitcherModalView {
    store: Entity<AppStore>,
    input: Entity<InputState>,
    selected_idx: usize,
    was_open: bool,
    _subs: Vec<Subscription>,
}

impl QuickSwitcherModalView {
    pub fn new(store: Entity<AppStore>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let lang = store.read(cx).lang();
        let input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(t(
                lang,
                "Tìm nhanh người hoặc nhóm… (↑↓ chọn, Enter mở)",
                "Jump to a chat or group… (↑↓ move, Enter open)",
            ))
        });

        let mut subs = Vec::new();
        subs.push(cx.observe(&store, |this, store, cx| {
            let is_open = store.read(cx).quick_switcher_open;
            if is_open != this.was_open {
                this.was_open = is_open;
                if is_open {
                    this.selected_idx = 0;
                }
            }
            cx.notify();
        }));
        subs.push(cx.subscribe_in(
            &input,
            window,
            |this, _, ev: &InputEvent, _window, cx| match ev {
                InputEvent::Change => {
                    this.selected_idx = 0;
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => {
                    this.open_selected(cx);
                }
                _ => {}
            },
        ));

        Self {
            store,
            input,
            selected_idx: 0,
            was_open: false,
            _subs: subs,
        }
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        self.store.update(cx, |s, cx| {
            if s.quick_switcher_open {
                s.quick_switcher_open = false;
                cx.notify();
            }
        });
    }

    fn open_thread(&mut self, tid: String, cx: &mut Context<Self>) {
        self.store.update(cx, |s, cx| {
            s.quick_switcher_open = false;
            s.rail_tab = 0;
            cx.notify();
        });
        chat_actions::select_thread(self.store.clone(), tid, cx);
    }

    fn open_selected(&mut self, cx: &mut Context<Self>) {
        let query = self.input.read(cx).value().to_string();
        let tid_opt = {
            let s = self.store.read(cx);
            let list = filter_quick_switcher_threads(&s.threads, &s.drafts, &query);
            list.get(self.selected_idx)
                .or_else(|| list.first())
                .map(|th| th.id.clone())
        };
        if let Some(tid) = tid_opt {
            self.open_thread(tid, cx);
        }
    }

    fn move_selection(&mut self, delta: isize, cx: &mut Context<Self>) {
        let query = self.input.read(cx).value().to_string();
        let len = {
            let s = self.store.read(cx);
            filter_quick_switcher_threads(&s.threads, &s.drafts, &query).len()
        };
        if len == 0 {
            self.selected_idx = 0;
            return;
        }
        let cur = self.selected_idx.min(len - 1) as isize;
        let next = (cur + delta).clamp(0, len as isize - 1) as usize;
        if next != self.selected_idx {
            self.selected_idx = next;
            cx.notify();
        }
    }

    fn handle_capture_key(
        &mut self,
        ev: &KeyDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match ev.keystroke.key.as_str() {
            "escape" => {
                cx.stop_propagation();
                self.close(cx);
            }
            "down" => {
                cx.stop_propagation();
                self.move_selection(1, cx);
            }
            "up" => {
                cx.stop_propagation();
                self.move_selection(-1, cx);
            }
            "enter" => {
                cx.stop_propagation();
                self.open_selected(cx);
            }
            _ => {}
        }
    }

    pub fn focus_and_reset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.selected_idx = 0;
        let lang = self.store.read(cx).lang();
        self.input.update(cx, |inp, cx| {
            inp.set_value(String::new(), window, cx);
            inp.set_placeholder(
                t(
                    lang,
                    "Tìm nhanh người hoặc nhóm… (↑↓ chọn, Enter mở)",
                    "Jump to a chat or group… (↑↓ move, Enter open)",
                ),
                window,
                cx,
            );
            inp.focus(window, cx);
        });
        cx.notify();
    }
}

impl Render for QuickSwitcherModalView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (is_open, lang, pal, active_id, results, drafts_snap): (
            bool,
            _,
            _,
            Option<String>,
            Vec<api::Thread>,
            HashMap<String, String>,
        ) = {
            let query = self.input.read(cx).value().to_string();
            let s = self.store.read(cx);
            let list = filter_quick_switcher_threads(&s.threads, &s.drafts, &query)
                .into_iter()
                .cloned()
                .collect();
            (
                s.quick_switcher_open,
                s.lang(),
                palette(&s.shell_settings.theme),
                s.active.clone(),
                list,
                s.drafts.clone(),
            )
        };

        if !is_open {
            return div().into_any_element();
        }

        if !self.input.focus_handle(cx).is_focused(window) {
            self.input.update(cx, |inp, cx| inp.focus(window, cx));
        }

        let sel = if results.is_empty() {
            0
        } else {
            self.selected_idx.min(results.len() - 1)
        };

        let mut list_col = div()
            .id("qs-results")
            .w_full()
            .max_h(px(400.0))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(2.0))
            .px(px(8.0))
            .py(px(6.0));

        if results.is_empty() {
            list_col = list_col.child(
                div()
                    .w_full()
                    .py(px(28.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(13.0))
                    .text_color(pal.muted)
                    .child(t(
                        lang,
                        "Không tìm thấy hội thoại phù hợp",
                        "No matching conversations",
                    )),
            );
        } else {
            for (idx, th) in results.iter().enumerate() {
                let is_sel = idx == sel;
                let is_active = active_id.as_deref() == Some(th.id.as_str());
                let tid = th.id.clone();
                let time = fmt_rel_time(th.last_ts, lang);
                let has_draft = drafts_snap
                    .get(&th.id)
                    .is_some_and(|d| !d.trim().is_empty());

                let av: AnyElement = if th.group {
                    render_group_avatar(
                        &self.store,
                        &th.avatar,
                        &th.name,
                        &th.member_avatars,
                        th.member,
                        32.0,
                        pal.glass,
                        pal,
                        cx,
                    )
                } else {
                    render_avatar(&self.store, &th.avatar, &th.name, 32.0, false, pal, cx)
                };

                let mut row = div()
                    .id(SharedString::from(format!("qs-row-{idx}")))
                    .w_full()
                    .px(px(10.0))
                    .py(px(7.0))
                    .rounded(px(9.0))
                    .bg(if is_sel {
                        pal.accent_soft
                    } else {
                        gpui::transparent_black()
                    })
                    .border_1()
                    .border_color(if is_sel {
                        hexa(0x3f9bff, 0.40)
                    } else {
                        gpui::transparent_black()
                    })
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .cursor_pointer()
                    .hover(move |s| {
                        if is_sel {
                            s
                        } else {
                            s.bg(pal.hover_subtle)
                        }
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.open_thread(tid.clone(), cx);
                    }))
                    .child(av);

                let mut meta = div().flex_1().min_w_0().flex().flex_col().gap(px(1.0));
                let mut name_line = div()
                    .w_full()
                    .flex()
                    .items_center()
                    .gap(px(5.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(13.0))
                            .font_weight(if is_sel || is_active || th.unread > 0 {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::MEDIUM
                            })
                            .text_color(pal.text)
                            .truncate()
                            .child(th.name.clone()),
                    );
                if th.oa {
                    name_line = name_line.child(
                        div()
                            .px(px(4.0))
                            .py(px(1.0))
                            .rounded(px(4.0))
                            .bg(hexa(0xf59e0b, 0.16))
                            .text_size(px(9.5))
                            .font_weight(FontWeight::BOLD)
                            .text_color(pal.amber)
                            .flex_shrink_0()
                            .child("OA"),
                    );
                }
                if th.pinned {
                    name_line = name_line.child(icon(IconKind::Pin, 11.0, pal.accent_fg));
                }
                meta = meta.child(name_line);

                if has_draft {
                    let snippet = drafts_snap
                        .get(&th.id)
                        .map(|d| d.split_whitespace().collect::<Vec<_>>().join(" "))
                        .unwrap_or_default();
                    meta = meta.child(
                        div()
                            .w_full()
                            .flex()
                            .items_center()
                            .gap(px(4.0))
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .text_size(px(11.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(pal.danger)
                                    .child(t(lang, "[Bản nháp]", "[Draft]")),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_size(px(11.5))
                                    .text_color(pal.muted)
                                    .truncate()
                                    .child(snippet),
                            ),
                    );
                } else if !th.last.trim().is_empty() {
                    meta = meta.child(
                        div()
                            .w_full()
                            .text_size(px(11.5))
                            .text_color(pal.muted)
                            .truncate()
                            .child(th.last.clone()),
                    );
                }

                row = row.child(meta);

                if th.unread > 0 {
                    let bg = if th.muted { pal.surface3 } else { pal.badge };
                    let fg = if th.muted { pal.muted } else { hex(0xffffff) };
                    row = row.child(count_badge(th.unread.to_string(), bg, fg, !th.muted));
                } else if !time.is_empty() {
                    row = row.child(
                        div()
                            .flex_shrink_0()
                            .text_size(px(10.5))
                            .text_color(pal.faint)
                            .child(time),
                    );
                }

                list_col = list_col.child(row);
            }
        }

        let card = div()
            .id("qs-card")
            .w(px(500.0))
            .max_w(px(560.0))
            .rounded(px(14.0))
            .bg(pal.glass)
            .border_1()
            .border_color(pal.border_strong)
            .shadow_lg()
            .overflow_hidden()
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .capture_key_down(cx.listener(Self::handle_capture_key))
            .child(
                div()
                    .w_full()
                    .px(px(14.0))
                    .py(px(10.0))
                    .border_b_1()
                    .border_color(pal.border)
                    .flex()
                    .items_center()
                    .gap(px(9.0))
                    .child(icon(IconKind::Search, 16.0, pal.accent_fg))
                    .child(
                        div().flex_1().min_w_0().child(
                            Input::new(&self.input)
                                .appearance(false)
                                .bordered(false)
                                .w_full(),
                        ),
                    )
                    .child(
                        div()
                            .px(px(6.0))
                            .py(px(2.0))
                            .rounded(px(5.0))
                            .bg(pal.surface2)
                            .border_1()
                            .border_color(pal.border)
                            .text_size(px(10.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(pal.muted)
                            .child("ESC"),
                    ),
            )
            .child(list_col)
            .child(
                div()
                    .w_full()
                    .px(px(14.0))
                    .py(px(7.0))
                    .border_t_1()
                    .border_color(pal.border)
                    .flex()
                    .items_center()
                    .justify_between()
                    .text_size(px(11.0))
                    .text_color(pal.faint)
                    .child(t(
                        lang,
                        "↑↓ chọn · Enter mở · Esc đóng",
                        "↑↓ move · Enter open · Esc close",
                    ))
                    .child("Ctrl+K"),
            );

        div()
            .id("qs-backdrop")
            .absolute()
            .inset_0()
            .bg(hexa(0x000000, if pal.is_dark { 0.48 } else { 0.28 }))
            .flex()
            .items_start()
            .justify_center()
            .pt(px(88.0))
            .occlude()
            .on_scroll(|_, _, cx| cx.stop_propagation())
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    cx.stop_propagation();
                    this.close(cx);
                }),
            )
            .child(card)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_thread(id: &str, name: &str, last_ts: i64, unread: i64, pinned: bool, hidden: bool, pin_protected: bool) -> api::Thread {
        api::Thread {
            id: id.into(),
            name: name.into(),
            last_ts,
            unread,
            pinned,
            hidden,
            pin_protected,
            ..Default::default()
        }
    }

    #[test]
    fn quick_switcher_matches_vietnamese_diacritics_and_excludes_locked_hidden() {
        let threads = vec![
            mk_thread("1", "Nguyễn Chung", 100, 0, false, false, false),
            mk_thread("2", "Chung cư Mini", 200, 0, false, false, false),
            mk_thread("3", "Bí mật", 999, 5, true, true, true),
            mk_thread("4", "Anh Tuấn", 150, 2, false, false, false),
        ];
        let mut drafts = HashMap::new();
        drafts.insert("1".into(), "hello".into());

        // Tìm không dấu "chung": prefix "Chung cư Mini" trước "Nguyễn Chung"
        let hits = filter_quick_switcher_threads(&threads, &drafts, "chung");
        let ids: Vec<&str> = hits.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(ids, vec!["2", "1"]);

        // Tìm với NFD tổ hợp "tuan"
        let hits_nfd = filter_quick_switcher_threads(&threads, &drafts, "tuâ\u{0301}n");
        assert_eq!(hits_nfd.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), vec!["4"]);

        // Query rỗng: bỏ hội thoại ẩn có PIN, ưu tiên unread ("4") rồi draft ("1") rồi thường ("2")
        let empty = filter_quick_switcher_threads(&threads, &drafts, "");
        let empty_ids: Vec<&str> = empty.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(empty_ids, vec!["4", "1", "2"]);
    }
}
