//! 書籤與跳轉標記的動作（`marks`／書庫頁右邊的「書籤與跳轉」）：列出、刪除、替跳轉標記改名。

use std::path::Path;

use super::{Report, finish};
use crate::library::marks::places::Places;
use crate::library::marks::{Mark, MarkRef, Marks};
use crate::library::replacing::novel::{self, is_epub};
use crate::library::{Listed, Session};
use crate::paths::Local;
use crate::problem::{Outcome, Problem};

/// 要做的修改
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MarkEdit {
    Delete(Vec<MarkRef>),
    Rename(MarkRef, String),
}

/// 讀一本書的書籤與跳轉標記；EPUB 有文字位置時讀書檔寫出章名與片段（讀不到只寫第幾字）
fn read(session: &Session, book: &Listed) -> Outcome<(Marks, Places)> {
    let marks = Marks::load(&session.layout, &book.id)?;
    let source = (is_epub(book) && marks.has_text_positions()).then(|| novel::open(session, book).ok()).flatten();
    Ok((marks, Places { source }))
}

/// 一本書的書籤與跳轉標記
pub fn list(volume: &Path, query: &str) -> Outcome<(Listed, Vec<Mark>)> {
    let session = Session::open(volume)?;
    let book = session.find(query)?;
    let marks = marks_of(&session, &book)?;
    Ok((book, marks))
}

/// 已經讀好的書庫裡一本書的書籤與跳轉標記（視窗用）
pub fn marks_of(session: &Session, book: &Listed) -> Outcome<Vec<Mark>> {
    let (marks, places) = read(session, book)?;
    Ok(marks.list(&places))
}

/// 刪除或改名；預覽列出要改的，`apply` 才寫回
pub fn edit(volume: &Path, query: &str, change: &MarkEdit, apply: bool) -> Outcome<Report> {
    let session = Session::open(volume)?;
    let book = session.find(query)?;
    let (mut marks, places) = read(&session, &book)?;
    let before = marks.list(&places);
    let find = |at: &MarkRef| before.iter().find(|mark| mark.at == *at);
    let mut lines = vec![format!("《{}》", book.title)];
    let refused = |reason: String| Problem::Refused(format!("{reason}；沒有變更。"));
    match change {
        MarkEdit::Delete(targets) => {
            marks.delete(targets).map_err(refused)?;
            let mut targets = targets.clone();
            targets.sort_unstable();
            targets.dedup();
            lines.push(format!("刪除 {} 個：", targets.len()));
            lines.extend(targets.iter().filter_map(find).map(|mark| format!("  {}", mark.line())));
        }
        MarkEdit::Rename(at, name) => {
            marks.rename(*at, name).map_err(refused)?;
            let old = find(at).map_or_else(String::new, |mark| mark.name.clone());
            lines.push(format!("{at} 改名：「{old}」→「{}」", name.trim()));
        }
    }
    if !apply {
        return Ok(Report::preview(lines));
    }
    let backup = marks.store(&session.layout, &book.id, &Local::from_environment()?)?;
    Ok(finish(lines, "書籤與跳轉標記已更新（下次在 Zen 打開這本書時生效）。", backup.as_deref(), "進度檔"))
}
