//! Luồng đăng nhập mã QR qua cổng xác thực web (`id.zalo.me`).
//! Sau khi người dùng xác nhận trên điện thoại, cookie phiên được dùng để gọi
//! chat.zalo.me; gọi tiếp `getLoginInfo` (web type 30/ver 685) để lấy `zpw_enk`.

use crate::context::Context;
use crate::error::{Result, ZaloApiError};
use crate::qr::HttpClient;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::sync::{Mutex, OnceLock};

/// Cookie thu từ id.zalo.me, giữ thủ công để gửi tường minh sang chat.zalo.me
/// (reqwest jar scope host-only nên không tự bắc cầu).
pub(crate) fn jar() -> &'static Mutex<HashMap<String, String>> {
    static JAR: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    JAR.get_or_init(|| Mutex::new(HashMap::new()))
}

pub(crate) fn absorb_cookies(headers: &reqwest::header::HeaderMap) {
    let mut j = jar().lock().unwrap_or_else(|e| e.into_inner());
    for v in headers.get_all("set-cookie").iter().filter_map(|v| v.to_str().ok()) {
        let first = v.split(';').next().unwrap_or("");
        if let Some((k, val)) = first.split_once('=') {
            let k = k.trim();
            let val = val.trim();
            if k.is_empty() || val.is_empty() || val.eq_ignore_ascii_case("EXPIRED") {
                j.remove(k);
            } else {
                j.insert(k.to_string(), val.to_string());
            }
        }
    }
}

/// Trích chỉ TÊN cookie từ các header `set-cookie` (tuyệt đối không lộ giá trị bí mật).
fn extract_cookie_names(headers: &reqwest::header::HeaderMap) -> Vec<String> {
    headers
        .get_all("set-cookie")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .filter_map(|v| v.split('=').next().map(str::trim))
        .filter(|name| !name.is_empty())
        .map(str::to_string)
        .collect()
}

/// Cắt chuỗi an toàn theo biên ký tự UTF-8 (không bao giờ panic với tiếng Việt/emoji).
fn truncate_utf8(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

/// Client KHÔNG cookie-store: dùng cho getLoginInfo (official không gửi Cookie;
/// cookie lạ/khác session làm server trả 102).
pub fn plain_client(ua: &str) -> Result<HttpClient> {
    let mut b = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(20))
        .http1_only()
        .user_agent(ua.to_string());
    if let Some(px) = crate::qr::lab_proxy() {
        b = b.proxy(reqwest::Proxy::all(px).map_err(|e| ZaloApiError::Message(e.to_string()))?);
    }
    b.build().map_err(|e| ZaloApiError::Message(e.to_string()))
}

/// Client với cookie jar được nạp sẵn từ CDP export (domain chuẩn).
/// Tránh double Cookie header: dùng jar của reqwest thay vì header thủ công.
pub fn jarred_client(path: &str, ua: &str) -> Result<HttpClient> {
    use reqwest::cookie::Jar;
    use std::sync::Arc;
    let txt = std::fs::read_to_string(path)
        .map_err(|e| ZaloApiError::Message(format!("read cookies: {e}")))?;
    let arr: Vec<serde_json::Value> =
        serde_json::from_str(&txt).map_err(|e| ZaloApiError::Message(format!("cookies json: {e}")))?;
    let jar = Jar::default();
    for c in arr {
        let (Some(domain), Some(name), Some(value)) = (
            c.get("domain").and_then(|x| x.as_str()),
            c.get("name").and_then(|x| x.as_str()),
            c.get("value").and_then(|x| x.as_str()),
        ) else {
            continue;
        };
        if value.is_empty() || value.eq_ignore_ascii_case("EXPIRED") {
            continue;
        }
        let host = domain.trim_start_matches('.');
        let url = format!("https://{host}/")
            .parse()
            .map_err(|e| ZaloApiError::Message(format!("cookie url: {e}")))?;
        // Giữ Domain gốc (có dấu chấm) để cookie áp dụng cho subdomain (wpa.chat.zalo.me...).
        jar.add_cookie_str(&format!("{name}={value}; Domain={domain}"), &url);
    }
    eprintln!("[webqr] jarred_client ready");
    let mut b = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(20))
        .http1_only()
        .cookie_provider(Arc::new(jar))
        .user_agent(ua.to_string());
    if let Some(px) = std::env::var("ZALO_LAB_PROXY").ok().filter(|s| !s.is_empty()) {
        b = b.proxy(reqwest::Proxy::all(px).map_err(|e| ZaloApiError::Message(e.to_string()))?);
    }
    b.build().map_err(|e| ZaloApiError::Message(e.to_string()))
}

