//! 書庫的排序與篩選，跟 Zen 的書庫頁一樣：依書名、最近閱讀、加入時間、檔名或任一個欄位排序，可反向；
//! 篩選是每個欄位勾幾個值，同一個欄位符合任一個（OR）、不同欄位都要符合（AND）；空字串 [`UNSET`] 代表「沒有值的書」
//! （跟 Zen 的 `settings.toml` `[filter]` 一樣）。
//! 欄位排序時數字照大小、文字照自然順序，多個值用第一個；沒有值的書不論正反都排最後。

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

use super::{Listed, Session};
use crate::device::natural::natural_order;
use crate::zen::catalog::{FieldType, Value};

/// 依什麼排序
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum SortBy {
    /// 書名的自然順序
    #[default]
    Title,
    /// 在 Zen 裡最近打開的在前（沒打開過的依加入時間排在後面）
    Recent,
    /// 最新加入的在前
    Added,
    /// 檔名（含資料夾）
    File,
    /// 一個欄位
    Field(String),
}

impl SortBy {
    /// 給人看的名稱
    #[must_use]
    pub fn label(&self) -> &str {
        match self {
            Self::Title => "書名",
            Self::Recent => "最近閱讀",
            Self::Added => "加入時間",
            Self::File => "檔名",
            Self::Field(name) => name,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Sort {
    pub by: SortBy,
    pub descending: bool,
}

/// 篩選條件裡代表「這個欄位沒有值」的值
pub const UNSET: &str = "";
/// 「沒有值」在畫面上的寫法
pub const UNSET_LABEL: &str = "（未設定）";

/// 篩選值給人看的寫法（[`UNSET`] 是「（未設定）」）
#[must_use]
pub fn value_label(value: &str) -> &str {
    if value == UNSET { UNSET_LABEL } else { value }
}

/// 每個欄位勾選的值（照顯示的寫法，數字也是文字；[`UNSET`] 是沒有值）；沒有勾選的欄位不放
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Filter {
    chosen: BTreeMap<String, BTreeSet<String>>,
}

impl Filter {
    #[must_use]
    pub fn has(&self, field: &str, value: &str) -> bool {
        self.chosen.get(field).is_some_and(|values| values.contains(value))
    }

    /// 勾選或取消一個值
    pub fn toggle(&mut self, field: &str, value: &str) {
        let values = self.chosen.entry(field.to_owned()).or_default();
        if !values.remove(value) {
            values.insert(value.to_owned());
        }
        if values.is_empty() {
            self.chosen.remove(field);
        }
    }

    /// 不篩這個欄位
    pub fn clear_field(&mut self, field: &str) {
        self.chosen.remove(field);
    }

    pub fn clear(&mut self) {
        self.chosen.clear();
    }

    /// 有勾選的欄位與值，依欄位名稱
    pub fn chosen(&self) -> impl Iterator<Item = (&str, Vec<&str>)> {
        self.chosen.iter().map(|(field, values)| (field.as_str(), values.iter().map(String::as_str).collect()))
    }

    /// 只留還存在的欄位（欄位改名或刪掉後）
    pub fn retain_fields(&mut self, session: &Session) {
        self.chosen.retain(|field, _| session.catalog.fields.iter().any(|known| known.name == *field && known.filter));
    }

    /// 每個有勾選的欄位，這本書都有一個值是勾選的（勾了「未設定」時，沒有值的書也算）
    #[must_use]
    pub fn matches(&self, book: &Listed) -> bool {
        self.chosen.iter().all(|(field, chosen)| {
            book.values.get(field).filter(|values| !values.is_empty()).map_or_else(
                || chosen.contains(UNSET),
                |values| values.iter().any(|value| chosen.contains(&value.to_string())),
            )
        })
    }
}

/// 比較兩個值：數字照大小，文字照自然順序，數字排在文字前面
fn compare(first: &Value, second: &Value) -> Ordering {
    match (first, second) {
        (Value::Number(first), Value::Number(second)) => first.total_cmp(second),
        (Value::Text(first), Value::Text(second)) => natural_order(first, second),
        (Value::Number(_), Value::Text(_)) => Ordering::Less,
        (Value::Text(_), Value::Number(_)) => Ordering::Greater,
    }
}

fn by_title(first: &Listed, second: &Listed) -> Ordering {
    natural_order(&first.title, &second.title).then_with(|| first.file.cmp(&second.file))
}

/// 篩選後依 `sort` 排好（`books` 通常是 `Session::books`）
#[must_use]
pub fn arrange(session: &Session, books: Vec<Listed>, sort: &Sort, filter: &Filter) -> Vec<Listed> {
    let mut books: Vec<Listed> = books.into_iter().filter(|book| filter.matches(book)).collect();
    let opened = |book: &Listed| session.opened.get(&book.id).copied().unwrap_or(0);
    let direction = |ordering: Ordering| if sort.descending { ordering.reverse() } else { ordering };
    books.sort_by(|first, second| match &sort.by {
        SortBy::Title => direction(by_title(first, second)),
        SortBy::Recent => direction(opened(second).cmp(&opened(first)).then_with(|| second.added.cmp(&first.added)))
            .then_with(|| by_title(first, second)),
        SortBy::Added => direction(second.added.cmp(&first.added)).then_with(|| by_title(first, second)),
        SortBy::File => direction(first.file.cmp(&second.file)),
        SortBy::Field(field) => {
            let value = |book: &Listed| book.values.get(field).and_then(|values| values.first().cloned());
            match (value(first), value(second)) {
                (Some(first_value), Some(second_value)) => {
                    direction(compare(&first_value, &second_value)).then_with(|| by_title(first, second))
                }
                (Some(_), None) => Ordering::Less,
                (None, Some(_)) => Ordering::Greater,
                (None, None) => by_title(first, second),
            }
        }
    });
    books
}

/// 可以排序的方式：書名、最近閱讀、加入時間、檔名，然後是每個欄位
#[must_use]
pub fn sort_choices(session: &Session) -> Vec<SortBy> {
    [SortBy::Title, SortBy::Recent, SortBy::Added, SortBy::File]
        .into_iter()
        .chain(session.catalog.fields.iter().map(|field| SortBy::Field(field.name.clone())))
        .collect()
}

/// 某個欄位的篩選選項與各有幾本：最前面是 [`UNSET`]（沒有值的書，沒有這種書時不列），
/// 接著是出現過的值；數字欄位照大小，文字照自然順序
#[must_use]
pub fn values_of(session: &Session, field: &str) -> Vec<(String, usize)> {
    filter_options(session, &session.books(), field)
}

fn filter_options(session: &Session, books: &[Listed], field: &str) -> Vec<(String, usize)> {
    let unset = books.iter().filter(|book| book.values.get(field).is_none_or(Vec::is_empty)).count();
    let mut options: Vec<(String, usize)> = Vec::new();
    if unset > 0 {
        options.push((UNSET.to_owned(), unset));
    }
    options.extend(present_values(session, books, field));
    options
}

/// 書庫裡這個欄位已經有的值與各有幾本（篩選的選項、側欄可點選的值）
#[must_use]
pub fn present_values(session: &Session, books: &[Listed], field: &str) -> Vec<(String, usize)> {
    let mut counts: BTreeMap<String, (Value, usize)> = BTreeMap::new();
    for value in books.iter().filter_map(|book| book.values.get(field)).flatten() {
        counts.entry(value.to_string()).or_insert_with(|| (value.clone(), 0)).1 += 1;
    }
    let number = session.catalog.fields.iter().any(|known| known.name == field && known.kind == FieldType::Number);
    let mut values: Vec<(Value, String, usize)> =
        counts.into_iter().map(|(text, (value, count))| (value, text, count)).collect();
    values.sort_by(
        |first, second| {
            if number { compare(&first.0, &second.0) } else { natural_order(&first.1, &second.1) }
        },
    );
    values.into_iter().map(|(_, text, count)| (text, count)).collect()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::zen::catalog::{Catalog, Field, Show};
    use crate::zen::layout::Layout;

    fn book(file: &str, added: u64, values: &[(&str, Value)]) -> Listed {
        let mut map: BTreeMap<String, Vec<Value>> = BTreeMap::new();
        for (field, value) in values {
            map.entry((*field).to_owned()).or_default().push(value.clone());
        }
        Listed {
            file: file.to_owned(),
            id: file.to_owned(),
            title: file.trim_end_matches(".epub").to_owned(),
            values: map,
            added,
            cataloged: true,
        }
    }

    fn session(opened: &[(&str, u64)]) -> Session {
        let field = |name: &str, kind| Field { name: name.to_owned(), kind, show: Show::None, filter: true };
        Session {
            layout: Layout::of(&PathBuf::from("/nowhere")),
            catalog: Catalog {
                fields: vec![field("書櫃", FieldType::Tag), field("集數", FieldType::Number)],
                ..Catalog::default()
            },
            seen: None,
            files: Vec::new(),
            opened: opened.iter().map(|(id, time)| ((*id).to_owned(), *time)).collect(),
        }
    }

    fn files(books: &[Listed]) -> Vec<&str> {
        books.iter().map(|book| book.file.as_str()).collect()
    }

    fn books() -> Vec<Listed> {
        let text = |text: &str| Value::Text(text.to_owned());
        vec![
            book("乙.epub", 30, &[("書櫃", text("小說")), ("集數", Value::Number(10.0))]),
            book("甲.epub", 10, &[("書櫃", text("小說")), ("書櫃", text("長篇")), ("集數", Value::Number(2.0))]),
            book("丙.epub", 20, &[("書櫃", text("講義"))]),
        ]
    }

    #[test]
    fn sorts_like_zen_and_keeps_missing_values_last() {
        let session = session(&[("丙.epub", 500), ("甲.epub", 100)]);
        let arranged = |by: SortBy, descending| {
            arrange(&session, books(), &Sort { by, descending }, &Filter::default())
                .into_iter()
                .map(|b| b.file)
                .collect::<Vec<_>>()
        };
        assert_eq!(arranged(SortBy::Recent, false), ["丙.epub", "甲.epub", "乙.epub"], "沒打開過的排後面");
        assert_eq!(arranged(SortBy::Added, false), ["乙.epub", "丙.epub", "甲.epub"], "最新加入的在前");
        assert_eq!(
            arranged(SortBy::Field("集數".to_owned()), false),
            ["甲.epub", "乙.epub", "丙.epub"],
            "2 < 10，數字照大小"
        );
        assert_eq!(
            arranged(SortBy::Field("集數".to_owned()), true),
            ["乙.epub", "甲.epub", "丙.epub"],
            "反向時沒有值的仍在最後"
        );
    }

    #[test]
    fn filter_is_or_within_a_field_and_and_across_fields() {
        let session = session(&[]);
        let mut filter = Filter::default();
        filter.toggle("書櫃", "長篇");
        filter.toggle("書櫃", "講義");
        let shown = arrange(&session, books(), &Sort::default(), &filter);
        assert_eq!(files(&shown), ["丙.epub", "甲.epub"], "同一個欄位符合任一個");
        filter.toggle("集數", "2");
        assert_eq!(files(&arrange(&session, books(), &Sort::default(), &filter)), ["甲.epub"], "不同欄位都要符合");
        filter.toggle("集數", "2");
        assert!(!filter.has("集數", "2"));
        assert_eq!(filter.chosen().count(), 1, "取消最後一個值時拿掉整個欄位");
    }

    #[test]
    fn unset_matches_books_without_a_value() {
        let session = session(&[]);
        let mut filter = Filter::default();
        filter.toggle("集數", UNSET);
        assert_eq!(files(&arrange(&session, books(), &Sort::default(), &filter)), ["丙.epub"], "只有未設定");
        filter.toggle("集數", "2");
        let shown = arrange(&session, books(), &Sort::default(), &filter);
        assert_eq!(files(&shown), ["丙.epub", "甲.epub"], "未設定或 2（OR）");
        filter.toggle("書櫃", "小說");
        assert_eq!(files(&arrange(&session, books(), &Sort::default(), &filter)), ["甲.epub"], "跨欄位 AND");
        assert_eq!(value_label(UNSET), "（未設定）");
    }

    #[test]
    fn fields_turned_off_drop_their_conditions() {
        let mut session = session(&[]);
        let mut filter = Filter::default();
        filter.toggle("書櫃", "小說");
        filter.toggle("集數", UNSET);
        session.catalog.fields[0].filter = false;
        filter.retain_fields(&session);
        assert_eq!(filter.chosen().map(|(field, _)| field).collect::<Vec<_>>(), ["集數"], "不可篩選的條件拿掉");
    }

    #[test]
    fn options_start_with_unset_only_when_some_book_lacks_a_value() {
        let session = session(&[]);
        let options = filter_options(&session, &books(), "集數");
        assert_eq!(options, [(UNSET.to_owned(), 1), ("2".to_owned(), 1), ("10".to_owned(), 1)]);
        let shelves = filter_options(&session, &books(), "書櫃");
        assert_eq!(shelves.first(), Some(&("小說".to_owned(), 2)), "每本都有值：不列未設定");
    }
}
