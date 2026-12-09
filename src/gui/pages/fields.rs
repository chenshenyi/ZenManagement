//! 欄位頁：新增、改名、刪除、改型別、單複數、顯示方式、能不能篩選與順序。

use std::rc::Rc;
use std::sync::Arc;

use super::model;
use crate::actions::library::{Edit, edit};
use crate::gui::shell::Gui;
use crate::gui::ui::FieldRow;
use crate::library::fields::Change;
use crate::zen::catalog::{Field, FieldType, Show};

const fn kind_of(index: i32) -> FieldType {
    if index == 1 { FieldType::Number } else { FieldType::Text }
}

const fn show_of(index: i32) -> Show {
    match index {
        0 => Show::Title,
        1 => Show::Detail,
        _ => Show::None,
    }
}

const fn show_index(show: Show) -> i32 {
    match show {
        Show::Title => 0,
        Show::Detail => 1,
        Show::None => 2,
    }
}

pub fn refresh(gui: &Rc<Gui>) {
    let state = gui.state.borrow();
    let rows: Vec<FieldRow> = state.session.as_ref().map_or_else(Vec::new, |session| {
        let catalog = &session.catalog;
        catalog
            .fields
            .iter()
            .map(|field| FieldRow {
                name: field.name.as_str().into(),
                kind: i32::from(field.kind == FieldType::Number),
                multiple: field.multiple,
                show: show_index(field.show),
                filter: field.filter,
                count: i32::try_from(catalog.books.iter().filter(|book| book.values.contains_key(&field.name)).count())
                    .unwrap_or(i32::MAX),
            })
            .collect()
    });
    gui.globals().set_fields(model(rows));
}

/// 預覽一個改動；取消時重畫，把下拉選單與勾選框恢復原狀
fn propose(gui: &Rc<Gui>, title: &str, confirm: &str, danger: bool, change: Edit) {
    let volume = gui.volume();
    gui.propose(title, confirm, danger, Arc::new(move |apply| edit(&volume, &change, apply)));
    refresh(gui);
}

pub fn add(gui: &Rc<Gui>, name: &str, kind: i32, multiple: bool, show: i32, filter: bool) {
    let field = Field { name: name.trim().to_owned(), kind: kind_of(kind), multiple, show: show_of(show), filter };
    propose(gui, "新增欄位", "新增", false, Edit::AddField(field));
}

pub fn rename(gui: &Rc<Gui>, from: &str, to: &str) {
    if from == to.trim() {
        return;
    }
    propose(gui, "欄位改名", "改名", false, Edit::RenameField { from: from.to_owned(), to: to.trim().to_owned() });
}

pub fn delete(gui: &Rc<Gui>, name: &str) {
    propose(gui, "刪除欄位", "刪除", true, Edit::DeleteField(name.to_owned()));
}

fn change(gui: &Rc<Gui>, name: &str, change: Change) {
    propose(gui, "修改欄位", "修改", false, Edit::ChangeField { name: name.to_owned(), change });
}

pub fn set_kind(gui: &Rc<Gui>, name: &str, kind: i32) {
    change(gui, name, Change { kind: Some(kind_of(kind)), ..Change::default() });
}

pub fn set_multiple(gui: &Rc<Gui>, name: &str, multiple: bool) {
    change(gui, name, Change { multiple: Some(multiple), ..Change::default() });
}

pub fn set_filter(gui: &Rc<Gui>, name: &str, filter: bool) {
    change(gui, name, Change { filter: Some(filter), ..Change::default() });
}

pub fn set_show(gui: &Rc<Gui>, name: &str, show: i32) {
    change(gui, name, Change { show: Some(show_of(show)), ..Change::default() });
}

/// 拖曳排序：把欄位移到第 `to` 個（從 0 算）；位置沒變時不做
pub fn reorder(gui: &Rc<Gui>, name: &str, to: i32) {
    let index = gui
        .state
        .borrow()
        .session
        .as_ref()
        .and_then(|session| session.catalog.fields.iter().position(|field| field.name == name));
    let (Some(index), Ok(to)) = (index, usize::try_from(to)) else {
        return;
    };
    if index != to {
        // 位置從 1 開始
        change(gui, name, Change { position: Some(to + 1), ..Change::default() });
    }
}
