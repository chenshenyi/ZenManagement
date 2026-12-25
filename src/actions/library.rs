//! 書庫的動作：自訂欄位、改書的值（一本或批次）、移除書、修復掃描的 PDF、重新產生小說。

use std::path::Path;

use super::{Report, finish};
use crate::device::database::EJECT_NOTICE;
use crate::device::report::format_size;
use crate::library::fields::{self, Change};
use crate::library::removing::{lines as removal_lines, remove, removed_books_dir};
use crate::library::replacing::novel::{self, is_epub, skip_reason};
use crate::library::replacing::pdf::{is_pdf, repaired};
use crate::library::replacing::{backup_dir, replace};
use crate::library::values::{self, Mode, set};
use crate::library::{Listed, Session};
use crate::paths::{Local, display};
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
    /// 一本書的一或多個欄位，每個欄位各自取代、加上或拿掉（視窗只送有改的欄位；值跟原本一樣時是錯誤）
    SetValues {
        book: String,
        changes: Vec<BatchChange>,
    },
    /// 批次編輯：多本書的一或多個欄位，每個欄位各自取代、加上或拿掉。已經是這個值的書略過；
    /// 任何一本有問題（找不到、值不合）就整批不改，一次列出全部問題；有書對不到時算參數有誤（`Usage`）
    SetBatch {
        books: Vec<String>,
        changes: Vec<BatchChange>,
    },
}

/// 改一個欄位：怎麼改、給的值（`Replace` 不給值就是清空）
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchChange {
    pub field: String,
    pub mode: Mode,
    pub values: Vec<String>,
}

fn describe(change: &BatchChange) -> String {
    let values = change.values.join("、");
    match change.mode {
        Mode::Replace if change.values.is_empty() => format!("{}：清空", change.field),
        Mode::Replace => format!("{}：設定為 {values}", change.field),
        Mode::Add => format!("{}：加上 {values}", change.field),
        Mode::Remove => format!("{}：拿掉 {values}", change.field),
    }
}

fn set_batch(
    session: &Session,
    catalog: &mut Catalog,
    queries: &[String],
    changes: &[BatchChange],
) -> Outcome<Vec<String>> {
    if queries.is_empty() || changes.is_empty() {
        return Err(Problem::Refused("沒有選書或沒有要改的欄位".to_owned()));
    }
    let mut problems = Vec::new();
    let mut unmatched = false;
    let mut books: Vec<Listed> = Vec::new();
    for query in queries {
        match session.find(query) {
            Ok(book) if books.iter().all(|chosen| chosen.id != book.id) => books.push(book),
            Ok(_) => {}
            Err(problem) => {
                unmatched = true;
                problems.push(problem.message().to_owned());
            }
        }
    }
    let mut lines = vec![format!("批次編輯 {} 本：", books.len())];
    lines.extend(changes.iter().map(|change| format!("  {}", describe(change))));
    let mut edited = Vec::new();
    let mut unchanged = 0;
    for book in &books {
        let index = Session::entry_index(catalog, book);
        let mut touched = false;
        for change in changes {
            match values::change(catalog, index, &change.field, change.mode, &change.values) {
                Ok(Some(line)) => {
                    edited.push(format!("  {line}"));
                    touched = true;
                }
                Ok(None) => {}
                Err(reason) => problems.push(reason),
            }
        }
        if !touched {
            unchanged += 1;
        }
    }
    if !problems.is_empty() {
        problems.dedup();
        let message = format!("整批不改，這些要先處理：\n  {}", problems.join("\n  "));
        return Err(if unmatched { Problem::Usage(message) } else { Problem::Refused(message) });
    }
    if edited.is_empty() {
        return Err(Problem::Refused("選的書都已經是這些值".to_owned()));
    }
    lines.extend(edited);
    if unchanged > 0 {
        lines.push(format!("{unchanged} 本已經是這些值，不改。"));
    }
    Ok(lines)
}

