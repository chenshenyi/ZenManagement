//! Zen 設定頁：照 Kobo 上 Zen 附的 layout 分區列出（列的組法在 `look`），儲存時只送有改的鍵。

mod look;

use std::rc::Rc;
use std::sync::Arc;

use slint::Model as _;

use super::model;
use crate::actions::settings::change;
use crate::gui::shell::Gui;
use crate::gui::ui::{DialogKind, InfoRow, SettingRow, TabRow};
use crate::zen::layout::Layout;
use crate::zen::settings::Settings;
use crate::zen::settings::look::Control;
use look::{CHOICE, SWITCH, order_key, order_rows, range, rows, stepped};

/// 加減鈕：在範圍內加減一格
pub fn step(gui: &Rc<Gui>, index: i32, delta: i32) {
    let model = gui.globals().get_settings();
    let Some(position) = usize::try_from(index).ok() else { return };
    let Some(mut row) = model.row_data(position) else { return };
    let state = gui.state.borrow();
    let Some(settings) = state.settings.as_ref() else { return };
    let Ok(key) = settings.key(&row.key) else { return };
    let Some(Control::Stepper { step, unit }) = Control::for_key(key, settings.look.item(&key.name)) else { return };
    let fallback = key.default.as_ref().and_then(toml::Value::as_integer).and_then(|value| i32::try_from(value).ok());
    let current: f64 = if row.text.is_empty() {
        key.default.as_ref().and_then(toml::Value::as_float).or_else(|| fallback.map(f64::from)).unwrap_or_default()
    } else {
        row.text.parse().unwrap_or_default()
    };
    let (min, max) = range(key);
    let value = step.mul_add(f64::from(delta), current).clamp(min, max);
    stepped(&mut row, key, value, &unit);
    drop(state);
    model.set_row_data(position, row);
}

/// 拖曳排序：把第 `from` 個按鈕移到第 `to` 個（從 0 算）；儲存時才寫
pub fn reorder_tab(gui: &Rc<Gui>, from: i32, to: i32) {
    let globals = gui.globals();
    let mut tabs: Vec<TabRow> = globals.get_tab_buttons().iter().collect();
    let (Ok(from), Ok(to)) = (usize::try_from(from), usize::try_from(to)) else {
        return;
    };
    if from < tabs.len() && to < tabs.len() && from != to {
        let tab = tabs.remove(from);
        tabs.insert(to, tab);
        globals.set_tab_buttons(model(tabs));
    }
}

/// 清單型那塊的鍵與標題
fn order_name(gui: &Rc<Gui>) -> Option<(String, String)> {
    let state = gui.state.borrow();
    order_key(state.settings.as_ref()?).map(|(key, item)| (key.name.clone(), item.label.clone()))
}

/// 儲存清單型那塊（分頁列的按鈕）：勾著的依畫面上的順序
pub fn save_tabs(gui: &Rc<Gui>) {
    let Some((name, title)) = order_name(gui) else { return };
    let state = gui.state.borrow();
    let before =
        state.settings.as_ref().and_then(|settings| Some(settings.list(settings.key(&name).ok()?))).unwrap_or_default();
    let volume = state.volume.clone();
    drop(state);
    let after: Vec<String> =
        gui.globals().get_tab_buttons().iter().filter(|tab| tab.on).map(|tab| tab.key.to_string()).collect();
    if after.is_empty() {
        gui.show(DialogKind::Result, &title, &["至少要勾一個。".to_owned()]);
        return;
    }
    if after == before {
        gui.show(DialogKind::Result, &title, &["沒有修改。".to_owned()]);
        return;
    }
    let changes = vec![(name, Some(after.join(",")))];
    gui.propose(&title, "儲存", false, Arc::new(move |apply| change(&volume, &changes, apply)));
}

/// 從讀到的設定重畫（讀取、還原時）
pub fn load(gui: &Rc<Gui>) {
    let state = gui.state.borrow();
    let globals = gui.globals();
    let catalog = state.session.as_ref().map(|session| &session.catalog);
    let (sections, rows) = rows(state.settings.as_ref(), catalog);
    globals.set_settings(model(rows));
    globals.set_setting_sections(model(sections));
    globals.set_tab_buttons(model(order_rows(state.settings.as_ref())));
    let order = state.settings.as_ref().and_then(order_key);
    globals.set_tabs_title(order.map_or_default(|(_, item)| item.label.clone()).into());
    globals.set_tabs_caption(order.map_or_default(|(_, item)| item.help.clone()).into());
    let unknown = state.settings.as_ref().map_or_default(Settings::unknown);
    globals.set_unknown_settings(model(
        unknown.into_iter().map(|(key, value)| InfoRow { label: key.into(), value: value.into() }).collect(),
    ));
    let file = state.settings.as_ref().map(|settings| {
        let path = Layout::of(&state.volume).settings().display().to_string();
        settings.look_note.as_ref().map_or_else(|| format!("設定檔：{path}"), |note| format!("設定檔：{path}\n{note}"))
    });
    globals.set_settings_file(file.unwrap_or_default().into());
}

/// 畫面上的一列跟讀到的比：改了的回傳 (鍵, 新值)，清空文字是回到預設
fn changed(before: &SettingRow, after: &SettingRow) -> Option<(String, Option<String>)> {
    let key = after.key.to_string();
    match after.kind {
        SWITCH => (after.on != before.on).then(|| (key, Some(after.on.to_string()))),
        CHOICE => (after.choice != before.choice)
            .then(|| {
                let value = after.values.row_data(usize::try_from(after.choice).ok()?)?;
                // 自訂欄位選「不指定」：拿掉設定
                Some((key, Some(value.to_string()).filter(|value| !value.is_empty())))
            })
            .flatten(),
        _ => {
            let text = after.text.trim();
            if text == before.text.trim() {
                None
            } else if text.is_empty() {
                Some((key, None))
            } else {
                Some((key, Some(text.to_owned())))
            }
        }
    }
}

pub fn save(gui: &Rc<Gui>) {
    let state = gui.state.borrow();
    let (_, before) = rows(state.settings.as_ref(), state.session.as_ref().map(|session| &session.catalog));
    let after: Vec<SettingRow> = gui.globals().get_settings().iter().collect();
    let changes: Vec<(String, Option<String>)> =
        before.iter().zip(&after).filter_map(|(before, after)| changed(before, after)).collect();
    let volume = state.volume.clone();
    drop(state);
    if changes.is_empty() {
        gui.show(DialogKind::Result, "Zen 的設定", &["沒有修改。".to_owned()]);
        return;
    }
    gui.propose("Zen 的設定", "儲存", false, Arc::new(move |apply| change(&volume, &changes, apply)));
}

pub fn reset(gui: &Rc<Gui>, key: &str) {
    let volume = gui.volume();
    let changes = vec![(key.to_owned(), None)];
    gui.propose("設定回到預設", "回到預設", false, Arc::new(move |apply| change(&volume, &changes, apply)));
}

/// 清單型那塊回到預設（同 `settings reset <鍵>`）
pub fn reset_order(gui: &Rc<Gui>) {
    if let Some((name, _)) = order_name(gui) {
        reset(gui, &name);
    }
}

/// 移除不認得的鍵（同 `settings reset <鍵>`）
pub fn remove(gui: &Rc<Gui>, key: &str) {
    let volume = gui.volume();
    let changes = vec![(key.to_owned(), None)];
    gui.propose("移除不認得的鍵", "移除", true, Arc::new(move |apply| change(&volume, &changes, apply)));
}
