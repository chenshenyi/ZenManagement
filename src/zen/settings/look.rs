//! 設定頁怎麼排：Zen 跟程式一起裝的 `.adds/zen/settings-layout.toml`（格式見 Zen 的 `docs/formats.md`）。
//! 區塊、每個設定的文字與控制項都照它；schema 有、這裡沒列的鍵，或控制項不認得時，照型別挑預設的（見 [`Control::for_key`]）。

use std::fs;
use std::io::ErrorKind;

use serde::Deserialize;
use toml::Value;

use super::schema::{Key, Kind};
use super::shown;
use crate::zen::layout::Layout;

/// Kobo 上 `.adds/zen/` 裡的檔名
pub const FILE: &str = "settings-layout.toml";
/// 讀得懂的格式版本
const VERSION: u32 = 1;

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct Look {
    version: u32,
    #[serde(default, rename = "section")]
    pub sections: Vec<Section>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Section {
    pub title: String,
    #[serde(default)]
    pub caption: String,
    #[serde(default, rename = "item")]
    pub items: Vec<Item>,
}

/// 一個設定的呈現；不認得的欄位略過
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Item {
    pub key: String,
    pub label: String,
    #[serde(default)]
    pub help: String,
    #[serde(default)]
    control: String,
    #[serde(default)]
    options: Vec<Choice>,
    step: Option<Value>,
    #[serde(default)]
    unit: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
struct Choice {
    value: Value,
    label: String,
}

/// 控制項
#[derive(Debug, Clone, PartialEq)]
pub enum Control {
    Switch,
    /// 選單：(存的值, 顯示的文字)
    Select(Vec<(String, String)>),
    /// 加減鈕：每次加減多少、單位
    Stepper {
        step: f64,
        unit: String,
    },
    /// 書庫的自訂欄位
    Field,
    /// 依序挑幾個（清單型）
    Order,
    /// 直接打字；清單型以頓號分隔
    Text,
}

impl Look {
    /// 讀 Kobo 上的 layout；沒有檔、格式錯或版本較新時是說明（設定照型別列在「其他」）
    pub fn load(layout: &Layout) -> Result<Self, String> {
        let path = layout.program().join(FILE);
        let text = fs::read_to_string(&path).map_err(|error| {
            if error.kind() == ErrorKind::NotFound {
                format!("Kobo 上的 Zen 沒有設定頁的排法（{FILE}），設定照型別列出。")
            } else {
                format!("讀不到 {}：{error}", path.display())
            }
        })?;
        Self::parse(&text).map_err(|error| format!("{} {error}", path.display()))
    }

    pub fn parse(text: &str) -> Result<Self, String> {
        let look: Self = toml::from_str(text).map_err(|error| format!("格式錯誤：{error}"))?;
        if look.version > VERSION {
            return Err(format!("是較新的格式（第 {} 版），請更新 Zen Management。", look.version));
        }
        Ok(look)
    }

    pub fn item(&self, key: &str) -> Option<&Item> {
        self.sections.iter().flat_map(|section| &section.items).find(|item| item.key == key)
    }
}

impl Item {
    /// 選項：(存的值, 顯示的文字)
    pub fn labels(&self) -> Vec<(String, String)> {
        self.options.iter().map(|choice| (shown(&choice.value), choice.label.clone())).collect()
    }
}

/// 數字（整數也收）
fn number(value: &Value) -> Option<f64> {
    value.as_float().or_else(|| value.as_integer().and_then(|integer| i32::try_from(integer).ok()).map(f64::from))
}

impl Control {
    /// 這個鍵用哪種控制項：layout 寫的合乎型別就照它，否則照型別挑（小數與清單打字、整數加減鈕）；型別不認得時是 None
    pub fn for_key(key: &Key, item: Option<&Item>) -> Option<Self> {
        let written = item.map_or("", |item| item.control.as_str());
        let labels = item.map_or_else(Vec::new, Item::labels);
        let step = item.and_then(|item| item.step.as_ref()).and_then(number).unwrap_or(1.0);
        let unit = item.map_or_else(String::new, |item| item.unit.clone());
        Some(match (written, &key.kind) {
            (_, Kind::Unsupported(_)) => return None,
            ("select", Kind::Float { .. } | Kind::Integer { .. } | Kind::Choice(_)) if !labels.is_empty() => {
                Self::Select(labels)
            }
            ("stepper", Kind::Float { .. } | Kind::Integer { .. }) | (_, Kind::Integer { .. }) => {
                Self::Stepper { step, unit }
            }
            ("field", Kind::Text) => Self::Field,
            ("order", Kind::List { .. }) => Self::Order,
            (_, Kind::Bool) => Self::Switch,
            (_, Kind::Choice(choices)) => Self::Select(
                choices
                    .iter()
                    .map(|choice| (choice.clone(), super::schema::label(&labels, choice).to_owned()))
                    .collect(),
            ),
            (_, Kind::Float { .. } | Kind::Text | Kind::List { .. }) => Self::Text,
        })
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::zen::settings::schema::tests::sample;

    /// 跟 Zen 發佈的格式相同的 layout（合成）：`sleep-after` 沒列、`light.warmth` 的控制項不認得
    pub const SAMPLE: &str = r#"version = 1

[[section]]
title = "排版"
caption = "只影響 EPUB。"

[[section.item]]
key = "font-size"
label = "字級"
control = "select"
options = [{ value = 32.0, label = "32 px" }, { value = 44.0, label = "44 px" }]

[[section.item]]
key = "rotation"
label = "方向"
help = "閱讀時也能改"
control = "select"
options = [{ value = 0, label = "直式" }, { value = 1, label = "橫式" }]

[[section]]
title = "前光"

[[section.item]]
key = "light.on"
label = "前光"
control = "switch"

[[section.item]]
key = "light.warmth"
label = "色溫"
control = "dial"

[[section.item]]
key = "nothing"
label = "schema 沒有的鍵"
control = "switch"

[[section]]
title = "書庫"

[[section.item]]
key = "sort.by"
label = "排序"
control = "select"
options = [{ value = "recent", label = "最近讀的" }, { value = "added", label = "加入的時間" }]

[[section.item]]
key = "sort.field"
label = "排序用的欄位"
control = "field"

[[section]]
title = "分頁列"

[[section.item]]
key = "tabs"
label = "閱讀時下方的按鈕"
control = "order"
options = [{ value = "contents", label = "目錄" }, { value = "bookmarks", label = "書籤" }, { value = "flip", label = "翻轉" }, { value = "jumps", label = "跳轉" }]
"#;

    pub fn sample_look() -> Look {
        Look::parse(SAMPLE).unwrap()
    }

    #[test]
    fn controls_follow_the_layout_or_fall_back_by_type() {
        let schema = sample();
        let look = sample_look();
        let control = |name: &str| Control::for_key(schema.find(name).unwrap(), look.item(name));
        assert_eq!(
            control("font-size"),
            Some(Control::Select(vec![("32.0".into(), "32 px".into()), ("44.0".into(), "44 px".into())]))
        );
        assert_eq!(
            control("light.warmth"),
            Some(Control::Stepper { step: 1.0, unit: String::new() }),
            "不認得的控制項"
        );
        assert_eq!(control("sleep-after"), Some(Control::Stepper { step: 1.0, unit: String::new() }), "layout 沒列");
        assert_eq!(control("tabs"), Some(Control::Order));
        assert_eq!(control("sort.field"), Some(Control::Field));
        assert_eq!(control("future.color"), None, "型別不認得");
        assert!(Look::parse(&SAMPLE.replace("version = 1", "version = 2")).is_err(), "較新的格式");
    }
}