/// Nạp cookie thật (đã đăng nhập từ Chrome) vào jar thủ công. Dùng cho test/lab.
pub fn seed_cookies_from_json_file(path: &str) -> Result<usize> {
    let txt = std::fs::read_to_string(path)
        .map_err(|e| ZaloApiError::Message(format!("read cookies: {e}")))?;
    let arr: Vec<serde_json::Value> =
        serde_json::from_str(&txt).map_err(|e| ZaloApiError::Message(format!("cookies json: {e}")))?;
    let mut j = jar().lock().unwrap_or_else(|e| e.into_inner());
    let mut n = 0;
    for c in arr {
        if let (Some(k), Some(v)) = (
            c.get("name").and_then(|x| x.as_str()),
            c.get("value").and_then(|x| x.as_str()),
        ) {
            if !k.is_empty() && !v.is_empty() {
                j.insert(k.to_string(), v.to_string());
                n += 1;
            }
        }
    }
    Ok(n)
}

/// Nạp cookie từ chuỗi "a=b; c=d" (đã lưu sau login).
pub fn seed_cookie_string(header: &str) {
    let mut j = jar().lock().unwrap_or_else(|e| e.into_inner());
    for part in header.split(';') {
        let part = part.trim();
        if let Some((k, v)) = part.split_once('=') {
            if !k.is_empty() && !v.is_empty() && !v.eq_ignore_ascii_case("EXPIRED") {
                j.insert(k.to_string(), v.to_string());
            }
        }
    }
}

/// Xoá toàn bộ cookie trong jar tĩnh khi đăng xuất hoặc chuyển tài khoản.
pub fn clear_cookies() {
    let mut j = jar().lock().unwrap_or_else(|e| e.into_inner());
    j.clear();
}

pub fn cookie_header() -> String {
    let j = jar().lock().unwrap_or_else(|e| e.into_inner());
    j.iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join("; ")
}

pub const ACCOUNT_PAGE: &str = "https://id.zalo.me/account?continue=https%3A%2F%2Fchat.zalo.me%2F";
const CONTINUE: &str = "https://chat.zalo.me/";
const FORM: &str = "application/x-www-form-urlencoded";

/// Chuỗi User-Agent mặc định cho phiên xác thực QR.
pub const WEB_UA: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:133.0) Gecko/20100101 Firefox/133.0";

fn web_headers() -> Vec<(&'static str, &'static str)> {
    vec![
        ("accept", "*/*"),
        ("accept-language", "vi-VN,vi;q=0.9,en-US;q=0.6,en;q=0.5"),
        ("referer", "https://id.zalo.me/account?continue=https%3A%2F%2Fchat.zalo.me%2F"),
        ("origin", "https://id.zalo.me"),
    ]
}

async fn post_form(client: &HttpClient, url: &str, form: &[(&str, &str)]) -> Result<Value> {
    let body = form
        .iter()
        .map(|(k, v)| format!("{}={}", k, urlencode(v)))
        .collect::<Vec<_>>()
        .join("&");
    // waiting-scan/waiting-confirm là long-poll: server giữ request tới khi có trạng thái.
    let cookies = cookie_header();
    let mut req = client
        .post(url)
        .timeout(std::time::Duration::from_secs(35))
        .header("content-type", FORM)
        .body(body);
    if !cookies.is_empty() {
        req = req.header("cookie", cookies);
    }
    for (k, v) in web_headers() {
        req = req.header(k, v);
    }
    let resp = req.send().await?;
    let status = resp.status();
    absorb_cookies(resp.headers());
    let cookie_names = extract_cookie_names(resp.headers());
    if !cookie_names.is_empty() {
        eprintln!(
            "[webqr] set-cookie {} -> names={:?}",
            url.rsplit('/').next().unwrap_or(url),
            cookie_names
        );
    }
    let text = resp.text().await.unwrap_or_default();
    serde_json::from_str(&text).map_err(|_| {
        ZaloApiError::Message(format!("{url} -> {status}: non-json {}B", text.len()))
    })
}

