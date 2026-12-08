//! 書庫的動作：自訂欄位、改書的值、移除書。

use std::path::Path;

use super::{Report, finish};
use crate::device::database::EJECT_NOTICE;
use crate::library::fields::{self, Change};
use crate::library::removing::{lines as removal_lines, remove, removed_books_dir};
use crate::library::values::{Mode, set};
use crate::library::{Listed, Session};
use crate::paths::Local;
use crate::problem::{Outcome, Problem};
use crate::zen::catalog::{Catalog, Field};

/// 改書目的一個動作
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Edit {
    AddField(Field),
    RenameField {
        from: String,
        to: String,
    },
    DeleteField(String),
    ChangeField {
        name: String,
        change: Change,
    },
    /// 一本書的一或多個欄位（視窗只送有改的欄位；值跟原本一樣時是錯誤）
    SetValues {
        book: String,
        mode: Mode,
        values: Vec<(String, Vec<String>)>,
    },
}

fn change(session: &Session, catalog: &mut Catalog, edit: &Edit) -> Result<Vec<String>, String> {
    match edit {
        Edit::AddField(field) => fields::add(catalog, field.clone()).map(|line| vec![line]),
        Edit::RenameField { from, to } => fields::rename(catalog, from, to).map(|line| vec![line]),
        Edit::DeleteField(name) => fields::delete(catalog, name).map(|line| vec![line]),
        Edit::ChangeField { name, change } => fields::change(catalog, name, *change),
        Edit::SetValues { book, mode, values } => {
            let book = session.find(book).map_err(|problem| problem.message().to_owned())?;
            let index = Session::entry_index(catalog, &book);
            if values.is_empty() {
                return Err("值沒有改變".to_owned());
            }
            values.iter().map(|(field, raw)| set(catalog, index, field, *mode, raw)).collect()
        }
    }
}

/// 改書目：預覽或寫入
pub fn edit(volume: &Path, edit: &Edit, apply: bool) -> Outcome<Report> {
    let session = Session::open(volume)?;
    let mut catalog = session.catalog.clone();
    let lines =
        change(&session, &mut catalog, edit).map_err(|reason| Problem::Refused(format!("{reason}；沒有變更。")))?;
    if !apply {
        return Ok(Report::preview(lines));
    }
    let backup = session.save(&catalog, &Local::from_environment()?)?;
    Ok(finish(lines, "書目已更新。", backup.as_deref(), "書目"))
}

/// 移除書：書檔移到電腦，書目拿掉
pub fn remove_books(volume: &Path, queries: &[String], apply: bool) -> Outcome<Report> {
    let session = Session::open(volume)?;
    let mut books: Vec<Listed> = Vec::new();
    for query in queries {
        let book = session.find(query)?;
        if books.iter().all(|chosen| chosen.id != book.id) {
            books.push(book);
        }
    }
    let local = Local::from_environment()?;
    let directory = removed_books_dir(&local);
    let mut lines = removal_lines(&books, &directory);
    if !apply {
        return Ok(Report::preview(lines));
    }
    let failed = remove(&session, &books, &local, &directory)?;
    lines.push(format!("已移除 {} 本。", books.len() - failed.len()));
    if !failed.is_empty() {
        lines.push("這些已從書目拿掉，但 Kobo 上的檔刪不掉（Zen 會當成沒有資料的書列出）：".to_owned());
        lines.extend(failed.iter().map(|line| format!("  {line}")));
    }
    lines.push(EJECT_NOTICE.to_owned());
    Ok(Report::done(lines))
}
