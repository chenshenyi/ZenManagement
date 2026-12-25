//! 書庫頁：搜尋、勾選、改選到的書的值、移除；排序與篩選在 `arrange`，書籤與跳轉標記在 `marks`，演出清單在 `concerts`。

pub mod arrange;
pub mod chips;
pub mod concerts;
pub mod marks;

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use slint::Model as _;

use super::{join_values, model, split_values, value_rows};
use crate::actions::library::{BatchChange, Edit, edit, rebuild_novels, remove_books, repair_pdfs};
use crate::gui::shell::{Gui, State};
use crate::gui::ui::{BookRow, DialogKind};
use crate::library::replacing::novel::is_epub;
use crate::library::replacing::pdf::is_pdf;
use crate::library::values::Mode;
use crate::library::{Listed, Session, order};
use crate::zen::catalog::Show;

fn matches(book: &Listed, query: &str) -> bool {
    query.is_empty()
        || book.title.to_lowercase().contains(query)
        || book.file.to_lowercase().contains(query)
        || book.values.values().flatten().any(|value| value.to_string().to_lowercase().contains(query))
}

/// 搜尋與篩選後看得到的書，依選的方式排序
fn visible(state: &State) -> Vec<Listed> {
    let Some(session) = &state.session else {
        return Vec::new();
    };
    let query = state.search.trim().to_lowercase();
    let found: Vec<Listed> = session.books().into_iter().filter(|book| matches(book, &query)).collect();
    order::arrange(session, found, &state.sort, &state.filter)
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
    arrange::show(&state, &globals);
    globals.set_checked_count(i32::try_from(state.checked.len()).unwrap_or(i32::MAX));
    let chosen = selected(&state);
    let targeted: Vec<Listed> = state.session.as_ref().map_or_else(Vec::new, |session| {
        let ids = target_ids(&state);
        session.books().into_iter().filter(|book| ids.contains(&book.id)).collect()
    });
    globals.set_can_repair(!targeted.is_empty() && targeted.iter().all(is_pdf));
    globals.set_can_rebuild(targeted.iter().any(is_epub));
    globals.set_has_selection(chosen.is_some());
}

/// 把選到的書的值放進右邊的輸入框（選書、還原、重新讀取時）
pub fn load_values(gui: &Rc<Gui>) {
    let state = gui.state.borrow();
    let rows = match (&state.session, selected(&state)) {
        (Some(session), Some(book)) => {
            let mut rows = value_rows(&session.catalog.fields, &book.values);
            for row in &mut rows {
                let current: Vec<String> =
                    book.values.get(row.field.as_str()).into_iter().flatten().map(ToString::to_string).collect();
                row.chips = chips::toggles(session, &row.field, &current);
            }
            rows
        }
        _ => Vec::new(),
    };
    gui.globals().set_book_values(model(rows));
    drop(state);
    marks::load(gui);
    concerts::load(gui);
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

/// 每列選單的「加上」「拿掉」（跟 `ui/values.slint` 一致；0 是取代）
const ADD: i32 = 1;
const REMOVE: i32 = 2;

const fn row_mode(mode: i32) -> Mode {
    match mode {
        ADD => Mode::Add,
        REMOVE => Mode::Remove,
        _ => Mode::Replace,
    }
}

/// 儲存：只送有改的欄位；加上、拿掉的欄位有填值才送（同 `set --add／--remove`）
pub fn save(gui: &Rc<Gui>) {
    let state = gui.state.borrow();
    let (Some(session), Some(book)) = (&state.session, selected(&state)) else {
        return;
    };
    let rows = gui.globals().get_book_values();
    let mut changes = Vec::new();
    for row in rows.iter() {
        let Some(field) = session.catalog.field(&row.field) else {
            continue;
        };
        // 沒改過的欄位不重新拆：值本身可能含有「、」「,」
        if row.text == row.current && row_mode(row.mode) == Mode::Replace {
            continue;
        }
        let given = split_values(&row.text, field.multiple());
        let mode = if field.multiple() { row_mode(row.mode) } else { Mode::Replace };
        let current: Vec<String> =
            book.values.get(&field.name).into_iter().flatten().map(ToString::to_string).collect();
        let differs = if mode == Mode::Replace { given != current } else { !given.is_empty() };
        if differs {
            changes.push(BatchChange { field: field.name.clone(), mode, values: given });
        }
    }
    let volume = state.volume.clone();
    drop(state);
    if changes.is_empty() {
        gui.show(DialogKind::Result, "儲存", &["沒有修改。".to_owned()]);
        return;
    }
    let request = Edit::SetValues { book: book.id, changes };
    gui.propose("儲存書的值", "儲存", false, Arc::new(move |apply| edit(&volume, &request, apply)));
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

/// 優化勾選的 EPUB 的格式（重新產生小說）；沒有勾選時是選到的那本
pub fn rebuild(gui: &Rc<Gui>) {
    let (ids, volume) = targets(gui);
    if ids.is_empty() {
        return;
    }
    gui.propose("優化格式", "優化", false, Arc::new(move |apply| rebuild_novels(&volume, &ids, apply)));
}

/// 修復勾選的 PDF（掃描的樂譜、講義）；沒有勾選時修復選到的那本
pub fn repair(gui: &Rc<Gui>) {
    let (ids, volume) = targets(gui);
    if ids.is_empty() {
        return;
    }
    gui.propose("修復掃描", "修復", false, Arc::new(move |apply| repair_pdfs(&volume, &ids, apply)));
}
