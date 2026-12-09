//! 自訂欄位的增刪改（純函式，改的是記憶體裡的書目）：回傳給人看的變更說明，失敗回傳原因、書目不變。

use crate::zen::catalog::{Catalog, Field, FieldType, Show, Value};

/// 欄位的修改（沒給的不變）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Change {
    pub kind: Option<FieldType>,
    pub multiple: Option<bool>,
    pub show: Option<Show>,
    /// 能不能用來篩選
    pub filter: Option<bool>,
    /// 移到第幾個（從 1 開始）
    pub position: Option<usize>,
}

pub const fn type_label(kind: FieldType) -> &'static str {
    match kind {
        FieldType::Text => "文字",
        FieldType::Number => "數字",
    }
}

pub const fn show_label(show: Show) -> &'static str {
    match show {
        Show::Title => "當書名",
        Show::Detail => "小字",
        Show::None => "不顯示",
    }
}

/// 一行說明：「作者（文字、可多個、小字）」
pub fn describe(field: &Field) -> String {
    let multiple = if field.multiple { "可多個" } else { "單一" };
    let filter = if field.filter { "" } else { "、不篩選" };
    format!("{}（{}、{multiple}、{}{filter}）", field.name, type_label(field.kind), show_label(field.show))
}

fn index_of(catalog: &Catalog, name: &str) -> Result<usize, String> {
    catalog.fields.iter().position(|field| field.name == name).ok_or_else(|| format!("沒有「{name}」這個欄位"))
}

fn valid_name(catalog: &Catalog, name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("欄位名稱不能空白".to_owned());
    }
    if catalog.field(name).is_some() {
        return Err(format!("已經有「{name}」這個欄位"));
    }
    Ok(name.to_owned())
}

pub fn add(catalog: &mut Catalog, mut field: Field) -> Result<String, String> {
    field.name = valid_name(catalog, &field.name)?;
    let line = format!("新增欄位 {}", describe(&field));
    catalog.fields.push(field);
    Ok(line)
}

pub fn rename(catalog: &mut Catalog, from: &str, to: &str) -> Result<String, String> {
    let index = index_of(catalog, from)?;
    let to = valid_name(catalog, to)?;
    if let Some(field) = catalog.fields.get_mut(index) {
        field.name.clone_from(&to);
    }
    for book in &mut catalog.books {
        if let Some(values) = book.values.remove(from) {
            book.values.insert(to.clone(), values);
        }
    }
    Ok(format!("欄位「{from}」改名成「{to}」"))
}

pub fn delete(catalog: &mut Catalog, name: &str) -> Result<String, String> {
    let index = index_of(catalog, name)?;
    catalog.fields.remove(index);
    let cleared = catalog.books.iter_mut().filter_map(|book| book.values.remove(name)).count();
    Ok(format!("刪除欄位「{name}」（{cleared} 本書有值，一起刪掉）"))
}

/// 文字轉數字：每個值都要是數字
fn to_number(value: &Value) -> Option<Value> {
    match value {
        Value::Number(_) => Some(value.clone()),
        Value::Text(text) => text.trim().parse::<f64>().ok().filter(|number| number.is_finite()).map(Value::Number),
    }
}

