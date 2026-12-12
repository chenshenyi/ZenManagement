//! 設定頁的列：照 Kobo 上 Zen 附的 layout 分區（`Settings::groups`），每個鍵用哪種控制項照 `Control::for_key`。
//! 選單的值不在選項裡時另外列出「目前的值」。清單型（`order`）的第一個另外一塊（可拖曳排序），其他的打字。

use std::iter;

use super::super::strings;
use crate::gui::ui::{SettingRow, SettingSection, TabRow};
use crate::zen::catalog::Catalog;
use crate::zen::settings::look::{Control, Item};
use crate::zen::settings::schema::{Key, Kind, label};
use crate::zen::settings::{Settings, shown};

pub const SWITCH: i32 = 1;
pub const CHOICE: i32 = 2;
pub const STEPPER: i32 = 3;
pub const TEXT: i32 = 4;

/// 數字相同就算同一個選項（設定檔裡可能寫 `44.0`）
#[must_use]
pub fn same_value(left: &str, right: &str) -> bool {
    match (left.parse::<f64>(), right.parse::<f64>()) {
        (Ok(left), Ok(right)) => (left - right).abs() < 1e-6,
        _ => left == right,
    }
}

/// 加減後的值寫成文字：整數不帶小數點
#[must_use]
pub fn number_text(value: f64) -> String {
    let rounded = (value * 100.0).round() / 100.0;
    let text = format!("{rounded:.2}");
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// 選單的選項：(存的值, 顯示的文字)；目前的值不在選項裡時加在最後
fn options(control: &Control, catalog: Option<&Catalog>, current: &str) -> Vec<(String, String)> {
    let mut options: Vec<(String, String)> = match control {
        Control::Select(choices) => choices.clone(),
        Control::Field => iter::once((String::new(), "（不指定）".to_owned()))
            .chain(
                catalog
                    .into_iter()
                    .flat_map(|catalog| &catalog.fields)
                    .map(|field| (field.name.clone(), field.name.clone())),
            )
            .collect(),
        Control::Switch | Control::Stepper { .. } | Control::Order | Control::Text => Vec::new(),
    };
    if !options.iter().any(|(value, _)| same_value(value, current)) {
        // 跟其他選項同樣的寫法：數字去掉多的小數，單位照第一個選項（「32 px」的「 px」）
        let shown = current.parse::<f64>().map_or_else(|_| current.to_owned(), number_text);
        let unit = options
            .iter()
            .find_map(|(value, label)| {
                label.strip_prefix(value.parse::<f64>().map_or_else(|_| value.clone(), number_text).as_str())
            })
            .unwrap_or_default();
        options.push((current.to_owned(), format!("{shown}{unit}（目前的值）")));
    }
    options
}

/// 加減鈕的範圍
pub fn range(key: &Key) -> (f64, f64) {
    let float = |value: i64| i32::try_from(value).map_or(if value < 0 { f64::MIN } else { f64::MAX }, f64::from);
    match key.kind {
        Kind::Integer { min, max } => (float(min), float(max)),
        Kind::Float { min, max } => (min, max),
        Kind::Bool | Kind::Choice(_) | Kind::Text | Kind::List { .. } | Kind::Unsupported(_) => (f64::MIN, f64::MAX),
    }
}

pub fn stepped(row: &mut SettingRow, key: &Key, value: f64, unit: &str) {
    let (min, max) = range(key);
    row.text = number_text(value).into();
    row.shown = format!("{}{unit}", number_text(value)).into();
    row.can_decrease = value > min;
    row.can_increase = value < max;
}

fn row(
    settings: &Settings,
    catalog: Option<&Catalog>,
    key: &Key,
    item: Option<&Item>,
    control: &Control,
) -> SettingRow {
    let value = settings.get(&key.name);
    let text = value.map_or_default(|value| settings.show(key, value));
    let current = value.map_or_else(|| key.default.as_ref().map_or_default(shown), |_| text.clone());
    let mut row = SettingRow {
        key: key.name.as_str().into(),
        label: item.map_or(key.name.as_str(), |item| item.label.as_str()).into(),
        help: item.map_or("", |item| item.help.as_str()).into(),
        text: text.as_str().into(),
        default_text: settings.default_shown(key).into(),
        is_default: value.is_none(),
        ..SettingRow::default()
    };
    match control {
        Control::Switch => {
            row.kind = SWITCH;
            row.on = current == "true";
        }
        Control::Stepper { unit, .. } => {
            row.kind = STEPPER;
            row.unit = unit.as_str().into();
            stepped(&mut row, key, current.parse().unwrap_or_default(), unit);
        }
        Control::Select(_) | Control::Field => {
            let options = options(control, catalog, &current);
            row.kind = CHOICE;
            row.choice = options
                .iter()
                .position(|(stored, _)| same_value(stored, &current))
                .and_then(|index| i32::try_from(index).ok())
                .unwrap_or_default();
            row.values = strings(options.iter().map(|(stored, _)| stored.clone()));
            row.choices = strings(options.into_iter().map(|(_, label)| label));
        }
        Control::Order | Control::Text => row.kind = TEXT,
    }
    row
}

/// 第一個清單型（`order`）的鍵：設定頁另外一塊
pub fn order_key(settings: &Settings) -> Option<(&Key, &Item)> {
    let groups = settings.groups();
    let mut entries = groups.into_iter().flat_map(|group| group.entries);
    entries.find_map(|(key, item)| match (Control::for_key(key, item), item) {
        (Some(Control::Order), Some(item)) => Some((key, item)),
        _ => None,
    })
}

/// 設定頁的區塊與一般的列；沒有列的區塊不列，清單型的第一個另外一塊
pub fn rows(settings: Option<&Settings>, catalog: Option<&Catalog>) -> (Vec<SettingSection>, Vec<SettingRow>) {
    let Some(settings) = settings else { return (Vec::new(), Vec::new()) };
    let separate = order_key(settings).map(|(key, _)| key.name.clone());
    let mut sections = Vec::new();
    let mut rows = Vec::new();
    for group in settings.groups() {
        let index = i32::try_from(sections.len()).unwrap_or_default();
        let before = rows.len();
        for (key, item) in group.entries {
            if separate.as_ref() == Some(&key.name) {
                continue;
            }
            let Some(control) = Control::for_key(key, item) else { continue };
            rows.push(SettingRow { section: index, ..row(settings, catalog, key, item, &control) });
        }
        if rows.len() > before {
            sections.push(SettingSection { index, title: group.title.into(), caption: group.caption.into() });
        }
    }
    (sections, rows)
}

/// 清單型那塊：目前的依序在前（勾著），其他的接在後面
pub fn order_rows(settings: Option<&Settings>) -> Vec<TabRow> {
    let Some((key, item)) = settings.and_then(order_key) else { return Vec::new() };
    let (Some(settings), Kind::List { choices, .. }) = (settings, &key.kind) else { return Vec::new() };
    let current = settings.list(key);
    let labels = item.labels();
    let row = |name: &String, on| TabRow { key: name.as_str().into(), label: label(&labels, name).into(), on };
    let hidden = choices.iter().filter(|choice| !current.contains(choice));
    current.iter().map(|name| row(name, true)).chain(hidden.map(|name| row(name, false))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::zen::settings::look::tests::sample_look;
    use crate::zen::settings::schema::tests::sample;

    #[test]
    fn rows_follow_the_layout_and_the_first_list_is_separate() {
        let settings =
            Settings { table: toml::Table::new(), seen: None, schema: sample(), look: sample_look(), look_note: None };
        let (sections, rows) = rows(Some(&settings), None);
        let titles: Vec<String> = sections.iter().map(|section| section.title.to_string()).collect();
        assert_eq!(titles, ["排版", "前光", "書庫", "其他"], "只有清單型的「分頁列」不另列一區");
        let keys: Vec<String> = rows.iter().map(|row| row.key.to_string()).collect();
        assert_eq!(keys, ["font-size", "rotation", "light.on", "light.warmth", "sort.by", "sort.field", "sleep-after"]);
        assert_eq!(rows[0].kind, CHOICE);
        assert_eq!(rows[3].kind, STEPPER, "layout 的控制項不認得：照型別");
        assert_eq!(rows[6].section, 3);
        let tabs: Vec<(String, bool)> =
            order_rows(Some(&settings)).iter().map(|tab| (tab.label.to_string(), tab.on)).collect();
        assert_eq!(tabs, [("目錄".into(), true), ("書籤".into(), true), ("跳轉".into(), true), ("翻轉".into(), false)]);
    }

    #[test]
    fn values_compare_as_numbers_and_steps_print_short() {
        assert!(same_value("44.0", "44"));
        assert!(!same_value("recent", "added"));
        assert_eq!(number_text(35.0), "35");
        assert_eq!(number_text(0.1 + 0.2), "0.3");
    }
}
