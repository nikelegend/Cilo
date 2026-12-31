//! Quản lý danh sách nhiều tài khoản Zalo đăng nhập song song (`<data_dir>/accounts.json`).
//!
//! Mỗi tài khoản có thư mục cô lập riêng `<data_dir>/accounts/<uid>/`:
//! - `session.json` (siêu dữ liệu + secret đã mã hoá AES-256-GCM bằng `master_key_v1`, AAD = `uid`)
//! - `zalo-lite.db` (SQLCipher riêng với khoá `HKDF("db-v1:<uid>")`)
//! - `files/`, `thumbs/`, logs...

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

const ACCOUNTS_FILE: &str = "accounts.json";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountMeta {
    pub uid: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub avatar: String,
    #[serde(default)]
    pub added_at: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountsIndex {
    #[serde(default)]
    pub active_uid: String,
    #[serde(default)]
    pub accounts: Vec<AccountMeta>,
}

pub fn accounts_index_path(data_dir: &Path) -> PathBuf {
    data_dir.join(ACCOUNTS_FILE)
}

pub fn account_session_path(data_dir: &Path, uid: &str) -> Option<PathBuf> {
    crate::db::account_dir(data_dir, uid).map(|d| d.join("session.json"))
}

pub fn load_accounts_index(data_dir: &Path) -> AccountsIndex {
    let path = accounts_index_path(data_dir);
    let Ok(raw) = std::fs::read(&path) else {
        return AccountsIndex::default();
    };
    serde_json::from_slice::<AccountsIndex>(&raw).unwrap_or_default()
}

pub fn save_accounts_index(data_dir: &Path, idx: &AccountsIndex) -> Result<(), String> {
    use std::io::Write as _;

    std::fs::create_dir_all(data_dir).map_err(|e| format!("tạo thư mục dữ liệu: {e}"))?;
    let path = accounts_index_path(data_dir);
    let tmp = data_dir.join(format!("{ACCOUNTS_FILE}.tmp"));
    let raw = serde_json::to_vec_pretty(idx).map_err(|e| e.to_string())?;
    let mut opts = std::fs::OpenOptions::new();
    opts.create(true).write(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        opts.mode(0o600);
    }
    let mut f = opts
        .open(&tmp)
        .map_err(|e| format!("mở {}: {e}", tmp.display()))?;
    f.write_all(&raw)
        .and_then(|()| f.sync_all())
        .map_err(|e| format!("ghi {}: {e}", tmp.display()))?;
    drop(f);
    std::fs::rename(&tmp, &path).map_err(|e| format!("đổi tên {}: {e}", path.display()))?;
    Ok(())
}

/// Di chuyển an toàn `session.json` cũ ở thư mục gốc sang `accounts/<uid>/session.json`
/// và đăng ký vào `accounts.json` (idempotent, chạy một lần khi khởi động).
pub fn migrate_legacy_session(data_dir: &Path) -> AccountsIndex {
    let mut idx = load_accounts_index(data_dir);
    let legacy_path = data_dir.join("session.json");
    let mut changed = false;

    if let Some(uid) = crate::session::peek_session_uid(data_dir) {
        if let Some(acct_sess) = account_session_path(data_dir, &uid) {
            if !acct_sess.exists() && legacy_path.is_file() {
                if let Some(parent) = acct_sess.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                let _ = std::fs::copy(&legacy_path, &acct_sess);
            }
        }
        if !idx.accounts.iter().any(|a| a.uid == uid) {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0);
            idx.accounts.push(AccountMeta {
                uid: uid.clone(),
                name: String::new(),
                avatar: String::new(),
                added_at: now,
            });
            changed = true;
        }
        if idx.active_uid.trim().is_empty() {
            idx.active_uid = uid;
            changed = true;
        }
    }

    // Lọc bỏ mục nào không còn file session tồn tại (dọn rác sau xoá thủ công).
    let before_len = idx.accounts.len();
    idx.accounts.retain(|a| {
        account_session_path(data_dir, &a.uid)
            .map(|p| p.is_file())
            .unwrap_or(false)
            || (legacy_path.is_file()
                && crate::session::peek_session_uid(data_dir).as_deref() == Some(a.uid.as_str()))
    });
    if idx.accounts.len() != before_len {
        changed = true;
    }
    if !idx.active_uid.is_empty() && !idx.accounts.iter().any(|a| a.uid == idx.active_uid) {
        idx.active_uid = idx
            .accounts
            .first()
            .map(|a| a.uid.clone())
            .unwrap_or_default();
        changed = true;
    }
    if changed {
        let _ = save_accounts_index(data_dir, &idx);
    }
    idx
}

