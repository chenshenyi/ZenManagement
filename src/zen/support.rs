//! 這個工具支援的最低 Zen 版本：比它舊的 Kobo 不讀書庫、設定與螢幕保護圖，也不寫。
//! 安裝或更新 Zen、清理、退出不受限。

use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use crate::problem::{Outcome, Problem};
use crate::zen::install::VERSION_FILE;
use crate::zen::layout::PROGRAM_RELATIVE;

/// 最低支援版本：Zen 0.1.14 起附設定說明檔，更舊的讀不了設定
pub const MIN_ZEN: &str = "0.1.14";

/// 「0.1.8」「v0.1.8」「0.1.8 abc1234」（Zen 的 VERSION 是「版本 commit」）→ [0, 1, 8]；讀不懂時是 None
fn parse_version(text: &str) -> Option<Vec<u64>> {
    let text = text.split_whitespace().next()?.trim_start_matches('v');
    let core = text.split(['-', '+']).next()?;
    core.split('.').map(|part| part.parse().ok()).collect()
}

/// Kobo 上的 Zen 至少是 [`MIN_ZEN`]
pub fn check(volume: &Path) -> Outcome {
    check_at_least(volume, MIN_ZEN)
}

/// Kobo 上的 Zen 至少是 `minimum`。版本檔存在卻讀不出來是 Kobo 讀取失敗，跟版本太舊分開說
pub fn check_at_least(volume: &Path, minimum: &str) -> Outcome {
    let found = match fs::read_to_string(volume.join(PROGRAM_RELATIVE).join(VERSION_FILE)) {
        Ok(text) => {
            let installed = parse_version(&text);
            if installed.is_some() && installed >= parse_version(minimum) {
                return Ok(());
            }
            format!("Kobo 上的 Zen 是 {}", text.trim())
        }
        Err(error) if error.kind() == ErrorKind::NotFound => "Kobo 上找不到 Zen 的版本".to_owned(),
        Err(error) => {
            return Err(Problem::Fatal(format!(
                "讀不到 Kobo 上的檔案：{error}\n請確認 macOS 允許這個 app 取用卸除式卷宗，或退出 Kobo 後重新連接。"
            )));
        }
    };
    Err(Problem::Refused(format!("{found}，需要 Zen {minimum} 以上；請先用「安裝或更新 Zen」更新。沒有變更。")))
}

/// 測試用：在假的 Kobo 上放某一版的 Zen
#[cfg(test)]
pub fn install_zen(volume: &Path, version: &str) {
    let program = volume.join(PROGRAM_RELATIVE);
    fs::create_dir_all(&program).unwrap();
    fs::write(program.join(VERSION_FILE), format!("{version}\n")).unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_supported_versions() {
        let volume = tempfile::tempdir().unwrap();
        let missing = check(volume.path()).unwrap_err();
        assert!(missing.message().contains("找不到 Zen 的版本"), "{missing:?}");
        for old in ["0.1.13 abc1234", "壞掉"] {
            install_zen(volume.path(), old);
            assert!(matches!(check(volume.path()), Err(Problem::Refused(_))), "{old}");
        }
        for new in ["0.1.14", "v0.1.16 abc1234", "0.2.0"] {
            install_zen(volume.path(), new);
            assert!(check(volume.path()).is_ok(), "{new}");
        }
    }

    #[test]
    fn an_unreadable_version_file_is_not_an_old_version() {
        let volume = tempfile::tempdir().unwrap();
        fs::create_dir_all(volume.path().join(PROGRAM_RELATIVE).join(VERSION_FILE)).unwrap();
        let error = check(volume.path()).unwrap_err();
        assert!(matches!(error, Problem::Fatal(ref reason) if reason.contains("讀不到")), "{error:?}");
    }
}
