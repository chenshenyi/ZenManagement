//! 書庫頁右邊的「書籤與跳轉」：列出選到的書的書籤與跳轉標記、刪除勾選的、替跳轉標記改名（邏輯在 `actions::marks`）。

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use slint::Model as _;

use super::selected;
use crate::actions::marks::{MarkEdit, edit, marks_of};
use crate::gui::pages::model;
use crate::gui::shell::Gui;
use crate::gui::ui::{DialogKind, MarkRow};
use crate::library::marks::{Kind, MarkRef};

/// 「書籤與跳轉」分頁
const MARKS_TAB: i32 = 1;

/// 分頁開著時重新讀選到的書的書籤與跳轉標記
pub fn load(gui: &Rc<Gui>) {
    let globals = gui.globals();
    if globals.get_detail_tab() != MARKS_TAB {
        return;
    }
    let state = gui.state.borrow();
    let found = match (&state.session, selected(&state)) {
        (Some(session), Some(book)) => Some(marks_of(session, &book)),
        _ => None,
    };
    let (rows, problem) = match found {
        Some(Ok(marks)) => (
            marks
                .iter()
                .map(|mark| MarkRow {
                    key: mark.at.to_string().into(),
                    title: format!("{} {}", if mark.at.kind == Kind::Jump { "跳轉" } else { "書籤" }, mark.at.number)
                        .into(),
                    place: mark.place.as_str().into(),
                    target: mark.target.as_str().into(),
                    name: mark.name.as_str().into(),
                    jump: mark.at.kind == Kind::Jump,
                    checked: false,
                })
                .collect(),
            String::new(),
        ),
        Some(Err(problem)) => (Vec::new(), problem.message().to_owned()),
        None => (Vec::new(), String::new()),
    };
    globals.set_book_marks(model(rows));
    globals.set_marks_problem(problem.into());
}

fn book_and_volume(gui: &Rc<Gui>) -> Option<(String, PathBuf)> {
    let state = gui.state.borrow();
    Some((state.selected.clone()?, state.volume.clone()))
}

/// 刪除勾選的書籤與跳轉標記
pub fn delete(gui: &Rc<Gui>) {
    let targets: Vec<MarkRef> = gui
        .globals()
        .get_book_marks()
        .iter()
        .filter(|row| row.checked)
        .filter_map(|row| MarkRef::parse(&row.key).ok())
        .collect();
    if targets.is_empty() {
        gui.show(DialogKind::Result, "刪除書籤", &["先勾選要刪除的書籤或跳轉標記。".to_owned()]);
        return;
    }
    let Some((id, volume)) = book_and_volume(gui) else { return };
    let change = MarkEdit::Delete(targets);
    gui.propose("刪除書籤", "刪除", true, Arc::new(move |apply| edit(&volume, &id, &change, apply)));
}

/// 替跳轉標記改名
pub fn rename(gui: &Rc<Gui>, key: &str, name: &str) {
    let Ok(at) = MarkRef::parse(key) else { return };
    let Some((id, volume)) = book_and_volume(gui) else { return };
    let change = MarkEdit::Rename(at, name.to_owned());
    gui.propose("替跳轉標記改名", "改名", false, Arc::new(move |apply| edit(&volume, &id, &change, apply)));
}