pub fn upsert_account(
    data_dir: &Path,
    uid: &str,
    name: &str,
    avatar: &str,
    make_active: bool,
) -> Result<AccountsIndex, String> {
    let uid = uid.trim();
    if uid.is_empty() {
        return Err("uid rỗng".into());
    }
    let mut idx = load_accounts_index(data_dir);
    if let Some(existing) = idx.accounts.iter_mut().find(|a| a.uid == uid) {
        if !name.trim().is_empty() {
            existing.name = name.trim().to_string();
        }
        if !avatar.trim().is_empty() {
            existing.avatar = avatar.trim().to_string();
        }
    } else {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        idx.accounts.push(AccountMeta {
            uid: uid.to_string(),
            name: name.trim().to_string(),
            avatar: avatar.trim().to_string(),
            added_at: now,
        });
    }
    if make_active || idx.active_uid.trim().is_empty() {
        idx.active_uid = uid.to_string();
    }
    save_accounts_index(data_dir, &idx)?;
    Ok(idx)
}

pub fn set_active_account(data_dir: &Path, uid: &str) -> Result<AccountsIndex, String> {
    let uid = uid.trim();
    let mut idx = load_accounts_index(data_dir);
    if !idx.accounts.iter().any(|a| a.uid == uid) {
        return Err(format!("Không tìm thấy tài khoản {uid}"));
    }
    idx.active_uid = uid.to_string();
    save_accounts_index(data_dir, &idx)?;
    Ok(idx)
}

/// Gỡ một tài khoản khỏi `accounts.json`, trả về `uid` còn lại sẽ được chọn làm mặc định (nếu còn).
pub fn remove_account(data_dir: &Path, uid: &str) -> Result<Option<String>, String> {
    let uid = uid.trim();
    let mut idx = load_accounts_index(data_dir);
    idx.accounts.retain(|a| a.uid != uid);
    if idx.active_uid == uid {
        idx.active_uid = idx
            .accounts
            .first()
            .map(|a| a.uid.clone())
            .unwrap_or_default();
    }
    let next = (!idx.active_uid.is_empty()).then(|| idx.active_uid.clone());
    save_accounts_index(data_dir, &idx)?;
    Ok(next)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accounts_index_upsert_switch_remove_and_migrate() {
        let dir = std::env::temp_dir().join(format!(
            "cilo-accounts-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();

        // Simulate legacy session.json
        std::fs::write(
            dir.join("session.json"),
            r#"{"uid":"1001","cookies":"a=b","service_map":{},"zpw_ws":[]}"#,
        )
        .unwrap();
        let migrated = migrate_legacy_session(&dir);
        assert_eq!(migrated.active_uid, "1001");
        assert_eq!(migrated.accounts.len(), 1);
        assert!(account_session_path(&dir, "1001").unwrap().is_file());

        // Add second account
        let p2 = account_session_path(&dir, "1002").unwrap();
        std::fs::create_dir_all(p2.parent().unwrap()).unwrap();
        std::fs::write(&p2, r#"{"uid":"1002","cookies":"c=d"}"#).unwrap();
        let after_add = upsert_account(&dir, "1002", "Work", "https://av/2", true).unwrap();
        assert_eq!(after_add.active_uid, "1002");
        assert_eq!(after_add.accounts.len(), 2);

        // Update metadata without switching active
        let updated = upsert_account(&dir, "1001", "Personal", "https://av/1", false).unwrap();
        assert_eq!(updated.active_uid, "1002");
        assert_eq!(
            updated.accounts.iter().find(|a| a.uid == "1001").unwrap().name,
            "Personal"
        );

        // Switch & remove
        let switched = set_active_account(&dir, "1001").unwrap();
        assert_eq!(switched.active_uid, "1001");
        let next = remove_account(&dir, "1001").unwrap();
        assert_eq!(next.as_deref(), Some("1002"));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
