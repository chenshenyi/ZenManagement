//! 從 Zen 書庫移除書：書檔先複製到電腦的 `~/zen-removed/<日期>/books/` 並比對，書目拿掉這本，最後才刪 Kobo 上的檔。
//! 閱讀進度與筆跡（`progress/`、`ink/`，以識別碼命名）留著：同一本書再加回來時還在。

use std::fs;
use std::path::{Path, PathBuf};

use jiff::Timestamp;
use jiff::tz::TimeZone;

use super::{Listed, Session};
use crate::device::database::{digest, remove_if_exists};
use crate::paths::{Local, display};
use crate::problem::{Outcome, Problem};

const DATE_FORMAT: &str = "%Y-%m-%d";
const BOOKS_DIR: &str = "books";

/// 電腦上放從 Kobo 移除的東西的資料夾：`~/zen-removed/<今天>/<child>/`
pub fn removed_dir(local: &Local, child: &str) -> PathBuf {
    local
        .removed
        .join(Timestamp::now().to_zoned_datetime(TimeZone::system()).strftime(DATE_FORMAT).to_string())
        .join(child)
}

/// 電腦上放移除的書的資料夾
pub fn removed_books_dir(local: &Local) -> PathBuf {
    removed_dir(local, BOOKS_DIR)
}

/// 預覽與完成都用的說明
pub fn lines(books: &[Listed], directory: &Path) -> Vec<String> {
    let mut lines: Vec<String> = books.iter().map(|book| format!("移除 {}（{}）", book.file, book.title)).collect();
    lines.push(format!("書檔移到電腦的 {}；閱讀進度與筆跡留在 Kobo 上。", display(directory)));
    lines
}

/// 同名時加「 (2)」
pub fn free_path(directory: &Path, relative: &str) -> PathBuf {
    let wanted = relative.split('/').fold(directory.to_path_buf(), |path, part| path.join(part));
    if !wanted.exists() {
        return wanted;
    }
    let stem = wanted.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let extension =
        wanted.extension().map_or_else(String::new, |extension| format!(".{}", extension.to_string_lossy()));
    (2..=1000)
        .map(|number| wanted.with_file_name(format!("{stem} ({number}){extension}")))
        .find(|candidate| !candidate.exists())
        .unwrap_or(wanted)
}

/// 複製到電腦並比對雜湊
pub fn copy_out(source: &Path, target: &Path) -> Result<(), String> {
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).map_err(|error| format!("建不了 {}：{error}", parent.display()))?;
    }
    fs::copy(source, target).map_err(|error| error.to_string())?;
    let same = digest(source).and_then(|expected| digest(target).map(|copied| copied == expected));
    if same.is_ok_and(|same| same) { Ok(()) } else { Err("複製到電腦後內容不同".to_owned()) }
}

/// 移除；回傳刪不掉的 Kobo 上的檔（已經不在書目裡，Zen 會當成沒有資料的書列出）
pub fn remove(session: &Session, books: &[Listed], local: &Local, directory: &Path) -> Outcome<Vec<String>> {
    let mut copied: Vec<PathBuf> = Vec::new();
    for book in books {
        let target = free_path(directory, &book.file);
        if let Err(reason) = copy_out(&session.layout.book(&book.file), &target) {
            for path in &copied {
                remove_if_exists(path).unwrap_or_default();
            }
            return Err(Problem::Fatal(format!("把 {} 複製到電腦失敗：{reason}；什麼都沒有移除。", book.file)));
        }
        copied.push(target);
    }
    let mut catalog = session.catalog.clone();
    catalog.books.retain(|entry| books.iter().all(|book| book.id != entry.id));
    session.save(&catalog, local).map_err(|problem| {
        problem.with_note(&format!("Kobo 上的書沒有移除；複製到電腦的在 {}。", display(directory)))
    })?;
    let mut failed = Vec::new();
    for book in books {
        let path = session.layout.book(&book.file);
        if let Err(error) = remove_if_exists(&path) {
            failed.push(format!("{}：{error}", book.file));
            continue;
        }
        // 移除後空了的資料夾一起拿掉（books/ 本身留著）
        let mut folder = path.parent().map(Path::to_path_buf);
        while let Some(current) = folder.filter(|current| *current != session.layout.books) {
            if fs::remove_dir(&current).is_err() {
                break;
            }
            folder = current.parent().map(Path::to_path_buf);
        }
    }
    Ok(failed)
}
