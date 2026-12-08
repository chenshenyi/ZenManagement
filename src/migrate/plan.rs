//! 搬移計畫（不寫任何東西）：哪些書要複製到 Zen 的書檔資料夾、放在哪、書目要加哪些欄位與紀錄。
//! Zen 只讀 EPUB 與 PDF，其他格式略過；已在 Zen 書目裡的書（識別碼相同）略過，所以可以重跑。

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use super::kobo::{KoboBook, KoboLibrary};
use crate::device::layout::{BOOKS_DIR, book_stem, posix_parts};
use crate::device::natural::natural_order;
use crate::problem::{Outcome, Problem};
use crate::zen::books::is_book;
use crate::zen::catalog::{Catalog, Entry, Field, FieldType, Show, Value};
use crate::zen::identity;
use crate::zen::layout::Layout;

pub const TITLE_FIELD: &str = "書名";
pub const AUTHOR_FIELD: &str = "作者";
pub const SHELF_FIELD: &str = "書櫃";
pub const SERIES_FIELD: &str = "系列";
pub const NUMBER_FIELD: &str = "集數";

/// 要複製的一本書
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Copy {
    /// 相對於 Kobo 磁碟
    pub from: String,
    pub source: PathBuf,
    /// 相對於 Zen 的 `books/`
    pub target: String,
    pub size: u64,
}

/// 搬移計畫
#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    pub copies: Vec<Copy>,
    /// 已經在 Zen 的書檔資料夾裡、只要加進書目的（手動複製過的）
    pub adopted: Vec<String>,
    /// (相對於 Kobo 磁碟的路徑, 原因)
    pub skipped: Vec<(String, String)>,
    /// 新加的欄位名稱
    pub new_fields: Vec<String>,
    /// 寫入後的書目
    pub catalog: Catalog,
    /// Kobo 上要標記刪除的書櫃
    pub shelves: Vec<String>,
}

impl Plan {
    pub fn total_size(&self) -> u64 {
        self.copies.iter().map(|copy| copy.size).sum()
    }

    /// 有書要加進書目
    pub const fn has_books(&self) -> bool {
        !self.copies.is_empty() || !self.adopted.is_empty()
    }
}

/// 搬過去的欄位：書名當大字、作者與系列在小字、書櫃不顯示（用來篩選）
fn wanted_fields(with_series: bool) -> Vec<Field> {
    let field = |name: &str, kind, multiple, show| Field { name: name.to_owned(), kind, multiple, show };
    let mut fields = vec![
        field(TITLE_FIELD, FieldType::Text, false, Show::Title),
        field(AUTHOR_FIELD, FieldType::Text, true, Show::Detail),
        field(SHELF_FIELD, FieldType::Text, true, Show::None),
    ];
    if with_series {
        fields.push(field(SERIES_FIELD, FieldType::Text, false, Show::Detail));
        fields.push(field(NUMBER_FIELD, FieldType::Number, false, Show::Detail));
    }
    fields
}

/// 書目缺的欄位加上；同名的欄位型別或單複數不同時拒絕（不改使用者定義的欄位）
fn add_fields(catalog: &mut Catalog, wanted: Vec<Field>) -> Outcome<Vec<String>> {
    let mut added = Vec::new();
    for field in wanted {
        match catalog.field(&field.name) {
            Some(existing) if existing.kind != field.kind || (field.multiple && !existing.multiple) => {
                return Err(Problem::Refused(format!(
                    "Zen 書目已經有「{}」欄位，但型別或能不能多個值跟搬移需要的不同；請先改名或修改這個欄位。",
                    field.name
                )));
            }
            Some(_) => {}
            None => {
                added.push(field.name.clone());
                catalog.fields.push(field);
            }
        }
    }
    Ok(added)
}

/// 放在 Zen 書檔資料夾的哪裡：`Books/` 底下的保留資料夾結構，其他（例如 Google Drive 下載的）放最上層
fn target_for(relative: &str) -> String {
    let parts = posix_parts(relative);
    match parts.split_first() {
        Some((first, rest)) if *first == BOOKS_DIR && !rest.is_empty() => rest.join("/"),
        _ => parts.last().copied().unwrap_or_default().to_owned(),
    }
}

/// 檔名已被用掉時加「 (2)」「 (3)」…（加在副檔名前）
fn unique_target(wanted: &str, taken: &BTreeSet<String>) -> String {
    if !taken.contains(wanted) {
        return wanted.to_owned();
    }
    let (stem, suffix) = wanted.rfind('.').map_or((wanted, ""), |dot| wanted.split_at(dot));
    (2..=taken.len() + 2)
        .map(|number| format!("{stem} ({number}){suffix}"))
        .find(|candidate| !taken.contains(candidate))
        .unwrap_or_default()
}

