//! 每個設定的型別、範圍與預設：Zen 跟程式一起裝的 `.adds/zen/settings-schema.toml`（格式見 Zen 的 `docs/formats.md`）。
//! 這裡不寫死鍵；Zen 加設定時只要型別是這裡認得的，就不必更新 Zen Management。不認得的型別只列出、可以移除，不能改。

use std::fs;
use std::io::ErrorKind;

use serde::Deserialize;
use toml::Value;

use crate::zen::layout::Layout;

/// Kobo 上 `.adds/zen/` 裡的檔名
pub const FILE: &str = "settings-schema.toml";
/// 讀得懂的格式版本
const VERSION: u32 = 1;

/// 值的型別與範圍
#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    Float {
        min: f64,
        max: f64,
    },
    Integer {
        min: i64,
        max: i64,
    },
    Bool,
    Choice(Vec<String>),
    Text,
    /// 依序挑幾個、不重複，存成陣列（例如分頁列的按鈕）
    List {
        choices: Vec<String>,
        max_items: usize,
    },
    /// 這版不認得的型別（或少了必要的欄位）：Zen 寫的 `type`
    Unsupported(String),
}

/// 一個鍵
#[derive(Debug, Clone, PartialEq)]
pub struct Key {
    /// 以「.」分隔表格，例如 `light.brightness`
    pub name: String,
    pub kind: Kind,
    /// Zen 沒寫這個鍵時用的值
    pub default: Option<Value>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Schema {
    pub keys: Vec<Key>,
    /// Zen 自己管的表格（例如書庫的篩選 `filter`）：不列、不改，也不算不認得
    pub managed: Vec<String>,
}

#[derive(Deserialize)]
struct RawSchema {
    version: u32,
    #[serde(default)]
    managed: Vec<String>,
    #[serde(default, rename = "key")]
    keys: Vec<RawKey>,
}

/// 檔案裡的一個鍵；不認得的欄位略過
#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
struct RawKey {
    name: String,
    #[serde(rename = "type")]
    kind: String,
    min: Option<Value>,
    max: Option<Value>,
    #[serde(default)]
    choices: Vec<String>,
    max_items: Option<usize>,
    default: Option<Value>,
}

/// 數字（整數也收）
fn number(value: Option<&Value>) -> Option<f64> {
    let value = value?;
    value.as_float().or_else(|| value.as_integer().and_then(|integer| i32::try_from(integer).ok()).map(f64::from))
}

impl RawKey {
    fn kind(&self) -> Kind {
        let incomplete = || Kind::Unsupported(format!("{}（欄位不齊）", self.kind));
        match self.kind.as_str() {
            "float" => match (number(self.min.as_ref()), number(self.max.as_ref())) {
                (Some(min), Some(max)) => Kind::Float { min, max },
                _ => incomplete(),
            },
            "integer" => {
                match (self.min.as_ref().and_then(Value::as_integer), self.max.as_ref().and_then(Value::as_integer)) {
                    (Some(min), Some(max)) => Kind::Integer { min, max },
                    _ => incomplete(),
                }
            }
            "bool" => Kind::Bool,
            "text" => Kind::Text,
            "choice" if !self.choices.is_empty() => Kind::Choice(self.choices.clone()),
            "list" => match self.max_items {
                Some(max_items) if !self.choices.is_empty() => Kind::List { choices: self.choices.clone(), max_items },
                _ => incomplete(),
            },
            "choice" => incomplete(),
            other => Kind::Unsupported(other.to_owned()),
        }
    }
}

impl Schema {
    /// 讀 Kobo 上的 schema；沒有檔、格式錯或版本較新時是說明（不能改設定）
    pub fn load(layout: &Layout) -> Result<Self, String> {
        let path = layout.program().join(FILE);
        let text = fs::read_to_string(&path).map_err(|error| {
            if error.kind() == ErrorKind::NotFound {
                format!("Kobo 上的 Zen 沒有設定的說明檔（{FILE}），先用「安裝 Zen」把 Zen 更新到最新版。")
            } else {
                format!("讀不到 {}：{error}", path.display())
            }
        })?;
        Self::parse(&text).map_err(|error| format!("{} {error}", path.display()))
    }

