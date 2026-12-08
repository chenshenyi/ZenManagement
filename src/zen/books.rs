//! Zen 書檔資料夾（`books/`）裡已有的書：跟 Zen 找書的規則相同（以「.」開頭的略過，只算 EPUB、PDF）。

use std::fs;
use std::path::{Path, PathBuf};

use crate::device::database::{digest, remove_if_exists, replace_with};
use crate::problem::{Outcome, Problem};
use crate::zen::identity;

const SUPPORTED: [&str; 2] = ["epub", "pdf"];

/// Zen 讀得了的書檔
pub fn is_book(path: &Path) -> bool {
    path.extension().is_some_and(|extension| {
        SUPPORTED.iter().any(|supported| extension.to_string_lossy().eq_ignore_ascii_case(supported))
    })
}

/// 把電腦上的檔複製到 Kobo：暫存檔 rename、寫後比對雜湊；目標已存在時拒絕，比對不符時刪掉
pub fn copy_in(source: &Path, target: &Path) -> Result<(), String> {
    if target.exists() {
        return Err(format!("{} 已經有檔案", target.display()));
    }
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).map_err(|error| format!("建不了 {}：{error}", parent.display()))?;
    }
    replace_with(source, target, || Ok(()))?;
    let same = digest(source).and_then(|expected| digest(target).map(|written| written == expected));
    if same.is_ok_and(|same| same) {
        return Ok(());
    }
    remove_if_exists(target).unwrap_or_default();
    Err("複製後的內容跟原檔不同".to_owned())
}

/// 刪掉這次複製到 Kobo 的檔（後面的步驟失敗時）
pub fn remove_copies(copied: &[PathBuf]) {
    for path in copied {
        remove_if_exists(path).unwrap_or_default();
    }
}

/// (相對於 `books/`、以「/」分隔的路徑, 識別碼)，依路徑排序；沒有資料夾是空的
pub fn existing(books: &Path) -> Outcome<Vec<(String, String)>> {
    let mut found = Vec::new();
    let mut pending = vec![books.to_path_buf()];
    while let Some(directory) = pending.pop() {
        let Ok(entries) = fs::read_dir(&directory) else { continue };
        for entry in entries.flatten() {
            let path = entry.path();
            if entry.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            if path.is_dir() {
                pending.push(path);
            } else if is_book(&path)
                && let Ok(relative) = path.strip_prefix(books)
            {
                let parts: Vec<String> =
                    relative.components().map(|part| part.as_os_str().to_string_lossy().into_owned()).collect();
                let id = identity::of_file(&path)
                    .map_err(|error| Problem::Fatal(format!("讀不了 {}：{error}", path.display())))?;
                found.push((parts.join("/"), id));
            }
        }
    }
    found.sort();
    Ok(found)
}