/// 書對不到（找不到、符合多本）是參數有誤（`Usage`，exit 2），跟 `remove` 等指令一致；欄位或值不合是 `Refused`（exit 3）
fn change(session: &Session, catalog: &mut Catalog, edit: &Edit) -> Outcome<Vec<String>> {
    let refused = |result: Result<Vec<String>, String>| result.map_err(Problem::Refused);
    match edit {
        Edit::AddField(field) => refused(fields::add(catalog, field.clone()).map(|line| vec![line])),
        Edit::RenameField { from, to } => refused(fields::rename(catalog, from, to).map(|line| vec![line])),
        Edit::DeleteField(name) => refused(fields::delete(catalog, name).map(|line| vec![line])),
        Edit::ChangeField { name, change } => refused(fields::change(catalog, name, *change)),
        Edit::SetValues { book, changes } => {
            let book = session.find(book)?;
            let index = Session::entry_index(catalog, &book);
            if changes.is_empty() {
                return Err(Problem::Refused("值沒有改變".to_owned()));
            }
            refused(
                changes.iter().map(|change| set(catalog, index, &change.field, change.mode, &change.values)).collect(),
            )
        }
        Edit::SetBatch { books, changes } => set_batch(session, catalog, books, changes),
    }
}

/// 改書目：預覽或寫入
pub fn edit(volume: &Path, edit: &Edit, apply: bool) -> Outcome<Report> {
    let session = Session::open(volume)?;
    let mut catalog = session.catalog.clone();
    let mut lines = change(&session, &mut catalog, edit).map_err(|problem| {
        let message = format!("{}；沒有變更。", problem.message());
        if matches!(problem, Problem::Usage(_)) { Problem::Usage(message) } else { Problem::Refused(message) }
    })?;
    lines.extend(session.catalog.upgrade_note());
    if !apply {
        return Ok(Report::preview(lines));
    }
    let backup = session.save(&catalog, &Local::from_environment()?)?;
    Ok(finish(lines, "書目已更新。", backup.as_deref(), "書目"))
}

/// 依路徑、識別碼或書名找書，同一本只算一次
fn chosen(session: &Session, queries: &[String]) -> Outcome<Vec<Listed>> {
    let mut books: Vec<Listed> = Vec::new();
    for query in queries {
        let book = session.find(query)?;
        if books.iter().all(|chosen| chosen.id != book.id) {
            books.push(book);
        }
    }
    Ok(books)
}

/// 修復掃描的 PDF：每頁拉正、裁白邊、拉開對比、銳利化；原檔備份到電腦，進度與筆跡跟著搬
pub fn repair_pdfs(volume: &Path, queries: &[String], apply: bool) -> Outcome<Report> {
    let session = Session::open(volume)?;
    let books = chosen(&session, queries)?;
    if let Some(book) = books.iter().find(|book| !is_pdf(book)) {
        return Err(Problem::Usage(format!("{}（{}）不是 PDF，只有 PDF 能修復掃描", book.file, book.title)));
    }
    let local = Local::from_environment()?;
    let mut lines: Vec<String> = books.iter().map(|book| format!("修復 {}（{}）", book.file, book.title)).collect();
    lines.push("每頁拉正歪斜、裁白邊、拉開對比、銳利化；修復後不能選字、搜尋。".to_owned());
    lines.push(format!(
        "原檔備份到電腦的 {}；閱讀進度、書籤照舊，筆跡換算到修復後的位置。",
        display(&backup_dir(&local))
    ));
    lines.extend(session.catalog.upgrade_note());
    if !apply {
        return Ok(Report::preview(lines));
    }
    let mut replacements = Vec::new();
    let mut done = Vec::new();
    for book in &books {
        let result = repaired(&session, book, &local)?;
        let optimized = result.optimized;
        let from = result
            .original
            .map_or_else(String::new, |original| format!("（從電腦上的原檔 {} 重新修復）", display(&original)));
        done.push(format!(
            "{}：{} 頁，{} → {}{from}",
            book.file,
            optimized.pages,
            format_size(optimized.source_bytes),
            format_size(optimized.output_bytes)
        ));
        replacements.push(result.replacement);
    }
    let directory = replace(&session, &replacements, &local)?;
    let mut finished = done;
    finished.push(format!("已修復 {} 本；原檔在 {}。", books.len(), display(&directory)));
    finished.push(EJECT_NOTICE.to_owned());
    Ok(Report::done(finished))
}

