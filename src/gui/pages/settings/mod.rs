//! Zen 設定頁：每個認得的鍵一列；儲存時只送有改的鍵。

use std::rc::Rc;
use std::sync::Arc;

use slint::Model as _;

use super::{model, strings};
use crate::actions::settings::change;
use crate::gui::shell::Gui;
use crate::gui::ui::{DialogKind, SettingRow, TabRow};
use crate::zen::layout::Layout;
use crate::zen::settings::{KEYS, Key, Kind, Settings, TAB_CHOICES};

const TEXT: i32 = 0;
const SWITCH: i32 = 1;
const CHOICE: i32 = 2;

fn row(settings: &Settings, key: &Key) -> SettingRow {
    let value = settings.get(key.name);
    let text = value.map_or_default(|value| key.show(value));
    let current = if text.is_empty() { key.default } else { text.as_str() };
    let (kind, choices) = match key.kind {
        Kind::Bool => (SWITCH, Vec::new()),
        Kind::Choice(choices) => (CHOICE, choices.to_vec()),
        Kind::Float { .. } | Kind::Integer { .. } | Kind::Text | Kind::List { .. } => (TEXT, Vec::new()),
    };
    SettingRow {
        key: key.name.into(),
        label: key.label.into(),
        kind,
        text: text.as_str().into(),
        on: current == "true",
        choice: choices
            .iter()
            .position(|choice| *choice == current)
            .and_then(|index| i32::try_from(index).ok())
            .unwrap_or_default(),
        choices: strings(choices.iter().map(|choice| (*choice).to_owned())),
        default_text: key.default_shown().into(),
        is_default: value.is_none(),
    }
}

/// 一般的設定列；清單型的（分頁列的按鈕）另外一個區塊
fn rows(settings: Option<&Settings>) -> Vec<SettingRow> {
    settings.map_or_else(Vec::new, |settings| {
        KEYS.iter().filter(|key| !matches!(key.kind, Kind::List { .. })).map(|key| row(settings, key)).collect()
    })
}

/// 分頁列的按鈕：目前顯示的依序在前（勾著），其他的接在後面
fn tab_rows(settings: Option<&Settings>) -> Vec<TabRow> {
    let Some(settings) = settings else { return Vec::new() };
    let current = settings.tabs();
    let row = |(key, label): &(&str, &str), on| TabRow { key: (*key).into(), label: (*label).into(), on };
    let shown = current.iter().filter_map(|key| TAB_CHOICES.iter().find(|(name, _)| name == key));
    let hidden = TAB_CHOICES.iter().filter(|(name, _)| !current.iter().any(|key| key == name));
    shown.map(|choice| row(choice, true)).chain(hidden.map(|choice| row(choice, false))).collect()
}

/// ↑↓：跟上一個或下一個對調
pub fn move_tab(gui: &Rc<Gui>, index: i32, delta: i32) {
    let globals = gui.globals();
    let mut tabs: Vec<TabRow> = globals.get_tab_buttons().iter().collect();
    let (Ok(from), Some(to)) =
        (usize::try_from(index), index.checked_add(delta).and_then(|to| usize::try_from(to).ok()))
    else {
        return;
    };
    if from < tabs.len() && to < tabs.len() {
        tabs.swap(from, to);
        globals.set_tab_buttons(model(tabs));
    }
}

/// 儲存分頁列：勾著的依畫面上的順序
pub fn save_tabs(gui: &Rc<Gui>) {
    let state = gui.state.borrow();
    let before = state.settings.as_ref().map_or_default(Settings::tabs);
    let volume = state.volume.clone();
    drop(state);
    let after: Vec<String> =
        gui.globals().get_tab_buttons().iter().filter(|tab| tab.on).map(|tab| tab.key.to_string()).collect();
    if after.is_empty() {
        gui.show(DialogKind::Result, "閱讀時下方的按鈕", &["至少要勾一個。".to_owned()]);
        return;
    }
    if after == before {
        gui.show(DialogKind::Result, "閱讀時下方的按鈕", &["沒有修改。".to_owned()]);
        return;
    }
    let changes = vec![("tabs".to_owned(), Some(after.join(",")))];
    gui.propose("閱讀時下方的按鈕", "儲存", false, Arc::new(move |apply| change(&volume, &changes, apply)));
}

/// 從讀到的設定重畫（讀取、還原時）
pub fn load(gui: &Rc<Gui>) {
    let state = gui.state.borrow();
    let globals = gui.globals();
    globals.set_settings(model(rows(state.settings.as_ref())));
    globals.set_tab_buttons(model(tab_rows(state.settings.as_ref())));
    let file = state.settings.as_ref().map(|_| Layout::of(&state.volume).settings().display().to_string());
    globals.set_settings_file(file.map_or_default(|file| format!("設定檔：{file}")).into());
}

/// 畫面上的一列跟讀到的比：改了的回傳 (鍵, 新值)，清空文字是回到預設
fn changed(before: &SettingRow, after: &SettingRow) -> Option<(String, Option<String>)> {
    let key = after.key.to_string();
    match after.kind {
        SWITCH => (after.on != before.on).then(|| (key, Some(after.on.to_string()))),
        CHOICE => (after.choice != before.choice)
            .then(|| {
                after.choices.row_data(usize::try_from(after.choice).ok()?).map(|choice| (key, Some(choice.into())))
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
    let before = rows(state.settings.as_ref());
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
