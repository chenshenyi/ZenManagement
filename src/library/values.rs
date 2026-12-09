//! 設定一本書某個欄位的值（純函式）：取代、加上或拿掉；數字欄位只收數字，單一值的欄位最多一個值。

use crate::zen::catalog::{Catalog, FieldType, Value};

/// 怎麼改
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// 換成給的值（沒給值就是清空）
    Replace,
    /// 加上（已有的不重複加）
    Add,
    /// 拿掉
    Remove,
}

fn parse(kind: FieldType, raw: &str) -> Result<Value, String> {
    let text = raw.trim();
    match kind {
        FieldType::Text if text.is_empty() => Err("值不能空白".to_owned()),
        FieldType::Text => Ok(Value::Text(text.to_owned())),
        FieldType::Number => text
            .parse::<f64>()
            .ok()
            .filter(|number| number.is_finite())
            .map(Value::Number)
            .ok_or_else(|| format!("「{raw}」不是數字")),
    }
}

fn shown(values: &[Value]) -> String {
    if values.is_empty() {
        "（空）".to_owned()
    } else {
        values.iter().map(ToString::to_string).collect::<Vec<_>>().join("、")
    }
}

/// 改第 `book` 本書的 `field`；回傳「書：欄位 舊 → 新」，沒有變化時是錯誤
pub fn set(catalog: &mut Catalog, book: usize, field: &str, mode: Mode, raw: &[String]) -> Result<String, String> {
    change(catalog, book, field, mode, raw)?.ok_or_else(|| {
        let entry = catalog.books.get(book);
        let before = entry.and_then(|entry| entry.values.get(field)).map_or_else(Vec::new, Clone::clone);
        let file = entry.map_or_default(|entry| entry.file.as_str());
        format!("{file} 的「{field}」已經是 {}，沒有要改的", shown(&before))
    })
}

/// 同 [`set`]，但沒有變化時回傳 `None`（批次編輯：已經是這個值的書略過）
pub fn change(
    catalog: &mut Catalog,
    book: usize,
    field: &str,
    mode: Mode,
    raw: &[String],
) -> Result<Option<String>, String> {
    let definition = catalog.field(field).cloned().ok_or_else(|| format!("沒有「{field}」這個欄位"))?;
    let given = raw.iter().map(|text| parse(definition.kind, text)).collect::<Result<Vec<Value>, String>>()?;
    let entry = catalog.books.get_mut(book).ok_or_else(|| "找不到這本書".to_owned())?;
    let before = entry.values.get(field).cloned().unwrap_or_default();
    let mut after = match mode {
        Mode::Replace => Vec::new(),
        Mode::Add | Mode::Remove => before.clone(),
    };
    match mode {
        Mode::Replace | Mode::Add => {
            for value in given {
                if !after.contains(&value) {
                    after.push(value);
                }
            }
        }
        Mode::Remove => after.retain(|value| !given.contains(value)),
    }
    if !definition.multiple && after.len() > 1 {
        let reason = if before.is_empty() {
            format!("「{field}」是單一值的欄位，只能有一個值")
        } else {
            format!("「{field}」是單一值的欄位，只能有一個值（{} 已經有 {}）", entry.file, shown(&before))
        };
        return Err(reason);
    }
    if after == before {
        return Ok(None);
    }
    let line = format!("{}：{field} {} → {}", entry.file, shown(&before), shown(&after));
    if after.is_empty() {
        entry.values.remove(field);
    } else {
        entry.values.insert(field.to_owned(), after);
    }
    Ok(Some(line))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::zen::catalog::{Entry, Field, Show};

    fn catalog() -> Catalog {
        let field = |name: &str, kind, multiple| Field {
            name: name.to_owned(),
            kind,
            multiple,
            show: Show::None,
            filter: true,
        };
        Catalog {
            version: 1,
            fields: vec![field("書櫃", FieldType::Text, true), field("集數", FieldType::Number, false)],
            books: vec![Entry { id: "1".to_owned(), file: "a.pdf".to_owned(), added: 0, values: BTreeMap::new() }],
        }
    }

    fn strings(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    #[test]
    fn replace_add_remove() {
        let mut catalog = catalog();
        assert_eq!(
            set(&mut catalog, 0, "書櫃", Mode::Add, &strings(&["甲", "乙"])).unwrap(),
            "a.pdf：書櫃 （空） → 甲、乙"
        );
        assert_eq!(set(&mut catalog, 0, "書櫃", Mode::Remove, &strings(&["甲"])).unwrap(), "a.pdf：書櫃 甲、乙 → 乙");
        assert!(set(&mut catalog, 0, "書櫃", Mode::Add, &strings(&["乙"])).is_err(), "沒有變化");
        assert_eq!(
            set(&mut catalog, 0, "集數", Mode::Replace, &strings(&["2.5"])).unwrap(),
            "a.pdf：集數 （空） → 2.5"
        );
        assert!(set(&mut catalog, 0, "集數", Mode::Replace, &strings(&["二"])).is_err());
        assert!(set(&mut catalog, 0, "集數", Mode::Add, &strings(&["3"])).is_err(), "單一值");
        set(&mut catalog, 0, "書櫃", Mode::Replace, &[]).unwrap();
        assert!(!catalog.books[0].values.contains_key("書櫃"), "清空就不寫");
        assert_eq!(catalog.check(), Ok(()));
    }
}