/// 重新產生小說：照現在的切章節規則重新切、寫成 Zen 的文字 EPUB；原檔備份到電腦，進度換算到新書。
/// 沒指定書時是書庫裡全部的 EPUB；有圖、有 DRM、已經是最新規則的略過
pub fn rebuild_novels(volume: &Path, queries: &[String], apply: bool) -> Outcome<Report> {
    let session = Session::open(volume)?;
    let books = if queries.is_empty() {
        session.books().into_iter().filter(is_epub).collect()
    } else {
        chosen(&session, queries)?
    };
    let local = Local::from_environment()?;
    let (mut lines, mut skipped, mut sources) = (Vec::new(), Vec::new(), Vec::new());
    for book in books {
        let reason = if is_epub(&book) {
            match novel::open(&session, &book) {
                Ok(source) => {
                    let reason = skip_reason(&source).map(str::to_owned);
                    if reason.is_none() {
                        lines.push(format!("重新產生 {}（{}）", book.file, book.title));
                        sources.push((book.clone(), source));
                    }
                    reason
                }
                Err(problem) => Some(format!("讀不懂（{problem}）")),
            }
        } else {
            Some("不是 EPUB".to_owned())
        };
        if let Some(reason) = reason {
            skipped.push(format!("  {}：{reason}", book.file));
        }
    }
    if !skipped.is_empty() {
        lines.push(format!("略過 {} 本：", skipped.len()));
        lines.append(&mut skipped);
    }
    if sources.is_empty() {
        lines.push("沒有要重新產生的書。".to_owned());
        return Ok(Report::done(lines));
    }
    lines.push(format!(
        "照現在的規則重新切章節；原檔備份到電腦的 {}，閱讀進度、書籤換算到新書的同一段。",
        display(&backup_dir(&local))
    ));
    lines.extend(session.catalog.upgrade_note());
    if !apply {
        return Ok(Report::preview(lines));
    }
    let mut replacements = Vec::new();
    let mut done = Vec::new();
    for (book, source) in &sources {
        let rebuilt = novel::rebuilt(&session, book, source)?;
        done.push(format!("{}：{} 章 → {} 章", book.file, rebuilt.old_chapters, rebuilt.new_chapters));
        replacements.push(rebuilt.replacement);
    }
    let directory = replace(&session, &replacements, &local)?;
    done.push(format!("已重新產生 {} 本；原檔在 {}。", replacements.len(), display(&directory)));
    done.push(EJECT_NOTICE.to_owned());
    Ok(Report::done(done))
}

