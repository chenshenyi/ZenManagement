//! 幫忙安裝 `NickelMenu`（Zen 從它的選單啟動）：下載 `NickelMenu` 官方 release 固定版本的 `KoboRoot.tgz`，比對 SHA-256 後放進
//! Kobo 的 `.kobo/KoboRoot.tgz`。退出 USB 後 Kobo 自己解開、裝進系統分割區並重新開機（韌體更新也是同一個機制）。
//! 有沒有裝看 `.adds/nm/doc`：它是 `KoboRoot.tgz` 解出來的，Zen 自己的選單項目 `.adds/nm/zen` 不算。
//! `.kobo/KoboRoot.tgz` 已經是別的檔（其他還沒裝的更新）時不覆蓋。

use std::fmt::Write as _;
use std::path::Path;

use crate::device::database::{digest, remove_if_exists, replace_with};
use crate::problem::{Outcome, Problem};

/// 固定的版本：換版本時連 `SHA256` 一起換（`shasum -a 256 KoboRoot.tgz`）
pub const VERSION: &str = "v0.6.0";
const URL: &str = "https://github.com/pgaskin/NickelMenu/releases/download/v0.6.0/KoboRoot.tgz";
const SHA256: &str = "322ff9aa863860e8f5f7e0b55cae561c54bf95983b9bce1d19819d1225d064af";
/// 裝好後才有的說明檔
const DOC_RELATIVE: &str = ".adds/nm/doc";
/// Kobo 退出 USB 後會安裝的更新檔
const UPDATE_RELATIVE: &str = ".kobo/KoboRoot.tgz";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Installed,
    /// 安裝檔放好了，等退出 USB
    Waiting,
    Missing,
}

#[must_use]
pub fn state(volume: &Path) -> State {
    if volume.join(DOC_RELATIVE).is_file() {
        State::Installed
    } else if is_ours(&volume.join(UPDATE_RELATIVE), SHA256) {
        State::Waiting
    } else {
        State::Missing
    }
}

/// 檔案的 SHA-256（小寫十六進位）；讀不到時是 `None`
pub(super) fn hex(path: &Path) -> Option<String> {
    let bytes = digest(path).ok()?;
    let mut text = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _infallible = write!(text, "{byte:02x}");
    }
    Some(text)
}

fn is_ours(path: &Path, sha256: &str) -> bool {
    hex(path).is_some_and(|found| found == sha256)
}

/// 給人看的狀態
#[must_use]
pub fn describe(state: State) -> String {
    match state {
        State::Installed => "已安裝".to_owned(),
        State::Waiting => "安裝檔已放好，退出 USB 後 Kobo 會自己安裝並重新開機".to_owned(),
        State::Missing => "沒有安裝".to_owned(),
    }
}

/// 預覽：要做什麼
#[must_use]
pub fn plan_line() -> String {
    format!(
        "NickelMenu：下載官方 {VERSION} 的 KoboRoot.tgz 放進 {UPDATE_RELATIVE}；退出 USB 後 Kobo 會自己安裝並重新開機（約一分鐘）"
    )
}

/// 下載並放進 `.kobo/KoboRoot.tgz`；已經放好時什麼都不做
///
/// # Errors
/// 不是 Kobo、已經有別的更新檔、下載失敗、內容不符或寫不進去時回傳原因（寫到一半的檔會刪掉）
pub fn apply(volume: &Path) -> Outcome {
    put(volume, URL, SHA256)
}

fn put(volume: &Path, url: &str, sha256: &str) -> Outcome {
    if !volume.join(".kobo").is_dir() {
        return Err(Problem::Fatal(format!("找不到 Kobo（{}），請確認已用 USB 連線並掛載。", volume.display())));
    }
    let target = volume.join(UPDATE_RELATIVE);
    if target.exists() {
        if is_ours(&target, sha256) {
            return Ok(());
        }
        return Err(Problem::Refused(format!(
            "Kobo 上已經有別的待安裝更新（{UPDATE_RELATIVE}），沒有覆蓋；先退出 USB 讓 Kobo 裝完，再來安裝 NickelMenu。"
        )));
    }
    let folder = tempfile::tempdir().map_err(|error| Problem::Fatal(format!("建不了暫存目錄：{error}")))?;
    let downloaded = folder.path().join("KoboRoot.tgz");
    super::release::fetch(url, &downloaded, &format!("下載不到 NickelMenu（{url}）"))?;
    if !is_ours(&downloaded, sha256) {
        return Err(Problem::Fatal(format!(
            "下載的 NickelMenu 跟 {VERSION} 的內容不同（SHA-256 不符），沒有放進 Kobo。"
        )));
    }
    let written = replace_with(&downloaded, &target, || Ok(()))
        .and_then(|()| if is_ours(&target, sha256) { Ok(()) } else { Err("寫進 Kobo 後的內容不同".to_owned()) });
    written.map_err(|reason| {
        // 不完整的更新檔不能留著讓 Kobo 安裝
        let _ignored = remove_if_exists(&target);
        Problem::Fatal(format!("放不進 NickelMenu 的安裝檔：{reason}；Kobo 上沒有留下安裝檔。"))
    })
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn kobo() -> tempfile::TempDir {
        let root = tempfile::tempdir().unwrap();
        fs::create_dir_all(root.path().join(".kobo")).unwrap();
        root
    }

    fn archive(root: &Path, content: &str) -> (String, String) {
        let path = root.join(format!("{}.tgz", content.len()));
        fs::write(&path, content).unwrap();
        (format!("file://{}", path.display()), hex(&path).unwrap())
    }

    #[test]
    fn puts_the_update_and_reports_it_waiting() {
        let volume = kobo();
        let source = tempfile::tempdir().unwrap();
        let (url, sha256) = archive(source.path(), "nickelmenu");
        // Zen 的選單項目不算裝了 NickelMenu
        fs::create_dir_all(volume.path().join(".adds/nm")).unwrap();
        fs::write(volume.path().join(".adds/nm/zen"), "menu_item").unwrap();
        assert_eq!(state(volume.path()), State::Missing);
        put(volume.path(), &url, &sha256).unwrap();
        assert_eq!(fs::read_to_string(volume.path().join(UPDATE_RELATIVE)).unwrap(), "nickelmenu");
        put(volume.path(), &url, &sha256).unwrap();
        fs::write(volume.path().join(DOC_RELATIVE), "doc").unwrap();
        assert_eq!(state(volume.path()), State::Installed);
    }

    #[test]
    fn never_replaces_another_update_or_puts_a_wrong_download() {
        let volume = kobo();
        let source = tempfile::tempdir().unwrap();
        let (url, sha256) = archive(source.path(), "nickelmenu");
        let (other, _) = archive(source.path(), "something else");
        let mismatch = put(volume.path(), &other, &sha256).unwrap_err();
        assert!(mismatch.message().contains("SHA-256"), "{}", mismatch.message());
        assert!(!volume.path().join(UPDATE_RELATIVE).exists());

        fs::write(volume.path().join(UPDATE_RELATIVE), "firmware").unwrap();
        let occupied = put(volume.path(), &url, &sha256).unwrap_err();
        assert!(occupied.message().contains("沒有覆蓋"), "{}", occupied.message());
        assert_eq!(fs::read_to_string(volume.path().join(UPDATE_RELATIVE)).unwrap(), "firmware");
    }
}
