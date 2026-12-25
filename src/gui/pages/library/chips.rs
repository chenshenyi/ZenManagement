//! 側欄的標籤式編輯（可篩選的欄位）。
//! - 單本：書庫裡這個欄位所有的值放在一起，這本書有的亮起來；點了直接存檔（有就拿掉，沒有就加上；文字、數字欄位是取代）。
//! - 批次：勾選的書都有的值（點了每本都拿掉）與書庫裡其他已有的值附本數（點了每本都加上或取代），先預覽再確認。
//!
//! 兩者都經 `actions::library::edit`（同 `set`／`set-batch`）。

use std::rc::Rc;
use std::sync::Arc;

use slint::ModelRc;

use super::super::model;
use crate::actions::library::{BatchChange, Edit, edit};
use crate::gui::shell::{Gui, State};
use crate::gui::ui::{ChipLine, ValueChoice};
use crate::library::Session;
use crate::library::order::present_values;
use crate::library::values::Mode;

/// 側欄一行大約放得下的寬度（px）；Slint 沒有會換行的排版，先在這裡分行
const LINE_WIDTH: usize = 250;
/// 標籤左右留白、間距與「×」或本數的寬度（px）
const CHIP_PADDING: usize = 52;

/// 估計標籤的寬度：中文字約 14px、英數約 8px
fn chip_width(text: &str, trailing: &str) -> usize {
    text.chars().chain(trailing.chars()).map(|letter| if letter.is_ascii() { 8 } else { 14 }).sum::<usize>()
        + CHIP_PADDING
}

/// 把標籤分成一行一行
fn lines(items: Vec<ValueChoice>) -> ModelRc<ChipLine> {
    let mut lines: Vec<Vec<ValueChoice>> = Vec::new();
    let mut used = 0;
    for item in items {
        let width = chip_width(&item.text, &item.trailing);
        match lines.last_mut() {
            Some(line) if used + width <= LINE_WIDTH => line.push(item),
            _ => {
                lines.push(vec![item]);
                used = 0;
            }
        }
        used += width;
    }
    model(lines.into_iter().map(|line| ChipLine { items: model(line) }).collect())
}

/// 單本：書庫裡這個欄位所有的值（照 `present_values` 的順序），`current` 裡的亮起來；不可篩選的欄位是空的
pub fn toggles(session: &Session, field: &str, current: &[String]) -> ModelRc<ChipLine> {
    if !session.catalog.field(field).is_some_and(|known| known.filter) {
        return model(Vec::new());
    }
    let items = present_values(session, &session.books(), field)
        .into_iter()
        .map(|(value, _)| ValueChoice {
            text: value.as_str().into(),
            active: current.contains(&value),
            value: value.into(),
            trailing: "".into(),
        })
        .collect();
    lines(items)
}

/// 批次：勾選的書都有的值（`current`）與書庫裡其他已有的值附本數；不可篩選的欄位兩個都是空的
pub fn rows(session: &Session, field: &str, current: &[String]) -> (ModelRc<ChipLine>, ModelRc<ChipLine>) {
    if !session.catalog.field(field).is_some_and(|known| known.filter) {
        return (model(Vec::new()), model(Vec::new()));
    }
    let chips = current
        .iter()
        .map(|value| ValueChoice { text: value.into(), value: value.into(), trailing: "×".into(), active: true })
        .collect();
    let choices = present_values(session, &session.books(), field)
        .into_iter()
        .filter(|(value, _)| !current.contains(value))
        .map(|(value, count)| ValueChoice {
            text: value.as_str().into(),
            value: value.into(),
            trailing: count.to_string().into(),
            active: false,
        })
        .collect();
    (lines(chips), lines(choices))
}

/// 勾選的書都有的值（批次編輯的標籤）
pub fn shared_values(state: &State, field: &str) -> Vec<String> {
    let Some(session) = &state.session else { return Vec::new() };
    let mut shared: Option<Vec<String>> = None;
    for book in session.books().into_iter().filter(|book| state.checked.contains(&book.id)) {
        let values: Vec<String> = book.values.get(field).into_iter().flatten().map(ToString::to_string).collect();
        shared = Some(match shared {
            None => values,
            Some(previous) => previous.into_iter().filter(|value| values.contains(value)).collect(),
        });
    }
    shared.unwrap_or_default()
}

/// 點了標籤：`remove` 是拿掉這個值，否則加上（文字、數字欄位是取代）。
/// `batch` 時改勾選的書（先預覽再確認）；否則改選到的那本，直接存檔（沒有確認框，失敗時顯示原因）
pub fn pick(gui: &Rc<Gui>, field: &str, value: &str, remove: bool, batch: bool) {
    let state = gui.state.borrow();
    // 上一次按的還在寫：兩個寫入共用暫存檔
    if state.busy {
        return;
    }
    let Some(definition) = state.session.as_ref().and_then(|session| session.catalog.field(field)) else { return };
    let mode = match (remove, definition.multiple()) {
        (true, _) => Mode::Remove,
        (false, true) => Mode::Add,
        (false, false) => Mode::Replace,
    };
    let changes = vec![BatchChange { field: field.to_owned(), mode, values: vec![value.to_owned()] }];
    let volume = state.volume.clone();
    if batch {
        let request = Edit::SetBatch { books: state.checked.iter().cloned().collect(), changes };
        drop(state);
        let title = if remove { "拿掉值" } else { "設定值" };
        gui.propose(title, "套用", false, Arc::new(move |apply| edit(&volume, &request, apply)));
        return;
    }
    let Some(book) = state.selected.clone() else { return };
    drop(state);
    let request = Edit::SetValues { book, changes };
    gui.spawn(
        move || edit(&volume, &request, true),
        |gui, result| {
            if let Err(problem) = result {
                gui.show_error("沒有存檔", problem.message());
            }
            gui.reload();
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn choice(text: &str) -> ValueChoice {
        ValueChoice { text: text.into(), value: text.into(), trailing: "1".into(), active: false }
    }

    #[test]
    fn chips_wrap_when_the_line_is_full() {
        let lines = lines(["長篇小說", "短篇", "abc", "第二個長的標籤", "x"].map(choice).to_vec());
        let counts: Vec<usize> = slint::Model::iter(&lines).map(|line| slint::Model::row_count(&line.items)).collect();
        assert!(counts.len() > 1, "{counts:?}");
        assert_eq!(counts.iter().sum::<usize>(), 5);
    }
}
