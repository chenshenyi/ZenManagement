//! 書庫頁：搜尋與篩選、勾選、改選到的書的值、移除。

use std::collections::BTreeSet;
use std::iter;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use slint::Model as _;

use super::{join_values, model, split_values, strings, value_rows};
use crate::actions::library::{Edit, edit, rebuild_novels, remove_books, repair_pdfs};
use crate::device::natural::natural_order;
use crate::gui::shell::{Gui, State};
use crate::gui::ui::{BookRow, DialogKind};
use crate::library::replacing::novel::is_epub;
use crate::library::replacing::pdf::is_pdf;
use crate::library::values::Mode;
use crate::library::{Listed, Session};
use crate::zen::catalog::Show;

const NO_FILTER: &str = "不篩選";

/// 篩選的欄位名稱
fn filter_field(state: &State, session: &Session) -> Option<String> {
    let index = state.filter_field.checked_sub(1)?;
    session.catalog.fields.get(index).map(|field| field.name.clone())
}

/// 這個欄位出現過的值
fn field_values(session: &Session, field: &str) -> Vec<String> {
    let set: BTreeSet<String> = session
        .catalog
        .books
        .iter()
        .filter_map(|book| book.values.get(field))
        .flatten()
        .map(ToString::to_string)
        .collect();
    let mut values: Vec<String> = set.into_iter().collect();
    values.sort_by(|first, second| natural_order(first, second));
    values
}

fn matches(book: &Listed, query: &str) -> bool {
    query.is_empty()
        || book.title.to_lowercase().contains(query)
        || book.file.to_lowercase().contains(query)
        || book.values.values().flatten().any(|value| value.to_string().to_lowercase().contains(query))
}

/// 搜尋與篩選後看得到的書
fn visible(state: &State) -> Vec<Listed> {
    let Some(session) = &state.session else {
        return Vec::new();
    };
    let query = state.search.trim().to_lowercase();
    let filter = filter_field(state, session)
        .and_then(|field| field_values(session, &field).get(state.filter_value).cloned().map(|value| (field, value)));
    session
        .books()
        .into_iter()
        .filter(|book| matches(book, &query))
        .filter(|book| {
            filter.as_ref().is_none_or(|(field, value)| {
                book.values.get(field).is_some_and(|values| values.iter().any(|item| item.to_string() == *value))
            })
        })
        .collect()
}

fn detail(session: &Session, book: &Listed) -> String {
    if !book.cataloged {
        return "（書目還沒有這本）".to_owned();
    }
    session
        .catalog
        .fields
        .iter()
        .filter(|field| field.show == Show::Detail)
        .filter_map(|field| book.values.get(&field.name).map(|values| join_values(values)))
        .collect::<Vec<_>>()
        .join(" · ")
}

fn selected(state: &State) -> Option<Listed> {
    let session = state.session.as_ref()?;
    let id = state.selected.as_ref()?;
    session.books().into_iter().find(|book| book.id == *id)
}

pub fn refresh(gui: &Rc<Gui>) {
    let state = gui.state.borrow();
    let globals = gui.globals();
    let books = visible(&state);
    let total = state.session.as_ref().map_or(0, |session| session.files.len());
    let rows: Vec<BookRow> = state.session.as_ref().map_or_else(Vec::new, |session| {
        books
            .iter()
            .map(|book| BookRow {
                id: book.id.as_str().into(),
                title: book.title.as_str().into(),
                detail: detail(session, book).into(),
                file: book.file.as_str().into(),
                checked: state.checked.contains(&book.id),
                selected: state.selected.as_ref() == Some(&book.id),
            })
            .collect()
    });
    globals.set_books(model(rows));
    globals.set_book_count(
        if books.len() == total {
            format!("共 {total} 本")
        } else {
            format!("顯示 {} 本，共 {total} 本", books.len())
        }
        .into(),
    );
    let fields: Vec<String> = state
        .session
        .iter()
        .flat_map(|session| session.catalog.fields.iter().map(|field| field.name.clone()))
        .collect();
    globals.set_filter_fields(strings(iter::once(NO_FILTER.to_owned()).chain(fields)));
    globals.set_filter_field(i32::try_from(state.filter_field).unwrap_or_default());
    let values = state
        .session
        .as_ref()
        .and_then(|session| filter_field(&state, session).map(|field| field_values(session, &field)))
        .unwrap_or_default();
    globals.set_filter_values(strings(values));
    globals.set_filter_value(i32::try_from(state.filter_value).unwrap_or_default());
    globals.set_checked_count(i32::try_from(state.checked.len()).unwrap_or(i32::MAX));
    let chosen = selected(&state);
    let targeted: Vec<Listed> = state.session.as_ref().map_or_else(Vec::new, |session| {
        let ids = target_ids(&state);
        session.books().into_iter().filter(|book| ids.contains(&book.id)).collect()
    });
    globals.set_can_repair(!targeted.is_empty() && targeted.iter().all(is_pdf));
    globals.set_can_rebuild(targeted.iter().any(is_epub));
    globals.set_has_selection(chosen.is_some());
    globals.set_selected_title(chosen.as_ref().map_or_default(|book| book.title.as_str()).into());
    globals.set_selected_file(chosen.as_ref().map_or_default(|book| book.file.as_str()).into());
}

