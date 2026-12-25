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
    write_with(request, |source, target| replace_with(source, target, || Ok(())))
}

/// `replace` 是換上新內容的做法；測試用它模擬換到一半失敗
fn write_with(
    request: &Write<'_>,
    replace: impl FnOnce(&Path, &Path) -> Result<(), String>,
) -> Outcome<Option<PathBuf>> {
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
    if let Err(reason) = replace(local.path(), target) {
        let failed = format!("寫入 {shown} 失敗：{reason}");
        // FAT 上 rename 覆蓋不是原子的：確定原本的內容還在，才能說沒有變更
        if fingerprint(target).is_ok_and(|now| now.as_deref() == request.seen) {
            return Err(Problem::Fatal(format!("{failed}（Kobo 上的檔案沒有變更）")));
        }
        return Err(restore(target, backup.as_deref(), &failed));
    }
    if fs::read(target).is_ok_and(|written| written == request.bytes) {
        rotate_backups(request.backups, BACKUPS_KEPT, request.naming);
        return Ok(backup);
    }
    Err(restore(target, backup.as_deref(), &format!("寫入 {shown} 後讀回的內容不符")))
}

/// 寫壞了：換回備份（原本沒有檔案時刪掉）
fn restore(target: &Path, backup: Option<&Path>, failed: &str) -> Problem {
    let shown = target.display();
    let restored = backup.map_or_else(
        || fs::remove_file(target).map_err(|error| error.to_string()),
        |backup| replace_with(backup, target, || Ok(())),
    );
    match (restored, backup) {
        (Ok(()), _) => Problem::Restored(format!("{failed}，已還原成寫入前的內容。")),
        (Err(reason), Some(backup)) => Problem::RestoreFailed(format!(
            "{failed}，還原也失敗（{reason}）。\n請手動把備份 {} 複製回 {shown}。",
            backup.display()
        )),
        (Err(reason), None) => {
            Problem::RestoreFailed(format!("{failed}，刪掉 {shown} 也失敗（{reason}）；請手動刪掉它。"))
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
    fn a_failed_replace_restores_unless_the_old_content_is_intact() {
        let directory = tempfile::tempdir().unwrap();
        let target = directory.path().join("library.json");
        fs::write(&target, "old").unwrap();
        let seen = fingerprint(&target).unwrap();
        let backups = directory.path().join("backups");
        let request =
            Write { target: &target, bytes: b"new", seen: seen.as_deref(), backups: &backups, naming: NAMING };
        let untouched = write_with(&request, |_, _| Err("rename".to_owned())).unwrap_err();
        assert!(matches!(&untouched, Problem::Fatal(message) if message.contains("沒有變更")), "{untouched:?}");
        // rename 回錯而且原檔已經不在
        let lost = write_with(&request, |_, written| {
            fs::remove_file(written).unwrap();
            Err("rename".to_owned())
        });
        assert!(matches!(lost, Err(Problem::Restored(_))), "{lost:?}");
        assert_eq!(fs::read(&target).unwrap(), b"old");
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
