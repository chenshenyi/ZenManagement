//! 書庫頁的批次編輯（勾選兩本以上）：每個欄位選怎麼改、給值，一次寫入（同命令列的 `set-batch`）。

use std::rc::Rc;
use std::sync::Arc;

use slint::Model as _;

use super::library::chips;
use super::{hint_of, join_values, model, split_values};
use crate::actions::library::{BatchChange, Edit, edit};
use crate::gui::shell::{Gui, State};
use crate::gui::ui::{BatchRow, DialogKind};
use crate::library::values::Mode;
use crate::zen::catalog::{Field, Value};

/// 每列的 mode（跟 `ui/batch.slint` 一致）
const KEEP: i32 = 0;
const SET: i32 = 1;
const ADD: i32 = 2;
const REMOVE: i32 = 3;
const CLEAR: i32 = 4;

const MIXED: &str = "（多個值）";
const EMPTY: &str = "（空）";

/// 勾選的書在這個欄位的值：都一樣時是那個值，不一樣時是「（多個值）」
fn current(state: &State, field: &Field) -> String {
    let Some(session) = &state.session else {
        return String::new();
    };
    let mut seen: Option<Vec<Value>> = None;
    for book in session.books().into_iter().filter(|book| state.checked.contains(&book.id)) {
        let values = book.values.get(&field.name).cloned().unwrap_or_default();
        match &seen {
            None => seen = Some(values),
            Some(first) if *first != values => return MIXED.to_owned(),
            Some(_) => {}
        }
    }
    match seen {
        Some(values) if !values.is_empty() => join_values(&values),
        _ => EMPTY.to_owned(),
    }
}

fn hint(field: &Field) -> String {
    hint_of(field)
}

/// 更新每個欄位「目前的值」；`keep` 時保留已經選的改法與輸入的值（勾選別的書時不清掉）
pub fn load(gui: &Rc<Gui>, keep: bool) {
    let state = gui.state.borrow();
    let previous = gui.globals().get_batch_values();
    let fields = state.session.as_ref().map_or_else(Vec::new, |session| session.catalog.fields.clone());
    let rows: Vec<BatchRow> = fields
        .iter()
        .map(|field| {
            let kept = keep.then(|| previous.iter().find(|row| row.field.as_str() == field.name)).flatten();
            let (chips, choices) = state.session.as_ref().map_or_else(
                || (model(Vec::new()), model(Vec::new())),
                |session| chips::rows(session, &field.name, &chips::shared_values(&state, &field.name)),
            );
            BatchRow {
                chips,
                choices,
                field: field.name.as_str().into(),
                multiple: field.multiple(),
                mode: kept.as_ref().map_or(KEEP, |row| row.mode),
                text: kept.map_or_default(|row| row.text),
                hint: hint(field).into(),
                current: current(&state, field).into(),
            }
        })
        .collect();
    drop(state);
    gui.globals().set_batch_values(model(rows));
}

/// 每列的改法 → 要送出的改動；沒給值的「設定為／加上／拿掉」是錯誤
fn changes(rows: &[BatchRow]) -> Result<Vec<BatchChange>, String> {
    let mut changes = Vec::new();
    for row in rows {
        let field = row.field.to_string();
        let values = split_values(&row.text, row.multiple);
        let mode = match row.mode {
            SET => Mode::Replace,
            ADD => Mode::Add,
            REMOVE => Mode::Remove,
            CLEAR => {
                changes.push(BatchChange { field, mode: Mode::Replace, values: Vec::new() });
                continue;
            }
            _ => continue,
        };
        if values.is_empty() {
            return Err(format!("「{field}」選了要改，但沒有填值（要清空請選「清空」）。"));
        }
        changes.push(BatchChange { field, mode, values });
    }
    Ok(changes)
}

pub fn save(gui: &Rc<Gui>) {
    const TITLE: &str = "批次編輯";
    let rows: Vec<BatchRow> = gui.globals().get_batch_values().iter().collect();
    let changes = match changes(&rows) {
        Ok(changes) if changes.is_empty() => {
            gui.show(DialogKind::Result, TITLE, &["每個欄位都是「不改」。".to_owned()]);
            return;
        }
        Ok(changes) => changes,
        Err(reason) => {
            gui.show_error(TITLE, &reason);
            return;
        }
    };
    let state = gui.state.borrow();
    let books: Vec<String> = state.checked.iter().cloned().collect();
    let volume = state.volume.clone();
    drop(state);
    let change = Edit::SetBatch { books, changes };
    gui.propose(TITLE, "套用", false, Arc::new(move |apply| edit(&volume, &change, apply)));
}

#[cfg(test)]
mod tests {
    use slint::SharedString;

    use super::*;

    fn row(field: &str, multiple: bool, mode: i32, text: &str) -> BatchRow {
        BatchRow {
            field: field.into(),
            multiple,
            mode,
            text: text.into(),
            hint: SharedString::default(),
            current: SharedString::default(),
            chips: model(Vec::new()),
            choices: model(Vec::new()),
        }
    }

    #[test]
    fn rows_become_changes() {
        let rows = [
            row("書櫃", true, ADD, "小說、長篇"),
            row("作者", false, KEEP, "不送"),
            row("集數", false, CLEAR, "1"),
            row("系列", false, SET, "某系列"),
        ];
        let sent = changes(&rows).unwrap();
        assert_eq!(sent.len(), 3);
        assert_eq!(
            sent[0],
            BatchChange {
                field: "書櫃".to_owned(),
                mode: Mode::Add,
                values: vec!["小說".to_owned(), "長篇".to_owned()]
            }
        );
        assert_eq!(sent[1], BatchChange { field: "集數".to_owned(), mode: Mode::Replace, values: Vec::new() });
        assert!(changes(&[row("書櫃", true, REMOVE, " ")]).unwrap_err().contains("沒有填值"));
    }
}