/// Long-poll tolerant: timeout/kết nối rớt = "chưa có trạng thái" (None), không phải lỗi.
async fn poll_form(client: &HttpClient, url: &str, form: &[(&str, &str)]) -> Option<Value> {
    match post_form(client, url, form).await {
        Ok(v) => {
            let t = v.to_string();
            eprintln!(
                "[webqr] {} -> {}",
                url.rsplit('/').next().unwrap_or(url),
                truncate_utf8(&t, 160)
            );
            Some(v)
        }
        Err(e) => {
            eprintln!("[webqr] poll {url} -> {e}");
            None
        }
    }
}

fn urlencode(s: &str) -> String {
    let mut o = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            o.push(b as char);
        } else {
            o.push_str(&format!("%{b:02X}"));
        }
    }
    o
}

/// GET trang account rồi bóc version `main-<ver>.js`.
pub async fn load_version(client: &HttpClient) -> Result<String> {
    let resp = client
        .get(ACCOUNT_PAGE)
        .header("accept", "text/html,application/xhtml+xml")
        .header("referer", "https://chat.zalo.me/")
        .send()
        .await?;
    absorb_cookies(resp.headers());
    let html = resp.text().await.unwrap_or_default();
    let needle = "stc-zlogin.zdn.vn/main-";
    let mut from = 0;
    while let Some(pos) = html[from..].find(needle) {
        let start = from + pos + needle.len();
        let rest = &html[start..];
        let mut digits: String = rest.chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
        let after = &rest[digits.len()..];
        if digits.ends_with('.') {
            digits.pop();
        }
        if !digits.is_empty() && after.starts_with("js") {
            return Ok(digits);
        }
        from = start;
    }
    Err(ZaloApiError::Message("login page: main-*.js version not found".into()))
}

#[derive(Debug, Clone)]
pub struct WebQr {
    pub version: String,
    pub code: String,
    /// base64 PNG (không prefix data:)
    pub image_b64: String,
}

/// Khởi tạo phiên QR: `logininfo` → `verify-client` → `generate`.
pub async fn request_qr(client: &HttpClient) -> Result<WebQr> {
    let version = load_version(client).await?;
    let _ = post_form(
        client,
        "https://id.zalo.me/account/logininfo",
        &[("continue", CONTINUE), ("v", &version)],
    )
    .await?;
    let _ = post_form(
        client,
        "https://id.zalo.me/account/verify-client",
        &[("type", "device"), ("continue", CONTINUE), ("v", &version)],
    )
    .await?;
    let gen = post_form(
        client,
        "https://id.zalo.me/account/authen/qr/generate",
        &[("continue", CONTINUE), ("v", &version)],
    )
    .await?;
    let data = gen
        .get("data")
        .ok_or_else(|| ZaloApiError::Message(format!("qr generate: {gen}")))?;
    let code = data
        .get("code")
        .and_then(|c| c.as_str())
        .ok_or_else(|| ZaloApiError::Message("qr generate: no code".into()))?
        .to_string();
    let image = data
        .get("image")
        .and_then(|i| i.as_str())
        .ok_or_else(|| ZaloApiError::Message("qr generate: no image".into()))?;
    let image_b64 = image
        .strip_prefix("data:image/png;base64,")
        .unwrap_or(image)
        .to_string();
    Ok(WebQr { version, code, image_b64 })
}

#[derive(Debug, Clone)]
pub enum WebQrStatus {
    Waiting,
    Scanned { avatar: String, name: String },
    Confirmed,
    Declined,
    Expired,
}