/// 改型別、單複數、顯示方式、能不能篩選或順序；值轉不過去（文字不是數字、單一值的欄位有好幾個值）時整個不改
pub fn change(catalog: &mut Catalog, name: &str, change: Change) -> Result<Vec<String>, String> {
    let index = index_of(catalog, name)?;
    let Some(field) = catalog.fields.get(index).cloned() else { return Err(format!("沒有「{name}」這個欄位")) };
    let mut lines = Vec::new();
    let mut books = catalog.books.clone();
    if let Some(kind) = change.kind.filter(|kind| *kind != field.kind) {
        let mut failed = Vec::new();
        for book in &mut books {
            let Some(values) = book.values.get_mut(name) else { continue };
            let converted: Option<Vec<Value>> = match kind {
                FieldType::Number => values.iter().map(to_number).collect(),
                FieldType::Text => Some(values.iter().map(|value| Value::Text(value.to_string())).collect()),
            };
            match converted {
                Some(converted) => *values = converted,
                None => failed.push(book.file.clone()),
            }
        }
        if !failed.is_empty() {
            return Err(format!("這些書的「{name}」不是數字，不能改成數字欄位：{}", failed.join("、")));
        }
        lines.push(format!("「{name}」改成{}欄位", type_label(kind)));
    }
    if change.multiple == Some(false) && field.multiple {
        let crowded: Vec<String> = books
            .iter()
            .filter(|book| book.values.get(name).is_some_and(|values| values.len() > 1))
            .map(|book| book.file.clone())
            .collect();
        if !crowded.is_empty() {
            return Err(format!("這些書的「{name}」有好幾個值，不能改成單一值：{}", crowded.join("、")));
        }
    }
    let mut updated = field.clone();
    updated.kind = change.kind.unwrap_or(field.kind);
    updated.multiple = change.multiple.unwrap_or(field.multiple);
    updated.show = change.show.unwrap_or(field.show);
    updated.filter = change.filter.unwrap_or(field.filter);
    if updated.multiple != field.multiple {
        lines.push(format!("「{name}」改成{}", if updated.multiple { "可多個值" } else { "單一值" }));
    }
    if updated.show != field.show {
        lines.push(format!("「{name}」改成{}", show_label(updated.show)));
    }
    if updated.filter != field.filter {
        lines.push(format!("「{name}」改成{}", if updated.filter { "可以篩選" } else { "不列在篩選裡" }));
    }
    let mut fields = catalog.fields.clone();
    fields.remove(index);
    let position = change.position.map_or(index, |position| position.saturating_sub(1).min(fields.len()));
    if position != index {
        lines.push(format!("「{name}」移到第 {} 個", position + 1));
    }
    fields.insert(position, updated);
    if lines.is_empty() {
        return Err(format!("「{name}」沒有要改的地方"));
    }
    catalog.fields = fields;
    catalog.books = books;
    Ok(lines)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::zen::catalog::Entry;

    fn catalog() -> Catalog {
        let field = |name: &str, multiple| Field {
            name: name.to_owned(),
            kind: FieldType::Text,
            multiple,
            show: Show::None,
            filter: true,
        };
        let text = |value: &str| Value::Text(value.to_owned());
        let book = |file: &str, values: Vec<(&str, Vec<Value>)>| Entry {
            id: file.to_owned(),
            file: file.to_owned(),
            added: 0,
            values: values.into_iter().map(|(name, values)| (name.to_owned(), values)).collect::<BTreeMap<_, _>>(),
        };
        Catalog {
            version: 1,
            fields: vec![field("書名", false), field("集數", false), field("書櫃", true)],
            books: vec![
                book("a.epub", vec![("集數", vec![text(" 3 ")]), ("書櫃", vec![text("甲"), text("乙")])]),
                book("b.epub", vec![("集數", vec![text("上")]), ("書櫃", vec![text("甲")])]),
            ],
        }
    }

    #[test]
    fn add_rename_delete() {
        let mut catalog = catalog();
        let field = Field {
            name: " 作者 ".to_owned(),
            kind: FieldType::Text,
            multiple: true,
            show: Show::Detail,
            filter: true,
        };
        assert_eq!(add(&mut catalog, field.clone()).unwrap(), "新增欄位 作者（文字、可多個、小字）");
        assert!(add(&mut catalog, field).is_err(), "重複");
        assert_eq!(rename(&mut catalog, "書櫃", "分類").unwrap(), "欄位「書櫃」改名成「分類」");
        assert_eq!(catalog.books[0].values["分類"].len(), 2);
        assert!(rename(&mut catalog, "沒有", "x").is_err());
        assert_eq!(delete(&mut catalog, "分類").unwrap(), "刪除欄位「分類」（2 本書有值，一起刪掉）");
        assert_eq!(catalog.check(), Ok(()));
    }

    #[test]
    fn fields_can_be_left_out_of_filters() {
        let mut catalog = catalog();
        let off = Change { filter: Some(false), ..Change::default() };
        assert_eq!(change(&mut catalog, "書櫃", off).unwrap(), ["「書櫃」改成不列在篩選裡"]);
        assert!(describe(catalog.field("書櫃").unwrap()).ends_with("、不篩選）"));
        assert!(change(&mut catalog, "書櫃", off).is_err(), "沒有要改的");
        let old: Field = serde_json::from_str(r#"{"name": "書名", "type": "text"}"#).unwrap();
        assert!(old.filter, "舊的書目沒寫 filter：可以篩選");
    }

    #[test]
    fn retyping_converts_or_refuses_without_changes() {
        let mut catalog = catalog();
        let number = Change { kind: Some(FieldType::Number), ..Change::default() };
        let refused = change(&mut catalog, "集數", number).unwrap_err();
        assert!(refused.contains("b.epub"), "{refused}");
        assert_eq!(catalog, self::catalog(), "失敗時不改");
        catalog.books[1].values.remove("集數");
        change(&mut catalog, "集數", number).unwrap();
        assert_eq!(catalog.books[0].values["集數"], [Value::Number(3.0)]);
        assert!(change(&mut catalog, "書櫃", Change { multiple: Some(false), ..Change::default() }).is_err());
        let moved =
            change(&mut catalog, "書櫃", Change { position: Some(1), show: Some(Show::Detail), ..Change::default() });
        assert_eq!(moved.unwrap(), ["「書櫃」改成小字", "「書櫃」移到第 1 個"]);
        assert_eq!(catalog.fields[0].name, "書櫃");
        assert!(change(&mut catalog, "書櫃", Change::default()).is_err(), "沒有要改的");
        assert_eq!(catalog.check(), Ok(()));
    }
}
