//! 換掉書庫裡的書檔（修復掃描的 PDF；之後重新產生小說的 EPUB 也走這裡），閱讀進度與筆跡跟著搬。
//!
//! 書的識別碼由內容算出（`identity`），換了內容就換了識別碼，所以：
//! 1. 原檔先複製到電腦的 `<資料>/zen-management/backups/books/<日期>/` 並比對雜湊；
//! 2. 新識別碼的 `progress/`、`ink/` 先寫好（換算過的，或原樣複製；之前留下的備份到電腦後換掉）。舊識別碼的留著，從備份放回原檔時還在；
//! 3. 書檔以暫存檔 rename 取代、寫後比對；
//! 4. 書目裡這本的識別碼換成新的（欄位與值不動），經 `Session::save` 寫回。
//!
//! 3、4 任一步失敗時，已換掉的書檔從備份換回。

pub mod novel;
pub mod pdf;

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde_json::Value;
use sha2::{Digest as _, Sha256};

use super::removing::{copy_out, free_path};
use super::{Listed, Session};
use crate::device::database::{digest, remove_if_exists, replace_with};
use crate::paths::Local;
use crate::problem::{Outcome, Problem};
use crate::zen::identity;

const BOOKS_BACKUP_DIR: &str = "books";
const DATE_FORMAT: &str = "%Y-%m-%d";
const PARTIAL_SUFFIX: &str = ".part";

/// 一本書的新內容
#[derive(Debug, Clone, PartialEq)]
pub struct Replacement {
    pub book: Listed,
    pub bytes: Vec<u8>,
    /// 換算過的閱讀進度；None 時原樣沿用
    pub progress: Option<Value>,
    /// 換算過的筆跡；None 時原樣沿用
    pub ink: Option<Value>,
}

/// 書檔備份的最上層：`<備份>/books/`
pub fn backups_root(local: &Local) -> PathBuf {
    local.backups.join(BOOKS_BACKUP_DIR)
}

/// 書檔備份到電腦的哪裡：`<備份>/books/<今天>/`
pub fn backup_dir(local: &Local) -> PathBuf {
    backups_root(local).join(Timestamp::now().to_zoned_datetime(TimeZone::system()).strftime(DATE_FORMAT).to_string())
}

/// 讀 Zen 的 JSON（進度、筆跡）；沒有檔案是 None
pub fn read_json(path: &Path) -> Outcome<Option<Value>> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(Problem::Fatal(format!("讀不到 {}：{error}", path.display()))),
    };
    serde_json::from_slice(&bytes)
        .map(Some)
        .map_err(|error| Problem::Fatal(format!("{} 不是 Zen 寫的 JSON：{error}", path.display())))
}

/// 寫成暫存檔再改名
fn write_over(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| format!("建不了 {}：{error}", parent.display()))?;
    }
    let mut partial = path.as_os_str().to_owned();
    partial.push(PARTIAL_SUFFIX);
    let partial = PathBuf::from(partial);
    let written = fs::write(&partial, bytes).and_then(|()| fs::rename(&partial, path));
    if written.is_err() {
        remove_if_exists(&partial).unwrap_or_default();
    }
    written.map_err(|error| format!("寫入 {}：{error}", path.display()))
}

/// 新識別碼的進度或筆跡換成目前這本的：換算過的寫進去，否則複製舊的（沒有舊的就刪掉之前留下的）。
/// 原本就有的先備份到 `saved`，記進 `replaced`，後面的步驟失敗時換回
fn carry(
    old: &Path,
    new: &Path,
    converted: Option<&Value>,
    saved: &Path,
    replaced: &mut Vec<(PathBuf, PathBuf)>,
) -> Result<(), String> {
    if new.exists() {
        let name = new.file_name().unwrap_or_default().to_string_lossy();
        let backup = free_path(saved, &name);
        copy_out(new, &backup)?;
        replaced.push((new.to_path_buf(), backup));
    }
    let bytes = match converted {
        Some(value) => serde_json::to_vec(value).map_err(|error| error.to_string())?,
        None => match fs::read(old) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == ErrorKind::NotFound => {
                return remove_if_exists(new).map_err(|failed| format!("刪不掉 {}：{failed}", new.display()));
            }
            Err(error) => return Err(format!("讀不到 {}：{error}", old.display())),
        },
    };
    write_over(new, &bytes)
}