/// POST waiting-scan: `error_code == 8` nghĩa là chưa có gì, cứ hỏi tiếp.
pub async fn poll_scan(client: &HttpClient, qr: &WebQr) -> Result<WebQrStatus> {
    let Some(v) = poll_form(
        client,
        "https://id.zalo.me/account/authen/qr/waiting-scan",
        &[("code", &qr.code), ("continue", CONTINUE), ("v", &qr.version)],
    )
    .await
    else {
        return Ok(WebQrStatus::Waiting);
    };
    let ec = v.get("error_code").and_then(|c| c.as_i64()).unwrap_or(-1);
    if ec == 8 {
        return Ok(WebQrStatus::Waiting);
    }
    if ec != 0 {
        let msg = v.get("error_message").and_then(|m| m.as_str()).unwrap_or("");
        let low = msg.to_lowercase();
        if low.contains("expir") || low.contains("hết hạn") {
            return Ok(WebQrStatus::Expired);
        }
        return Ok(WebQrStatus::Waiting);
    }
    let data = v.get("data").cloned().unwrap_or(Value::Null);
    Ok(WebQrStatus::Scanned {
        avatar: data.get("avatar").and_then(|a| a.as_str()).unwrap_or("").to_string(),
        name: data.get("display_name").and_then(|n| n.as_str()).unwrap_or("").to_string(),
    })
}

/// POST waiting-confirm: 0 = xong, -13 = người dùng từ chối.
pub async fn poll_confirm(client: &HttpClient, qr: &WebQr) -> Result<WebQrStatus> {
    let Some(v) = poll_form(
        client,
        "https://id.zalo.me/account/authen/qr/waiting-confirm",
        &[
            ("code", &qr.code),
            ("gToken", ""),
            ("gAction", "CONFIRM_QR"),
            ("continue", CONTINUE),
            ("v", &qr.version),
        ],
    )
    .await
    else {
        return Ok(WebQrStatus::Waiting);
    };
    match v.get("error_code").and_then(|c| c.as_i64()).unwrap_or(-1) {
        0 => Ok(WebQrStatus::Confirmed),
        8 => Ok(WebQrStatus::Waiting),
        -13 => Ok(WebQrStatus::Declined),
        _ => Ok(WebQrStatus::Waiting),
    }
}

/// checksession + jr/userinfo để xác nhận cookie có hiệu lực.
pub async fn fetch_user(client: &HttpClient) -> Result<(String, String)> {
    let cookies = cookie_header();
    let names: Vec<String> = jar()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .keys()
        .cloned()
        .collect();
    eprintln!("[webqr] manual cookies: {} names={names:?}", cookies.len());
    let probe = client
        .get("https://chat.zalo.me/")
        .header("cookie", &cookies)
        .send()
        .await;
    if let Ok(r) = probe {
        eprintln!("[webqr] chat probe status={} final={}", r.status(), r.url());
    }
    let cs = client
        .get("https://id.zalo.me/account/checksession?continue=https%3A%2F%2Fchat.zalo.me%2Findex.html")
        .header("accept", "text/html,application/xhtml+xml")
        .header("referer", ACCOUNT_PAGE)
        .send()
        .await?;
    absorb_cookies(cs.headers());
    eprintln!("[webqr] checksession status={} final={}", cs.status(), cs.url());
    let cookie_names: Vec<String> = client
        .get("https://chat.zalo.me/")
        .header("accept", "text/html")
        .send()
        .await
        .map(|r| extract_cookie_names(r.headers()))
        .unwrap_or_default();
    eprintln!("[webqr] chat set-cookie names={cookie_names:?}");
    let resp = client
        .get("https://jr.chat.zalo.me/jr/userinfo")
        .header("accept", "*/*")
        .header("referer", CONTINUE)
        .send()
        .await?;
    let st = resp.status();
    absorb_cookies(resp.headers());
    let body = resp.text().await.unwrap_or_default();
    eprintln!("[webqr] userinfo {st} {}B {}", body.len(), truncate_utf8(&body, 200));
    let v: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
    let info = &v["data"]["info"];
    Ok((
        info.get("name").and_then(|n| n.as_str()).unwrap_or("").to_string(),
        info.get("avatar").and_then(|a| a.as_str()).unwrap_or("").to_string(),
    ))
}

