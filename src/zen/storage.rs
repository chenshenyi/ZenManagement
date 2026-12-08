//! 寫 Zen 在 Kobo 上的檔案（書目、設定）：寫入前比對預覽時的內容、備份到電腦、暫存檔 rename 取代、
//! 寫後讀回比對，不符時從備份換回。

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use jiff::Timestamp;
use sha2::{Digest as _, Sha256};

use crate::device::database::backup::{BACKUPS_KEPT, BackupNaming, backup_path, copy_private, rotate_backups};
use crate::device::database::replace_with;
use crate::paths::create_private_dir;
use crate::problem::{Outcome, Problem, hex};

/// 檔案內容的雜湊；沒有檔案是 None
pub fn fingerprint(path: &Path) -> Outcome<Option<String>> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(hex(&Sha256::digest(&bytes)))),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(Problem::Fatal(format!("讀不到 {}：{error}", path.display()))),
    }
}

/// 一次寫入
#[derive(Debug)]
pub struct Write<'a> {
    pub target: &'a Path,
    pub bytes: &'a [u8],
    /// 預覽（讀取）時的雜湊；寫入前檔案被改過就拒絕
    pub seen: Option<&'a str>,
    /// 備份放哪（電腦上）與檔名
    pub backups: &'a Path,
    pub naming: BackupNaming,
}

/// 寫入；成功時回傳備份（原本沒有檔案時是 None）
pub fn write(request: &Write<'_>) -> Outcome<Option<PathBuf>> {
    let target = request.target;
    let shown = target.display();
    if fingerprint(target)?.as_deref() != request.seen {
        return Err(Problem::Refused(format!("{shown} 在讀取之後被改過，沒有寫入；請重新讀取後再試。")));
    }
    let backup = if request.seen.is_some() {
        create_private_dir(request.backups)
            .map_err(|error| Problem::Fatal(format!("建不了備份資料夾 {}：{error}", request.backups.display())))?;
        let path = backup_path(request.backups, Timestamp::now(), request.naming);
        copy_private(target, &path).map_err(|error| Problem::Fatal(format!("備份 {shown} 失敗：{error}")))?;
        Some(path)
    } else {
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)
                .map_err(|error| Problem::Fatal(format!("建不了 {}：{error}", parent.display())))?;
        }
        None
    };
    let local = tempfile::NamedTempFile::new().map_err(|error| Problem::Fatal(error.to_string()))?;
    fs::write(local.path(), request.bytes).map_err(|error| Problem::Fatal(error.to_string()))?;
    replace_with(local.path(), target, || Ok(()))
        .map_err(|reason| Problem::Fatal(format!("寫入 {shown} 失敗（Kobo 上的檔案沒有變更）：{reason}")))?;
    if fs::read(target).is_ok_and(|written| written == request.bytes) {
        rotate_backups(request.backups, BACKUPS_KEPT, request.naming);
        return Ok(backup);
    }
    Err(restore(target, backup.as_deref()))
}

/// 寫後比對不符：換回備份（原本沒有檔案時刪掉）
fn restore(target: &Path, backup: Option<&Path>) -> Problem {
    let shown = target.display();
    let restored = backup.map_or_else(
        || fs::remove_file(target).map_err(|error| error.to_string()),
        |backup| replace_with(backup, target, || Ok(())),
    );
    match (restored, backup) {
        (Ok(()), _) => Problem::Restored(format!("寫入 {shown} 後讀回的內容不符，已還原成寫入前的內容。")),
        (Err(reason), Some(backup)) => Problem::RestoreFailed(format!(
            "寫入 {shown} 後讀回的內容不符，還原也失敗（{reason}）。\n請手動把備份 {} 複製回 {shown}。",
            backup.display()
        )),
        (Err(reason), None) => {
            Problem::RestoreFailed(format!("寫入 {shown} 後讀回的內容不符，刪除也失敗（{reason}）；請手動刪掉它。"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::problem::EXIT_REFUSED;

    const NAMING: BackupNaming = BackupNaming { prefix: "library-", suffix: ".json" };

    #[test]
    fn writes_new_files_and_backs_up_existing_ones() {
        let directory = tempfile::tempdir().unwrap();
        let target = directory.path().join("kobo/.local/share/zen/library.json");
        let backups = directory.path().join("backups");
        let first = Write { target: &target, bytes: b"one", seen: None, backups: &backups, naming: NAMING };
        assert_eq!(write(&first).unwrap(), None);
        let seen = fingerprint(&target).unwrap().unwrap();
        let second = Write { bytes: b"two", seen: Some(&seen), ..first };
        let backup = write(&second).unwrap().unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"two");
        assert_eq!(fs::read(backup).unwrap(), b"one");
    }

    #[test]
    fn refuses_when_changed_since_reading() {
        let directory = tempfile::tempdir().unwrap();
        let target = directory.path().join("settings.toml");
        fs::write(&target, "a").unwrap();
        let backups = directory.path().join("backups");
        let request = Write { target: &target, bytes: b"b", seen: None, backups: &backups, naming: NAMING };
        assert_eq!(write(&request).unwrap_err().exit_code(), EXIT_REFUSED);
        assert_eq!(fs::read(&target).unwrap(), b"a");
    }
}