fn text(value: &str) -> Vec<Value> {
    if value.is_empty() { Vec::new() } else { vec![Value::Text(value.to_owned())] }
}

fn values_of(book: &KoboBook, with_series: bool) -> Vec<(&'static str, Vec<Value>)> {
    let title = if book.title.is_empty() { book_stem(&book.relative).to_owned() } else { book.title.clone() };
    let mut shelves = book.shelves.clone();
    shelves.sort_by(|first, second| natural_order(first, second));
    let mut values = vec![
        (TITLE_FIELD, text(&title)),
        (AUTHOR_FIELD, text(&book.author)),
        (SHELF_FIELD, shelves.into_iter().map(Value::Text).collect()),
    ];
    if with_series {
        values.push((SERIES_FIELD, text(&book.series)));
        values.push((NUMBER_FIELD, book.series_number.map(Value::Number).into_iter().collect()));
    }
    values
}

/// Zen 書檔資料夾裡已有的檔：(相對路徑, 識別碼)
pub type Existing = Vec<(String, String)>;

/// 算出搬移計畫。`existing` 是 Zen 書檔資料夾裡已有的檔，`now` 是加入時間（Unix 秒）
pub fn plan(volume: &Path, kobo: &KoboLibrary, loaded: &Catalog, existing: &Existing, now: u64) -> Outcome<Plan> {
    let layout = Layout::of(volume);
    let mut catalog = loaded.clone();
    let with_series = kobo.books.iter().any(|book| !book.series.is_empty());
    let new_fields = add_fields(&mut catalog, wanted_fields(with_series))?;
    let mut taken: BTreeSet<String> = existing.iter().map(|(path, _)| path.clone()).collect();
    taken.extend(catalog.books.iter().map(|entry| entry.file.clone()));
    let mut ids: BTreeSet<String> = catalog.books.iter().map(|entry| entry.id.clone()).collect();
    let (mut copies, mut adopted, mut skipped) = (Vec::new(), Vec::new(), Vec::new());
    for book in &kobo.books {
        let source = volume.join(&book.relative);
        if book.relative.is_empty() || source.starts_with(&layout.data) {
            continue;
        }
        if !is_book(Path::new(&book.relative)) {
            skipped.push((book.relative.clone(), "Zen 只讀 EPUB 與 PDF".to_owned()));
            continue;
        }
        let (Ok(metadata), Ok(id)) = (source.metadata(), identity::of_file(&source)) else {
            skipped.push((book.relative.clone(), "Kobo 上找不到這個檔".to_owned()));
            continue;
        };
        if !ids.insert(id.clone()) {
            skipped.push((book.relative.clone(), "已經在 Zen 書庫".to_owned()));
            continue;
        }
        let file = if let Some((path, _)) = existing.iter().find(|(_, existing_id)| *existing_id == id) {
            adopted.push(path.clone());
            path.clone()
        } else {
            let target = unique_target(&target_for(&book.relative), &taken);
            taken.insert(target.clone());
            copies.push(Copy { from: book.relative.clone(), source, target: target.clone(), size: metadata.len() });
            target
        };
        let values = values_of(book, with_series)
            .into_iter()
            .filter(|(_, values)| !values.is_empty())
            .map(|(name, values)| (name.to_owned(), values))
            .collect();
        catalog.books.push(Entry { id, file, added: now, values });
    }
    catalog.check().map_err(|reason| Problem::Fatal(format!("搬移後的書目不一致：{reason}")))?;
    Ok(Plan { copies, adopted, skipped, new_fields, catalog, shelves: kobo.shelves.clone() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn targets_keep_the_books_folders_and_avoid_collisions() {
        assert_eq!(target_for("Books/小說/甲.epub"), "小說/甲.epub");
        assert_eq!(target_for("Books/甲.pdf"), "甲.pdf");
        assert_eq!(target_for(".kobo/google_drive/講義.pdf"), "講義.pdf");
        let taken: BTreeSet<String> = ["甲.pdf".to_owned(), "甲 (2).pdf".to_owned()].into();
        assert_eq!(unique_target("甲.pdf", &taken), "甲 (3).pdf");
        assert_eq!(unique_target("乙.pdf", &taken), "乙.pdf");
    }
}