/// getLoginInfo bằng cookie web (type 30/ver 685) → (uid, zpw_enk).
pub async fn get_login_info(_client: &HttpClient, ctx: &Context) -> Result<(String, String)> {
    use crate::crypto::aes_cbc_decrypt_request_key;
    use crate::login::{encrypt_params, login_data_payload};
    use crate::utils::make_url;

    let _ua = ctx.user_agent.clone().unwrap_or_else(|| WEB_UA.to_string());
    let client = plain_client(&_ua)?;
    let payload = login_data_payload(ctx);
    let enc = encrypt_params(ctx, &payload, "getlogininfo", true)?;
    let key = enc
        .enk
        .clone()
        .ok_or_else(|| ZaloApiError::MissingParam("enk".into()))?;
    // Web getLoginInfo: no zpw_ver/zpw_type (official has exactly
    // zcid/zcid_ext/enc_ver/params/type/client_version/signkey/nretry).
    let mut qp = enc.params.clone();
    qp.insert("nretry".to_string(), "0".to_string());
    let url = make_url(ctx, "https://wpa.chat.zalo.me/api/login/getLoginInfo", &qp, false)?;
    let _ = cookie_header();
    let v: Value = client
        .get(&url)
        .header("origin", "https://chat.zalo.me")
        .header("referer", "https://chat.zalo.me/")
        .header("user-agent", ctx.user_agent.clone().unwrap_or_else(|| WEB_UA.into()))
        .send()
        .await?
        .json()
        .await
        .map_err(|e| ZaloApiError::Message(format!("getLoginInfo: {e}")))?;
    let data = v
        .get("data")
        .and_then(|d| d.as_str())
        .ok_or_else(|| ZaloApiError::Message(format!("getLoginInfo: {v}")))?;
    let inner: Value = serde_json::from_slice(&aes_cbc_decrypt_request_key(&key, data)?)?;
    if inner.get("error_code").and_then(|c| c.as_i64()) != Some(0) {
        return Err(ZaloApiError::Message(format!("getLoginInfo inner: {inner}")));
    }
    let info = &inner["data"];
    let uid = info.get("uid").and_then(|u| u.as_str()).unwrap_or("");
    let enk = info.get("zpw_enk").and_then(|s| s.as_str()).unwrap_or("");
    if uid.is_empty() || enk.is_empty() {
        return Err(ZaloApiError::Message("getLoginInfo: thiếu uid/zpw_enk".into()));
    }
    Ok((uid.to_string(), enk.to_string()))
}

fn no_redirect_client(ua: &str) -> Result<HttpClient> {
    let mut b = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(20))
        .http1_only()
        .redirect(reqwest::redirect::Policy::none())
        .user_agent(ua.to_string());
    if let Some(px) = crate::qr::lab_proxy() {
        b = b.proxy(reqwest::Proxy::all(px).map_err(|e| ZaloApiError::Message(e.to_string()))?);
    }
    b.build().map_err(|e| ZaloApiError::Message(e.to_string()))
}

async fn get_follow_cookies(client: &HttpClient, start_url: &str, referer: &str) -> Result<()> {
    let mut current = url::Url::parse(start_url)
        .map_err(|e| ZaloApiError::Message(format!("invalid url {start_url}: {e}")))?;
    for _ in 0..8 {
        let cookies = cookie_header();
        let mut req = client
            .get(current.as_str())
            .header(
                "accept",
                "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8",
            )
            .header("referer", referer);
        if !cookies.is_empty() {
            req = req.header("cookie", cookies);
        }
        let resp = req.send().await?;
        let status = resp.status();
        absorb_cookies(resp.headers());
        if status.is_redirection() {
            if let Some(loc) = resp.headers().get("location").and_then(|v| v.to_str().ok()) {
                match current.join(loc) {
                    Ok(next) => {
                        current = next;
                        continue;
                    }
                    Err(_) => break,
                }
            }
        }
        break;
    }
    Ok(())
}