/// 移除書：書檔移到電腦，書目拿掉
pub fn remove_books(volume: &Path, queries: &[String], apply: bool) -> Outcome<Report> {
    let session = Session::open(volume)?;
    let books = chosen(&session, queries)?;
    let local = Local::from_environment()?;
    let directory = removed_books_dir(&local);
    let mut lines = removal_lines(&books, &directory);
    lines.extend(session.catalog.upgrade_note());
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

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::problem::{EXIT_REFUSED, EXIT_USAGE};
    use crate::zen::catalog::{FieldType, Show};
    use crate::zen::layout::Layout;
    use crate::zen::support::{MIN_ZEN, install_zen};

    fn session() -> (tempfile::TempDir, Session) {
        let root = tempfile::tempdir().unwrap();
        let volume = root.path().join("volume");
        fs::create_dir_all(volume.join(".kobo")).unwrap();
        let layout = Layout::of(&volume);
        fs::create_dir_all(&layout.books).unwrap();
        for name in ["甲.epub", "乙.epub", "丙.pdf"] {
            fs::write(layout.books.join(name), name).unwrap();
        }
        install_zen(&volume, MIN_ZEN);
        let session = Session::open(&volume).unwrap();
        (root, session)
    }

    fn catalog(session: &Session) -> Catalog {
        let mut catalog = session.catalog.clone();
        let field = |name: &str, kind| Field { name: name.to_owned(), kind, show: Show::None, filter: true };
        fields::add(&mut catalog, field("書櫃", FieldType::Tag)).unwrap();
        fields::add(&mut catalog, field("集數", FieldType::Number)).unwrap();
        catalog
    }

    fn change(field: &str, mode: Mode, values: &[&str]) -> BatchChange {
        BatchChange { field: field.to_owned(), mode, values: values.iter().map(|value| (*value).to_owned()).collect() }
    }

    fn books(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    #[test]
    fn batch_sets_adds_and_skips_books_that_already_match() {
        let (_root, session) = session();
        let mut catalog = catalog(&session);
        let first = set_batch(&session, &mut catalog, &books(&["甲", "乙"]), &[change("書櫃", Mode::Add, &["小說"])]);
        assert!(first.unwrap().iter().any(|line| line == "  甲.epub：書櫃 （空） → 小說"));
        let shelves = [change("書櫃", Mode::Add, &["小說", "長篇"]), change("集數", Mode::Replace, &["1"])];
        let lines = set_batch(&session, &mut catalog, &books(&["甲", "丙"]), &shelves).unwrap();
        assert!(lines.contains(&"  甲.epub：書櫃 小說 → 小說、長篇".to_owned()), "{lines:?}");
        assert!(lines.contains(&"  丙.pdf：集數 （空） → 1".to_owned()), "{lines:?}");
        let again = set_batch(&session, &mut catalog, &books(&["甲", "乙"]), &[change("書櫃", Mode::Add, &["小說"])]);
        assert_eq!(again.unwrap_err(), Problem::Refused("選的書都已經是這些值".to_owned()));
        let cleared =
            set_batch(&session, &mut catalog, &books(&["甲", "乙", "丙"]), &[change("書櫃", Mode::Replace, &[])]);
        assert_eq!(cleared.unwrap().first().map(String::as_str), Some("批次編輯 3 本："));
        assert!(catalog.books.iter().all(|book| !book.values.contains_key("書櫃")));
    }

    #[test]
    fn any_problem_refuses_the_whole_batch() {
        let (_root, session) = session();
        let mut catalog = catalog(&session);
        set_batch(&session, &mut catalog, &books(&["甲"]), &[change("集數", Mode::Replace, &["2"])]).unwrap();
        let before = catalog.clone();
        let problems = set_batch(
            &session,
            &mut catalog,
            &books(&["甲", "乙", "沒有這本"]),
            &[change("集數", Mode::Add, &["3"]), change("書櫃", Mode::Add, &["小說"])],
        )
        .unwrap_err();
        assert!(matches!(problems, Problem::Usage(_)), "有書對不到時是參數有誤：{problems:?}");
        let problems = problems.message();
        assert!(problems.starts_with("整批不改"), "{problems}");
        assert!(problems.contains("沒有這本"), "{problems}");
        assert!(problems.contains("甲.epub 已經有 2"), "單一值的欄位：{problems}");
        let mut restored = before;
        let refused =
            set_batch(&session, &mut restored, &books(&["甲", "乙"]), &[change("集數", Mode::Replace, &["二"])]);
        let refused = refused.unwrap_err();
        assert!(matches!(refused, Problem::Refused(_)), "{refused:?}");
        assert!(refused.message().contains("不是數字"), "{refused:?}");
    }

    #[test]
    fn unmatched_book_is_a_usage_problem_but_bad_values_are_refused() {
        let (_root, session) = session();
        let cases = [
            ("沒有這本", "書櫃", "小說", EXIT_USAGE),
            (".epub", "書櫃", "小說", EXIT_USAGE),
            ("甲", "集數", "二", EXIT_REFUSED),
            ("甲", "沒有這欄", "1", EXIT_REFUSED),
        ];
        for (book, field, raw, expected) in cases {
            let mut catalog = catalog(&session);
            let edit = Edit::SetValues { book: book.to_owned(), changes: vec![change(field, Mode::Replace, &[raw])] };
            let problem = super::change(&session, &mut catalog, &edit).unwrap_err();
            assert_eq!(problem.exit_code(), expected, "{book} {field}={raw}：{problem:?}");
            let batch = Edit::SetBatch { books: books(&[book]), changes: vec![change(field, Mode::Replace, &[raw])] };
            let batch_problem = super::change(&session, &mut catalog, &batch).unwrap_err();
            assert_eq!(batch_problem.exit_code(), expected, "批次 {book} {field}={raw}：{batch_problem:?}");
        }
    }
}
