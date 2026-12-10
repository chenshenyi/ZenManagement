//! Zen 設定頁：分區塊列出認得的鍵（呈現方式在 `look`），儲存時只送有改的鍵。

mod look;

use std::iter;
use std::rc::Rc;
use std::sync::Arc;

use slint::Model as _;

use super::{model, strings};
use crate::actions::settings::change;
use crate::gui::shell::Gui;
use crate::gui::ui::{DialogKind, InfoRow, SettingRow, SettingSection, TabRow};
use crate::zen::catalog::Catalog;
use crate::zen::layout::Layout;
use crate::zen::settings::tabs::Tab;
use crate::zen::settings::{Key, Kind, Settings, key as find_key};
use look::{Control, LOOKS, Look, SECTIONS, number_text, same_value};

const SWITCH: i32 = 1;
const CHOICE: i32 = 2;
const STEPPER: i32 = 3;

/// 選單的選項：(存的值, 顯示的文字)；目前的值不在選項裡時加在最後
fn options(look: &Look, catalog: Option<&Catalog>, current: &str) -> Vec<(String, String)> {
    let mut options: Vec<(String, String)> = match look.control {
        Control::Select(choices) => {
            choices.iter().map(|(value, label)| ((*value).to_owned(), (*label).to_owned())).collect()
        }
        Control::Fields => iter::once((String::new(), "（不指定）".to_owned()))
            .chain(
                catalog
                    .into_iter()
                    .flat_map(|catalog| &catalog.fields)
                    .map(|field| (field.name.clone(), field.name.clone())),
            )
            .collect(),
        Control::Switch | Control::Stepper { .. } => Vec::new(),
    };
    if !options.iter().any(|(value, _)| same_value(value, current)) {
        // 跟其他選項同樣的寫法：數字去掉多的小數，單位照第一個選項（「32 px」的「 px」）
        let shown = current.parse::<f64>().map_or_else(|_| current.to_owned(), number_text);
        let unit = options.iter().find_map(|(value, label)| label.strip_prefix(value.as_str())).unwrap_or_default();
        options.push((current.to_owned(), format!("{shown}{unit}（目前的值）")));
    }
    options
}

/// 加減鈕的範圍
fn range(key: &Key) -> (f64, f64) {
    let float = |value: i64| i32::try_from(value).map_or(if value < 0 { f64::MIN } else { f64::MAX }, f64::from);
    match key.kind {
        Kind::Integer { min, max } => (float(min), float(max)),
        Kind::Float { min, max } => (min, max),
        Kind::Bool | Kind::Choice(_) | Kind::Text | Kind::Tabs => (f64::MIN, f64::MAX),
    }
}

fn stepped(row: &mut SettingRow, key: &Key, value: f64, unit: &str) {
    let (min, max) = range(key);
    row.text = number_text(value).into();
    row.shown = format!("{}{unit}", number_text(value)).into();
    row.can_decrease = value > min;
    row.can_increase = value < max;
}

fn row(settings: &Settings, catalog: Option<&Catalog>, look: &Look) -> Option<SettingRow> {
    let key = find_key(look.key).ok()?;
    let value = settings.get(key.name);
    let text = value.map_or_default(|value| settings.show(key, value));
    let current = if value.is_none() { key.default.to_owned() } else { text.clone() };
    let mut row = SettingRow {
        key: key.name.into(),
        section: i32::try_from(look.section).unwrap_or_default(),
        label: look.label.into(),
        help: look.help.into(),
        text: text.as_str().into(),
        default_text: settings.default_shown(key).into(),
        is_default: value.is_none(),
        ..SettingRow::default()
    };
    match look.control {
        Control::Switch => {
            row.kind = SWITCH;
            row.on = current == "true";
        }
        Control::Stepper { unit, .. } => {
            row.kind = STEPPER;
            row.unit = unit.into();
            stepped(&mut row, key, current.parse().unwrap_or_default(), unit);
        }
        Control::Select(_) | Control::Fields => {
            let options = options(look, catalog, &current);
            row.kind = CHOICE;
            row.choice = options
                .iter()
                .position(|(stored, _)| same_value(stored, &current))
                .and_then(|index| i32::try_from(index).ok())
                .unwrap_or_default();
            row.values = strings(options.iter().map(|(stored, _)| stored.clone()));
            row.choices = strings(options.into_iter().map(|(_, label)| label));
        }
    }
    Some(row)
}