async fn fetch_login_info_with_ctx(
    ctx: &mut Context,
    ua: &str,
    computer_name: &str,
    with_web_origin: bool,
) -> Result<crate::qr::LoggedSession> {
    use crate::crypto::aes_cbc_decrypt_request_key;
    use crate::login::{encrypt_params, server_signkey_for};
    use crate::utils::make_url;

    let client = plain_client(ua)?;
    let cookies = cookie_header();
    let imei = ctx.imei.clone().unwrap_or_default();

    let mut srv_p = BTreeMap::new();
    srv_p.insert("imei".into(), imei.clone());
    srv_p.insert("type".into(), ctx.api_type.to_string());
    srv_p.insert("client_version".into(), ctx.api_version.to_string());
    srv_p.insert("computer_name".into(), computer_name.to_string());
    srv_p.insert("signkey".into(), server_signkey_for(ctx, computer_name));
    if let Ok(srv_url) = make_url(ctx, crate::qr::GET_SERVER_INFO_URL, &srv_p, false) {
        let mut req = client.get(&srv_url);
        if !cookies.is_empty() {
            req = req.header("cookie", &cookies);
        }
        if with_web_origin {
            req = req
                .header("origin", "https://chat.zalo.me")
                .header("referer", "https://chat.zalo.me/");
        }
        if let Ok(r) = req.send().await {
            absorb_cookies(r.headers());
        }
    }

    let cookies = cookie_header();
    let ts_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    let payload = serde_json::json!({
        "computer_name": computer_name,
        "imei": imei,
        "language": ctx.language,
        "ts": ts_ms,
    });
    ctx.first_launch_ms = Some(ts_ms);
    let enc = encrypt_params(ctx, &payload, "getlogininfo", true)?;
    let encrypt_key = enc
        .enk
        .clone()
        .ok_or_else(|| ZaloApiError::MissingParam("enk".into()))?;
    let mut qp = enc.params.clone();
    qp.insert("nretry".to_string(), "0".to_string());
    let url = make_url(ctx, crate::qr::GET_LOGIN_INFO_URL, &qp, false)?;

    let mut req = client.get(&url);
    if !cookies.is_empty() {
        req = req.header("cookie", &cookies);
    }
    if with_web_origin {
        req = req
            .header("origin", "https://chat.zalo.me")
            .header("referer", "https://chat.zalo.me/");
    }
    let http = req.send().await?;
    absorb_cookies(http.headers());
    let resp: Value = http
        .json()
        .await
        .map_err(|e| ZaloApiError::Message(format!("getLoginInfo http: {e}")))?;
    if resp.get("error_code").and_then(|c| c.as_i64()) != Some(0) {
        return Err(ZaloApiError::Message(format!("getLoginInfo rejected: {resp}")));
    }
    let data_b64 = resp
        .get("data")
        .and_then(|d| d.as_str())
        .ok_or_else(|| ZaloApiError::Message("getLoginInfo: missing data".into()))?;
    let inner: Value =
        serde_json::from_slice(&aes_cbc_decrypt_request_key(&encrypt_key, data_b64)?)?;
    if inner.get("error_code").and_then(|c| c.as_i64()) != Some(0) {
        return Err(ZaloApiError::Message(format!("getLoginInfo inner: {inner}")));
    }
    let info = inner["data"].clone();
    let uid = info
        .get("uid")
        .and_then(|u| u.as_str())
        .unwrap_or("")
        .to_string();
    let secret_key = info
        .get("zpw_enk")
        .and_then(|s| s.as_str())
        .unwrap_or("")
        .to_string();
    if uid.is_empty() || secret_key.is_empty() {
        return Err(ZaloApiError::Message(
            "getLoginInfo: missing uid/zpw_enk".into(),
        ));
    }
    ctx.uid = Some(uid.clone());
    ctx.secret_key = Some(secret_key.clone());
    let zpw_ws = info
        .get("zpw_ws")
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|s| s.as_str().map(|x| x.to_string()))
                .collect()
        })
        .unwrap_or_default();
    Ok(crate::qr::LoggedSession {
        uid,
        secret_key,
        imei,
        zpw_ws,
        service_map: info
            .get("zpw_service_map_v3")
            .cloned()
            .unwrap_or(Value::Null),
        raw_login_info: info,
    })
}

