//! 匯入頁：選檔、資料夾、欄位值與轉檔選項；轉檔在背景執行。

use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;

use rfd::FileDialog;
use slint::Model as _;

use super::{model, split_values, strings, value_rows};
use crate::actions::import::import;
use crate::gui::shell::Gui;
use crate::gui::ui::ValueRow;
use crate::import::Options;
use crate::import::converters::TextEncoding;

const EXTENSIONS: [&str; 3] = ["epub", "pdf", "txt"];

/// 編碼的選項與名稱
const ENCODINGS: [(TextEncoding, &str); 4] = [
    (TextEncoding::Auto, "自動判斷"),
    (TextEncoding::Utf8, "UTF-8"),
    (TextEncoding::Gb18030, "GB18030（簡體）"),
    (TextEncoding::Big5, "Big5（繁體）"),
];

/// 更新檔案清單；欄位值保留已經打的字（欄位改名或刪除時跟著變）
pub fn refresh(gui: &Rc<Gui>) {
    let state = gui.state.borrow();
    let globals = gui.globals();
    globals.set_import_files(strings(state.import_files.iter().map(|path| path.display().to_string())));
    globals.set_encodings(strings(ENCODINGS.iter().map(|(_, label)| (*label).to_owned())));
    let typed = globals.get_import_values();
    let mut rows = state
        .session
        .as_ref()
        .map_or_else(Vec::new, |session| value_rows(&session.catalog.fields, &BTreeMap::default()));
    for row in &mut rows {
        if let Some(previous) = typed.iter().find(|previous| previous.field == row.field) {
            row.text = previous.text;
        }
    }
    globals.set_import_values(model(rows));
}

pub fn add_files(gui: &Rc<Gui>) {
    let Some(files) = FileDialog::new().add_filter("EPUB、PDF、TXT", &EXTENSIONS).pick_files() else {
        return;
    };
    {
        let mut state = gui.state.borrow_mut();
        for file in files {
            if !state.import_files.contains(&file) {
                state.import_files.push(file);
            }
        }
    }
    refresh(gui);
}

pub fn remove_file(gui: &Rc<Gui>, index: i32) {
    {
        let mut state = gui.state.borrow_mut();
        if let Ok(index) = usize::try_from(index)
            && index < state.import_files.len()
        {
            state.import_files.remove(index);
        }
    }
    refresh(gui);
}

pub fn clear(gui: &Rc<Gui>) {
    gui.state.borrow_mut().import_files.clear();
    refresh(gui);
}

fn values(gui: &Rc<Gui>, rows: &[ValueRow]) -> Vec<(String, String)> {
    let state = gui.state.borrow();
    let Some(session) = &state.session else {
        return Vec::new();
    };
    rows.iter()
        .filter_map(|row| session.catalog.field(&row.field).map(|field| (field, &row.text)))
        .flat_map(|(field, text)| {
            split_values(text, field.multiple).into_iter().map(|value| (field.name.clone(), value))
        })
        .collect()
}

pub fn run(gui: &Rc<Gui>) {
    let globals = gui.globals();
    let rows: Vec<ValueRow> = globals.get_import_values().iter().collect();
    let encoding = usize::try_from(globals.get_import_encoding())
        .ok()
        .and_then(|index| ENCODINGS.get(index))
        .map_or(TextEncoding::Auto, |(encoding, _)| *encoding);
    let options = Options {
        encoding,
        traditional: globals.get_import_traditional(),
        optimize_pdf: globals.get_import_optimize_pdf(),
        folder: globals.get_import_folder().trim().to_owned(),
        values: values(gui, &rows),
    };
    let files = gui.state.borrow().import_files.clone();
    let volume = gui.volume();
    gui.propose_then(
        "匯入",
        "匯入",
        false,
        Arc::new(move |apply| import(&volume, &files, &options, apply)),
        Some(Box::new(clear)),
    );
}
