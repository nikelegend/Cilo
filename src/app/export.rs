//! Xuất lịch sử trò chuyện ra định dạng `.html` (đẹp, hỗ trợ in/lưu trữ) hoặc `.txt` thuần.

use time::{Date, OffsetDateTime, PrimitiveDateTime, Time, UtcOffset};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportMessage {
    pub mine: bool,
    pub sender: String,
    pub text: String,
    pub ts: i64,
    pub kind: String,
}

pub fn escape_html(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

pub fn sanitize_export_filename(name: &str) -> String {
    let cleaned: String = name
        .trim()
        .chars()
        .map(|c| {
            if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches([' ', '.', '_']);
    if trimmed.is_empty() {
        "cilo-chat".to_string()
    } else {
        trimmed.chars().take(64).collect()
    }
}

fn format_ts_local(ts_ms: i64) -> String {
    let secs = ts_ms / 1000;
    let Ok(utc) = OffsetDateTime::from_unix_timestamp(secs) else {
        return ts_ms.to_string();
    };
    let local_offset = OffsetDateTime::now_local()
        .map(|d| d.offset())
        .unwrap_or(UtcOffset::UTC);
    let dt = utc.to_offset(local_offset);
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        dt.year(),
        dt.month() as u8,
        dt.day(),
        dt.hour(),
        dt.minute(),
        dt.second()
    )
}

fn parse_single_ymd(raw: &str) -> Result<Option<Date>, String> {
    let s = raw.trim();
    if s.is_empty() {
        return Ok(None);
    }
    let mut parts = s.split('-');
    let (Some(ys), Some(ms), Some(ds), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(format!("Định dạng ngày không hợp lệ: '{s}' (dùng YYYY-MM-DD)"));
    };
    let y: i32 = ys
        .parse()
        .map_err(|_| format!("Năm không hợp lệ: '{ys}'"))?;
    let m: u8 = ms
        .parse()
        .map_err(|_| format!("Tháng không hợp lệ: '{ms}'"))?;
    let d: u8 = ds
        .parse()
        .map_err(|_| format!("Ngày không hợp lệ: '{ds}'"))?;
    let month = time::Month::try_from(m)
        .map_err(|_| format!("Tháng ngoài phạm vi 1..12: {m}"))?;
    let date = Date::from_calendar_date(y, month, d)
        .map_err(|_| format!("Ngày không tồn tại: {s}"))?;
    Ok(Some(date))
}

/// Chuyển cặp ngày `YYYY-MM-DD` sang `(from_ts_ms, to_ts_ms)` theo múi giờ địa phương.
pub fn parse_ymd_bounds(from_ymd: &str, to_ymd: &str) -> Result<(Option<i64>, Option<i64>), String> {
    let offset = OffsetDateTime::now_local()
        .map(|d| d.offset())
        .unwrap_or(UtcOffset::UTC);
    let from_ts = parse_single_ymd(from_ymd)?.map(|d| {
        let dt = PrimitiveDateTime::new(d, Time::MIDNIGHT).assume_offset(offset);
        dt.unix_timestamp() * 1000
    });
    let to_ts = parse_single_ymd(to_ymd)?.map(|d| {
        let end = Time::from_hms_milli(23, 59, 59, 999).unwrap_or(Time::MIDNIGHT);
        let dt = PrimitiveDateTime::new(d, end).assume_offset(offset);
        dt.unix_timestamp() * 1000 + 999
    });
    if let (Some(a), Some(b)) = (from_ts, to_ts) {
        if a > b {
            return Err("Ngày bắt đầu không được lớn hơn ngày kết thúc".into());
        }
    }
    Ok((from_ts, to_ts))
}

fn display_body(m: &ExportMessage) -> String {
    let t = m.text.trim();
    if !t.is_empty() {
        return t.to_string();
    }
    match m.kind.as_str() {
        "chat.photo" => "[Ảnh]".into(),
        "chat.video.msg" => "[Video]".into(),
        "chat.sticker" => "[Sticker]".into(),
        "chat.voice" => "[Tin nhắn thoại]".into(),
        "share.file" => "[Tệp đính kèm]".into(),
        "chat.gif" => "[GIF]".into(),
        "chat.undo" | "recall" => "[Tin nhắn đã thu hồi]".into(),
        _ => "[Nội dung]".into(),
    }
}

pub fn format_chat_txt(title: &str, msgs: &[ExportMessage]) -> String {
    let mut out = String::new();
    out.push_str(&format!("=== Lịch sử trò chuyện: {title} ===\n"));
    out.push_str(&format!("Tổng số tin nhắn: {}\n", msgs.len()));
    out.push_str("Xuất từ Cilo (Pure Rust + GPUI)\n\n");
    for m in msgs {
        let who = if m.mine {
            "Tôi"
        } else if !m.sender.trim().is_empty() {
            m.sender.trim()
        } else {
            title
        };
        let ts = format_ts_local(m.ts);
        let body = display_body(m);
        out.push_str(&format!("[{ts}] {who}: {body}\n"));
    }
    out
}

pub fn format_chat_html(title: &str, is_group: bool, msgs: &[ExportMessage]) -> String {
    let esc_title = escape_html(title);
    let badge = if is_group { "Nhóm" } else { "Trò chuyện 1-1" };
    let mut out = String::with_capacity(msgs.len() * 240 + 2048);
    out.push_str(
        r#"<!DOCTYPE html>
<html lang="vi">
<head>
<meta charset="utf-8"/>
<meta name="viewport" content="width=device-width,initial-scale=1"/>
<title>"#,
    );
    out.push_str(&esc_title);
    out.push_str(
        r#" — Lịch sử chat Cilo</title>
<style>
  :root { color-scheme: light dark; }
  body { font-family: system-ui, -apple-system, "Segoe UI", sans-serif; margin: 0; padding: 24px; background: #f2f4f8; color: #1a202c; }
  .wrap { max-width: 820px; margin: 0 auto; background: #fff; border-radius: 14px; padding: 24px; box-shadow: 0 4px 24px rgba(15,23,42,.08); }
  .hdr { border-bottom: 1px solid #e2e8f0; padding-bottom: 14px; margin-bottom: 18px; }
  .hdr h1 { margin: 0 0 6px; font-size: 20px; }
  .meta { font-size: 13px; color: #64748b; }
  .list { display: flex; flex-direction: column; gap: 10px; }
  .row { display: flex; flex-direction: column; max-width: 78%; }
  .row.me { align-self: flex-end; align-items: flex-end; }
  .row.them { align-self: flex-start; align-items: flex-start; }
  .who { font-size: 12px; color: #64748b; margin: 0 6px 3px; }
  .bubble { padding: 9px 13px; border-radius: 14px; line-height: 1.45; white-space: pre-wrap; word-break: break-word; font-size: 14px; }
  .row.me .bubble { background: #dbeafe; color: #0f172a; border-bottom-right-radius: 4px; }
  .row.them .bubble { background: #f1f5f9; color: #0f172a; border-bottom-left-radius: 4px; }
  @media print { body { background: #fff; padding: 0; } .wrap { box-shadow: none; max-width: 100%; } }
  @media (prefers-color-scheme: dark) {
    body { background: #0b1120; color: #e2e8f0; }
    .wrap { background: #111827; box-shadow: none; border: 1px solid #1f2937; }
    .hdr { border-color: #1f2937; }
    .meta, .who { color: #94a3b8; }
    .row.me .bubble { background: #1d4ed8; color: #f8fafc; }
    .row.them .bubble { background: #1e293b; color: #e2e8f0; }
  }
</style>
</head>
<body>
<div class="wrap">
  <div class="hdr">
    <h1>"#,
    );
    out.push_str(&esc_title);
    out.push_str(&format!(
        r#"</h1>
    <div class="meta">{badge} · {} tin nhắn · Xuất từ Cilo</div>
  </div>
  <div class="list">
"#,
        msgs.len()
    ));

    for m in msgs {
        let cls = if m.mine { "me" } else { "them" };
        let who = if m.mine {
            "Tôi"
        } else if !m.sender.trim().is_empty() {
            m.sender.trim()
        } else {
            title
        };
        let ts = format_ts_local(m.ts);
        let body = escape_html(&display_body(m));
        out.push_str(&format!(
            "    <div class=\"row {cls}\"><div class=\"who\">{} · {}</div><div class=\"bubble\">{}</div></div>\n",
            escape_html(who),
            escape_html(&ts),
            body
        ));
    }
    out.push_str("  </div>\n</div>\n</body>\n</html>\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_html_escapes_xss_and_formats_txt() {
        let msgs = vec![
            ExportMessage {
                mine: false,
                sender: "An <script>".into(),
                text: "Hello & <b>world</b>".into(),
                ts: 1_700_000_000_000,
                kind: "webchat".into(),
            },
            ExportMessage {
                mine: true,
                sender: String::new(),
                text: String::new(),
                ts: 1_700_000_060_000,
                kind: "chat.photo".into(),
            },
        ];
        let html = format_chat_html("Nhóm <Test>", true, &msgs);
        assert!(html.contains("Nhóm &lt;Test&gt;"));
        assert!(html.contains("An &lt;script&gt;"));
        assert!(html.contains("Hello &amp; &lt;b&gt;world&lt;/b&gt;"));
        assert!(!html.contains("<script>"));
        assert!(html.contains("[Ảnh]"));

        let txt = format_chat_txt("Nhóm Test", &msgs);
        assert!(txt.contains("Tổng số tin nhắn: 2"));
        assert!(txt.contains("Tôi: [Ảnh]"));
    }

    #[test]
    fn parse_ymd_bounds_validates_dates() {
        let (a, b) = parse_ymd_bounds("2026-01-01", "2026-01-31").expect("valid");
        assert!(a.unwrap() < b.unwrap());
        assert_eq!(parse_ymd_bounds("", "").unwrap(), (None, None));
        assert!(parse_ymd_bounds("2026-02-01", "2026-01-01").is_err());
        assert!(parse_ymd_bounds("2026-13-01", "").is_err());
        assert_eq!(sanitize_export_filename("Team A/B: 2026*"), "Team A_B_ 2026");
    }
}