/// 把 bytes 寫成 target：先寫到電腦上的暫存檔，再經 `replace_with` 換上去並比對
fn put(bytes: &[u8], target: &Path) -> Result<(), String> {
    let local = tempfile::NamedTempFile::new().map_err(|error| error.to_string())?;
    fs::write(local.path(), bytes).map_err(|error| error.to_string())?;
    replace_with(local.path(), target, || Ok(()))?;
    let expected = Sha256::digest(bytes).to_vec();
    if digest(target).is_ok_and(|written| written == expected) {
        Ok(())
    } else {
        Err(format!("{} 寫入後內容不同", target.display()))
    }
}

/// 從備份換回已換掉的書檔；回傳換不回去的
fn restore(replaced: &[(PathBuf, PathBuf)]) -> Vec<String> {
    replaced
        .iter()
        .filter_map(|(target, backup)| {
            replace_with(backup, target, || Ok(())).err().map(|reason| format!("{}：{reason}", target.display()))
        })
        .collect()
}

fn failed_with_restore(message: &str, replaced: &[(PathBuf, PathBuf)], directory: &Path) -> Problem {
    let unrestored = restore(replaced);
    if unrestored.is_empty() {
        return Problem::Fatal(format!("{message}；已換掉的檔案都從備份換回（備份在 {}）。", directory.display()));
    }
    Problem::Fatal(format!(
        "{message}；這些檔案換不回去，請從 {} 手動放回：{}",
        directory.display(),
        unrestored.join("、")
    ))
}

/// 換掉書檔並搬資料；回傳書檔備份所在的資料夾
pub fn replace(session: &Session, replacements: &[Replacement], local: &Local) -> Outcome<PathBuf> {
    let directory = backup_dir(local);
    let layout = &session.layout;
    let mut backups: Vec<PathBuf> = Vec::new();
    for replacement in replacements {
        let target = free_path(&directory, &replacement.book.file);
        if let Err(reason) = copy_out(&layout.book(&replacement.book.file), &target) {
            for path in &backups {
                remove_if_exists(path).unwrap_or_default();
            }
            let file = &replacement.book.file;
            return Err(Problem::Fatal(format!("把 {file} 備份到電腦失敗：{reason}；什麼都沒有變更。")));
        }
        backups.push(target);
    }
    let mut ids = Vec::new();
    let mut replaced: Vec<(PathBuf, PathBuf)> = Vec::new();
    for replacement in replacements {
        let (old, new) = (&replacement.book.id, identity::of_bytes(&replacement.bytes));
        // 書庫裡另一本的內容剛好就是新內容時，它的進度與筆跡不動
        if *old != new && session.files.iter().all(|(_, id)| *id != new) {
            let (progress, ink) = (replacement.progress.as_ref(), replacement.ink.as_ref());
            let saved = |kind: &str| directory.join(kind);
            let carried =
                carry(&layout.progress(old), &layout.progress(&new), progress, &saved("progress"), &mut replaced)
                    .and_then(|()| carry(&layout.ink(old), &layout.ink(&new), ink, &saved("ink"), &mut replaced));
            if let Err(reason) = carried {
                let message = format!("搬 {} 的閱讀進度失敗：{reason}", replacement.book.file);
                return Err(failed_with_restore(&message, &replaced, &directory));
            }
        }
        ids.push((old.clone(), new));
    }
    for (replacement, backup) in replacements.iter().zip(&backups) {
        let target = layout.book(&replacement.book.file);
        if let Err(reason) = put(&replacement.bytes, &target) {
            replaced.push((target, backup.clone()));
            return Err(failed_with_restore(
                &format!("換掉 {} 失敗：{reason}", replacement.book.file),
                &replaced,
                &directory,
            ));
        }
        replaced.push((target, backup.clone()));
    }
    let mut catalog = session.catalog.clone();
    for entry in &mut catalog.books {
        if let Some((_, new)) = ids.iter().find(|(old, _)| *old == entry.id) {
            entry.id.clone_from(new);
        }
    }
    if let Err(problem) = session.save(&catalog, local) {
        return Err(failed_with_restore(&format!("寫回書目失敗：{problem}"), &replaced, &directory));
    }
    Ok(directory)
}

#[cfg(test)]
mod tests;