    pub fn parse(text: &str) -> Result<Self, String> {
        let raw: RawSchema = toml::from_str(text).map_err(|error| format!("格式錯誤：{error}"))?;
        if raw.version > VERSION {
            return Err(format!("是較新的格式（第 {} 版），請更新 Zen Management。", raw.version));
        }
        let keys =
            raw.keys.iter().map(|key| Key { name: key.name.clone(), kind: key.kind(), default: key.default.clone() });
        Ok(Self { keys: keys.collect(), managed: raw.managed })
    }

    /// 這個鍵（型別不認得的也算）
    pub fn find(&self, name: &str) -> Option<&Key> {
        self.keys.iter().find(|key| key.name == name)
    }

    /// 能改的鍵
    pub fn key(&self, name: &str) -> Result<&Key, String> {
        match self.find(name) {
            Some(Key { kind: Kind::Unsupported(kind), .. }) => {
                Err(format!("{name} 的型別「{kind}」這版不認得，只能 reset；請更新 Zen Management。"))
            }
            Some(key) => Ok(key),
            None => Err(format!("不認得「{name}」（settings 列出全部）")),
        }
    }
}

impl Key {
    /// 照型別與範圍把文字轉成值；`labels` 是清單型（`list`）每個值畫面上的文字
    pub fn parse(&self, raw: &str, labels: &[(String, String)]) -> Result<Value, String> {
        let text = raw.trim();
        let name = &self.name;
        match &self.kind {
            Kind::Float { min, max } => {
                let number: f64 = text.parse().map_err(|error| format!("{name} 要是數字：{raw}（{error}）"))?;
                if (*min..=*max).contains(&number) {
                    Ok(Value::Float(number))
                } else {
                    Err(format!("{name} 要在 {min}～{max} 之間：{raw}"))
                }
            }
            Kind::Integer { min, max } => {
                let number: i64 = text.parse().map_err(|error| format!("{name} 要是整數：{raw}（{error}）"))?;
                if (*min..=*max).contains(&number) {
                    Ok(Value::Integer(number))
                } else {
                    Err(format!("{name} 要在 {min}～{max} 之間：{raw}"))
                }
            }
            Kind::Bool => match text {
                "true" | "on" | "yes" | "開" => Ok(Value::Boolean(true)),
                "false" | "off" | "no" | "關" => Ok(Value::Boolean(false)),
                _ => Err(format!("{name} 要是 true 或 false：{raw}")),
            },
            Kind::Choice(choices) if choices.iter().any(|choice| choice == text) => Ok(Value::String(text.to_owned())),
            Kind::Choice(choices) => Err(format!("{name} 只能是 {}：{raw}", choices.join("、"))),
            Kind::Text => Ok(Value::String(text.to_owned())),
            Kind::List { choices, max_items } => parse_list(name, choices, *max_items, labels, text),
            Kind::Unsupported(kind) => Err(format!("{name} 的型別「{kind}」這版不認得；請更新 Zen Management。")),
        }
    }
}

/// 值換成畫面上的文字（沒有文字的原樣）
pub fn label<'a>(labels: &'a [(String, String)], value: &'a str) -> &'a str {
    labels.iter().find(|(stored, _)| stored == value).map_or(value, |(_, label)| label.as_str())
}

/// 「目錄、翻轉」或「contents, flip」：逗號、頓號、空白分隔；不認得、重複或太多時拒絕
fn parse_list(
    name: &str,
    choices: &[String],
    max_items: usize,
    labels: &[(String, String)],
    text: &str,
) -> Result<Value, String> {
    let mut picked: Vec<&str> = Vec::new();
    for word in text.split([',', '，', '、', ' ', '　']).map(str::trim).filter(|word| !word.is_empty()) {
        let Some(choice) = choices.iter().find(|choice| *choice == word || label(labels, choice) == word) else {
            let all: Vec<&str> = choices.iter().map(|choice| label(labels, choice)).collect();
            return Err(format!("{name} 不認得「{word}」，可選：{}", all.join("、")));
        };
        if picked.contains(&choice.as_str()) {
            return Err(format!("{name} 的「{word}」重複了"));
        }
        picked.push(choice);
    }
    if picked.is_empty() {
        return Err(format!("{name} 至少要一個；要回到預設請用 reset"));
    }
    if picked.len() > max_items {
        return Err(format!("{name} 最多 {max_items} 個：{text}"));
    }
    Ok(Value::Array(picked.into_iter().map(|choice| Value::String(choice.to_owned())).collect()))
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// 跟 Zen 發佈的格式相同的 schema（合成，只列幾個鍵）
    pub const SAMPLE: &str = r#"version = 1
managed = ["filter"]

[[key]]
name = "font-size"
type = "float"
min = 16.0
max = 160.0
default = 44.0

[[key]]
name = "rotation"
type = "integer"
min = 0
max = 3
default = 0

[[key]]
name = "sleep-after"
type = "integer"
min = 0
max = 1440
default = 10

[[key]]
name = "tabs"
type = "list"
choices = ["contents", "bookmarks", "flip", "jumps"]
max-items = 3
default = ["contents", "bookmarks", "jumps"]

[[key]]
name = "light.on"
type = "bool"
default = true

[[key]]
name = "light.warmth"
type = "integer"
min = 0
max = 10
default = 3

[[key]]
name = "sort.by"
type = "choice"
choices = ["recent", "added"]
default = "recent"

[[key]]
name = "sort.field"
type = "text"
default = ""

[[key]]
name = "future.color"
type = "color"
default = "red"
"#;

    pub fn sample() -> Schema {
        Schema::parse(SAMPLE).unwrap()
    }

    fn find(name: &str) -> Key {
        sample().key(name).unwrap().clone()
    }

    #[test]
    fn values_are_checked_by_type_and_range() {
        assert_eq!(find("font-size").parse("50", &[]), Ok(Value::Float(50.0)), "整數寫成浮點數，Zen 的 f32 才讀得懂");
        assert!(find("font-size").parse("大", &[]).is_err());
        assert!(find("rotation").parse("4", &[]).is_err());
        assert_eq!(find("sleep-after").parse("30", &[]), Ok(Value::Integer(30)));
        assert!(find("sleep-after").parse("-1", &[]).is_err());
        assert_eq!(find("light.on").parse("off", &[]), Ok(Value::Boolean(false)));
        assert!(find("sort.by").parse("title", &[]).is_err());
        assert!(sample().key("unknown").is_err());
    }

    #[test]
    fn lists_take_names_or_labels() {
        let labels = vec![("contents".to_owned(), "目錄".to_owned()), ("flip".to_owned(), "翻轉".to_owned())];
        let tabs = find("tabs");
        let flipped = tabs.parse("目錄、flip", &labels).unwrap();
        assert_eq!(flipped, Value::Array(vec![Value::String("contents".into()), Value::String("flip".into())]));
        assert!(tabs.parse("目錄、contents", &labels).is_err(), "重複");
        assert!(tabs.parse("放大", &labels).is_err(), "不認得");
        assert!(tabs.parse("、", &labels).is_err(), "空的");
        assert!(tabs.parse("contents bookmarks flip jumps", &labels).is_err(), "太多");
    }

    #[test]
    fn unknown_types_are_listed_but_not_changed_and_newer_formats_are_refused() {
        let schema = sample();
        assert_eq!(schema.find("future.color").map(|key| &key.kind), Some(&Kind::Unsupported("color".to_owned())));
        assert!(schema.key("future.color").unwrap_err().contains("reset"));
        let broken = Schema::parse("version = 1\n[[key]]\nname = \"x\"\ntype = \"integer\"\nmin = 0\n").unwrap();
        assert!(matches!(broken.keys[0].kind, Kind::Unsupported(_)), "少了 max");
        assert!(Schema::parse(&SAMPLE.replace("version = 1", "version = 2")).is_err(), "較新的格式");
    }

    #[test]
    fn an_old_zen_without_the_file_cannot_change_settings() {
        let directory = tempfile::tempdir().unwrap();
        let missing = Schema::load(&Layout::of(directory.path())).unwrap_err();
        assert!(missing.contains("安裝 Zen"), "{missing}");
    }
}