/// 把選到的書的值放進右邊的輸入框（選書、還原、重新讀取時）
pub fn load_values(gui: &Rc<Gui>) {
    let state = gui.state.borrow();
    let rows = match (&state.session, selected(&state)) {
        (Some(session), Some(book)) => value_rows(&session.catalog.fields, &book.values),
        _ => Vec::new(),
    };
    gui.globals().set_book_values(model(rows));
}

pub fn pick(gui: &Rc<Gui>, id: &str) {
    gui.state.borrow_mut().selected = Some(id.to_owned());
    refresh(gui);
    load_values(gui);
}

pub fn toggle(gui: &Rc<Gui>, id: &str) {
    {
        let mut state = gui.state.borrow_mut();
        if !state.checked.remove(id) {
            state.checked.insert(id.to_owned());
        }
    }
    refresh(gui);
    super::batch::load(gui, true);
}

/// 勾選或取消勾選看得到的書
pub fn check_all(gui: &Rc<Gui>, check: bool) {
    {
        let mut state = gui.state.borrow_mut();
        let ids: Vec<String> = visible(&state).into_iter().map(|book| book.id).collect();
        if check {
            state.checked.extend(ids);
        } else {
            state.checked.clear();
        }
    }
    refresh(gui);
    super::batch::load(gui, true);
}

pub fn search(gui: &Rc<Gui>, text: &str) {
    text.clone_into(&mut gui.state.borrow_mut().search);
    refresh(gui);
}

pub fn choose_filter_field(gui: &Rc<Gui>, index: i32) {
    {
        let mut state = gui.state.borrow_mut();
        state.filter_field = usize::try_from(index).unwrap_or_default();
        state.filter_value = 0;
    }
    refresh(gui);
}

pub fn choose_filter_value(gui: &Rc<Gui>, index: i32) {
    gui.state.borrow_mut().filter_value = usize::try_from(index).unwrap_or_default();
    refresh(gui);
}

/// 儲存：只送有改的欄位
pub fn save(gui: &Rc<Gui>) {
    let state = gui.state.borrow();
    let (Some(session), Some(book)) = (&state.session, selected(&state)) else {
        return;
    };
    let rows = gui.globals().get_book_values();
    let mut values = Vec::new();
    for row in rows.iter() {
        let Some(field) = session.catalog.field(&row.field) else {
            continue;
        };
        let given = split_values(&row.text, field.multiple);
        let current: Vec<String> =
            book.values.get(&field.name).into_iter().flatten().map(ToString::to_string).collect();
        if given != current {
            values.push((field.name.clone(), given));
        }
    }
    let volume = state.volume.clone();
    drop(state);
    if values.is_empty() {
        gui.show(DialogKind::Result, "儲存", &["沒有修改。".to_owned()]);
        return;
    }
    let change = Edit::SetValues { book: book.id, mode: Mode::Replace, values };
    gui.propose("儲存書的值", "儲存", false, Arc::new(move |apply| edit(&volume, &change, apply)));
}

/// 勾選的書，沒有勾選時是選到的那本；和 Kobo 的位置
/// 要處理的書：勾選的；沒有勾選時是選到的那本
fn target_ids(state: &State) -> Vec<String> {
    if state.checked.is_empty() {
        state.selected.iter().cloned().collect()
    } else {
        state.checked.iter().cloned().collect()
    }
}

fn targets(gui: &Rc<Gui>) -> (Vec<String>, PathBuf) {
    let state = gui.state.borrow();
    (target_ids(&state), state.volume.clone())
}

/// 移除勾選的書；沒有勾選時移除選到的那本
pub fn remove(gui: &Rc<Gui>) {
    let (ids, volume) = targets(gui);
    if ids.is_empty() {
        return;
    }
    gui.propose("移除書", "移除", true, Arc::new(move |apply| remove_books(&volume, &ids, apply)));
}

/// 重新產生勾選的小說；沒有勾選時是選到的那本
pub fn rebuild(gui: &Rc<Gui>) {
    let (ids, volume) = targets(gui);
    if ids.is_empty() {
        return;
    }
    gui.propose("重新產生小說", "重新產生", false, Arc::new(move |apply| rebuild_novels(&volume, &ids, apply)));
}

/// 修復勾選的 PDF（掃描的樂譜、講義）；沒有勾選時修復選到的那本
pub fn repair(gui: &Rc<Gui>) {
    let (ids, volume) = targets(gui);
    if ids.is_empty() {
        return;
    }
    gui.propose("修復掃描", "修復", false, Arc::new(move |apply| repair_pdfs(&volume, &ids, apply)));
}