/// Hoàn tất đăng nhập sau khi người dùng xác nhận Web QR (`id.zalo.me`):
/// `checksession` (theo redirect giữ đủ cookie) → `chat.zalo.me` → `getLoginInfo`.
pub async fn complete_login(ctx: &mut Context) -> Result<crate::qr::LoggedSession> {
    let nr = no_redirect_client(WEB_UA)?;
    get_follow_cookies(
        &nr,
        "https://id.zalo.me/account/checksession?continue=https%3A%2F%2Fchat.zalo.me%2Findex.html",
        ACCOUNT_PAGE,
    )
    .await?;
    let _ = get_follow_cookies(&nr, CONTINUE, ACCOUNT_PAGE).await;

    // 1) Ưu tiên PC context (type=23, ver=690) để đồng bộ tối đa với WS/Sync-v2.
    let mut pc_ctx = crate::context::create_pc_context(None);
    pc_ctx.imei = Some(crate::utils::new_imei(crate::context::PC_USER_AGENT));
    match fetch_login_info_with_ctx(
        &mut pc_ctx,
        crate::context::PC_USER_AGENT,
        crate::context::COMPUTER_NAME,
        true,
    )
    .await
    {
        Ok(sess) => {
            *ctx = pc_ctx;
            return Ok(sess);
        }
        Err(e) => {
            eprintln!("[webqr] getLoginInfo (pc) fallback sang web: {e}");
        }
    }

    // 2) Fallback sang Web context (type=30, ver=685).
    let mut web_ctx = crate::context::create_context(None, None);
    web_ctx.imei = Some(crate::utils::new_imei(WEB_UA));
    web_ctx.user_agent = Some(WEB_UA.to_string());
    let sess = fetch_login_info_with_ctx(
        &mut web_ctx,
        WEB_UA,
        crate::context::COMPUTER_NAME,
        true,
    )
    .await?;
    *ctx = web_ctx;
    Ok(sess)
}

#[allow(dead_code)]
fn _unused(_: BTreeMap<String, String>) {}

#[cfg(test)]
mod tests {
    use super::*;
    use reqwest::header::{HeaderMap, HeaderValue, SET_COOKIE};

    #[test]
    fn extract_cookie_names_redacts_secret_values() {
        let mut headers = HeaderMap::new();
        headers.append(
            SET_COOKIE,
            HeaderValue::from_static("zpw_sek=TOP_SECRET_SESSION_VALUE; Path=/; HttpOnly; Secure"),
        );
        headers.append(
            SET_COOKIE,
            HeaderValue::from_static("  zpsid = ANOTHER_SECRET_123 ; Domain=.zalo.me"),
        );
        headers.append(SET_COOKIE, HeaderValue::from_static("=empty_name"));

        let names = extract_cookie_names(&headers);
        assert_eq!(names, vec!["zpw_sek".to_string(), "zpsid".to_string()]);
        let serialized = format!("{names:?}");
        assert!(!serialized.contains("TOP_SECRET_SESSION_VALUE"));
        assert!(!serialized.contains("ANOTHER_SECRET_123"));
    }

    #[test]
    fn truncate_utf8_respects_vietnamese_char_boundaries() {
        let s = "Nguyễn Văn Thành — Đồng bộ tin nhắn tiếng Việt 🚀";
        for max_bytes in 0..=s.len() + 5 {
            let cut = truncate_utf8(s, max_bytes);
            assert!(cut.len() <= max_bytes);
            assert!(s.starts_with(cut));
            if max_bytes < s.len() {
                // Next character must push past max_bytes (maximal valid prefix).
                let next_ch = s[cut.len()..].chars().next().unwrap();
                assert!(cut.len() + next_ch.len_utf8() > max_bytes);
            } else {
                assert_eq!(cut, s);
            }
        }
        // Cutting inside a 3-byte Vietnamese character ('ễ' starts at byte 4, len 3)
        let vi = "Nguyễn";
        assert_eq!(truncate_utf8(vi, 5), "Nguy");
        assert_eq!(truncate_utf8(vi, 6), "Nguy");
        assert_eq!(truncate_utf8(vi, 7), "Nguyễ");
    }
}