/// 一般的設定列（依 `LOOKS` 的順序）；清單型的（分頁列的按鈕）另外一個區塊
fn rows(settings: Option<&Settings>, catalog: Option<&Catalog>) -> Vec<SettingRow> {
    settings.map_or_else(Vec::new, |settings| LOOKS.iter().filter_map(|look| row(settings, catalog, look)).collect())
}

fn sections() -> Vec<SettingSection> {
    SECTIONS
        .iter()
        .enumerate()
        .map(|(index, (title, caption))| SettingSection {
            index: i32::try_from(index).unwrap_or_default(),
            title: (*title).into(),
            caption: (*caption).into(),
        })
        .collect()
}

/// 加減鈕：在範圍內加減一格
pub fn step(gui: &Rc<Gui>, index: i32, delta: i32) {
    let model = gui.globals().get_settings();
    let Some(position) = usize::try_from(index).ok() else { return };
    let Some(mut row) = model.row_data(position) else { return };
    let Some(look) = LOOKS.iter().find(|look| look.key == row.key.as_str()) else { return };
    let (Control::Stepper { step, unit }, Ok(key)) = (look.control, find_key(look.key)) else { return };
    let current: f64 = if row.text.is_empty() {
        key.default.parse().unwrap_or_default()
    } else {
        row.text.parse().unwrap_or_default()
    };
    let (min, max) = range(key);
    let value = step.mul_add(f64::from(delta), current).clamp(min, max);
    stepped(&mut row, key, value, unit);
    model.set_row_data(position, row);
}

/// 分頁列的按鈕（照 Kobo 上 Zen 的清單）：目前顯示的依序在前（勾著），其他的接在後面
fn tab_rows(settings: Option<&Settings>) -> Vec<TabRow> {
    let Some(Ok(choices)) = settings.map(|settings| &settings.tab_choices) else { return Vec::new() };
    let current = settings.map_or_default(Settings::tabs);
    let row = |tab: &Tab, on| TabRow { key: tab.name.as_str().into(), label: tab.label.as_str().into(), on };
    let shown = current.iter().filter_map(|name| choices.tabs.iter().find(|tab| tab.name == *name));
    let hidden = choices.tabs.iter().filter(|tab| !current.contains(&tab.name));
    shown.map(|tab| row(tab, true)).chain(hidden.map(|tab| row(tab, false))).collect()
}

/// 分頁列那塊沒有按鈕可列時的說明
fn tabs_note(settings: Option<&Settings>) -> String {
    match settings.map(|settings| &settings.tab_choices) {
        None => "Kobo 沒有連線。".to_owned(),
        Some(Err(reason)) => reason.clone(),
        Some(Ok(_)) => String::new(),
    }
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
    let catalog = state.session.as_ref().map(|session| &session.catalog);
    globals.set_settings(model(rows(state.settings.as_ref(), catalog)));
    globals.set_setting_sections(model(sections()));
    globals.set_tab_buttons(model(tab_rows(state.settings.as_ref())));
    globals.set_tabs_note(tabs_note(state.settings.as_ref()).into());
    let unknown = state.settings.as_ref().map_or_default(Settings::unknown);
    globals.set_unknown_settings(model(
        unknown.into_iter().map(|(key, value)| InfoRow { label: key.into(), value: value.into() }).collect(),
    ));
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
    let before = rows(state.settings.as_ref(), state.session.as_ref().map(|session| &session.catalog));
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

/// 移除不認得的鍵（同 `settings reset <鍵>`）
pub fn remove(gui: &Rc<Gui>, key: &str) {
    let volume = gui.volume();
    let changes = vec![(key.to_owned(), None)];
    gui.propose("移除不認得的鍵", "移除", true, Arc::new(move |apply| change(&volume, &changes, apply)));
}
