//! 各頁：把狀態寫到畫面、處理按鈕。改動一律經 `actions`（跟命令列同一個函式），先預覽再確認。

pub mod batch;
pub mod fields;
pub mod import;
pub mod kobo;
pub mod library;
pub mod screensaver;
pub mod setlist;
pub mod settings;

use std::collections::BTreeMap;
use std::rc::Rc;

use slint::{ModelRc, SharedString, VecModel};

use super::shell::Gui;
use super::ui::ValueRow;
use crate::library::fields::type_label;
use crate::zen::catalog::{Field, Value};

/// 可多個的欄位，值之間用這些字分隔
const SEPARATORS: [char; 5] = ['、', ',', '，', ';', '；'];

/// 重新讀取後更新每一頁
pub fn reload_all(gui: &Rc<Gui>) {
    let state = gui.state.borrow();
    let globals = gui.globals();
    globals.set_connected(state.volume.join(".kobo").is_dir());
    globals.set_volume(state.volume.display().to_string().into());
    globals.set_status(state.problem.clone().unwrap_or_default().into());
    drop(state);
    library::refresh(gui);
    library::load_values(gui);
    batch::load(gui, true);
    fields::refresh(gui);
    import::refresh(gui);
    screensaver::refresh(gui);
    setlist::refresh(gui);
    settings::load(gui);
    kobo::refresh(gui);
}

pub fn model<T: Clone + 'static>(items: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(items))
}

pub fn strings(items: impl IntoIterator<Item = String>) -> ModelRc<SharedString> {
    model(items.into_iter().map(SharedString::from).collect())
}

/// 輸入框的文字 → 值；單一值的欄位整段是一個值，空白是沒有值
pub fn split_values(text: &str, multiple: bool) -> Vec<String> {
    let parts: Vec<&str> = if multiple { text.split(SEPARATORS).collect() } else { vec![text] };
    parts.into_iter().map(str::trim).filter(|part| !part.is_empty()).map(str::to_owned).collect()
}

/// 值 → 輸入框的文字
pub fn join_values(values: &[Value]) -> String {
    values.iter().map(ToString::to_string).collect::<Vec<_>>().join("、")
}

/// 輸入框的提示：「數字」「標籤，可多個（用「、」分隔）」
pub fn hint_of(field: &Field) -> String {
    let kind = type_label(field.kind);
    if field.multiple() { format!("{kind}，可多個（用「、」分隔）") } else { kind.to_owned() }
}

/// 每個欄位一列，填上目前的值
pub fn value_rows(fields: &[Field], values: &BTreeMap<String, Vec<Value>>) -> Vec<ValueRow> {
    fields
        .iter()
        .map(|field| {
            let current: SharedString = values.get(&field.name).map_or_default(|values| join_values(values)).into();
            ValueRow {
                field: field.name.as_str().into(),
                text: current.clone(),
                hint: hint_of(field).into(),
                multiple: field.multiple(),
                chips: model(Vec::new()),
                choices: model(Vec::new()),
                mode: 0,
                current,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multiple_values_split_on_any_separator() {
        assert_eq!(split_values(" 甲、乙,丙；；", true), ["甲", "乙", "丙"]);
        assert_eq!(split_values("甲、乙", false), ["甲、乙"]);
        assert_eq!(split_values("  ", false), Vec::<String>::new());
    }
}
