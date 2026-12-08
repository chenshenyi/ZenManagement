//! Zen 書檔資料夾（`books/`）裡已有的書：跟 Zen 找書的規則相同（以「.」開頭的略過，只算 EPUB、PDF）。

use std::fs;
use std::path::Path;

use crate::problem::{Outcome, Problem};
use crate::zen::identity;

const SUPPORTED: [&str; 2] = ["epub", "pdf"];

/// Zen 讀得了的書檔
pub fn is_book(path: &Path) -> bool {
    path.extension().is_some_and(|extension| {
        SUPPORTED.iter().any(|supported| extension.to_string_lossy().eq_ignore_ascii_case(supported))
    })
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
