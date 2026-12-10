//! Zen 的設定（`.config/zen/settings.toml`）：Zen 讀寫、這裡也改。只改認得的鍵（[`KEYS`]，跟 Zen 的 `data::settings` 一致），
//! 值先照型別與範圍檢查（Zen 讀到型別不對的檔會整個改用預設值）；不認得的鍵原樣保留。寫回經 `zen::storage::write`。
//! 分頁列的按鈕（`tabs`）可選哪些照 Kobo 上 Zen 的清單（`tabs`）。

pub mod tabs;

use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;

use toml::{Table, Value};

use crate::device::database::backup::BackupNaming;
use crate::paths::{Local, SETTINGS_BACKUP_DIR};
use crate::problem::{Outcome, Problem};
use crate::zen::layout::Layout;
use crate::zen::storage::{self, fingerprint};
use tabs::TabChoices;

const NAMING: BackupNaming = BackupNaming { prefix: "settings-", suffix: ".toml" };

/// 值的型別與範圍
#[derive(Debug, Clone, Copy, PartialEq)]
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
    Choice(&'static [&'static str]),
    Text,
    /// 閱讀時分頁列的按鈕：依序挑幾個，存成陣列；選項照 Kobo 上 Zen 的清單（[`TabChoices`]）
    Tabs,
}

/// 一個認得的鍵
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Key {
    /// 以「.」分隔表格，例如 `light.brightness`
    pub name: &'static str,
    pub label: &'static str,
    pub kind: Kind,
    /// Zen 的預設值（顯示用）
    pub default: &'static str,
}

pub const SORT_CHOICES: [&str; 4] = ["recent", "added", "file", "field"];

/// 書庫的篩選（`[filter]`，欄位對應多個值）是 Zen 正式的設定，只在 Zen 上勾選：這裡不列、不改，也不算不認得，原樣保留
pub const FILTER_TABLE: &str = "filter";

pub const KEYS: [Key; 19] = [
    Key {
        name: "font-size", label: "EPUB 字級（像素）", kind: Kind::Float { min: 16.0, max: 160.0 }, default: "44"
    },
    Key {
        name: "line-height",
        label: "行高（字級的倍數，自動換行的行與行）",
        kind: Kind::Float { min: 1.0, max: 3.0 },
        default: "1.6",
    },
    Key {
        name: "paragraph-spacing",
        label: "段距（字級的倍數，換行符之後多空的距離）",
        kind: Kind::Float { min: 0.0, max: 3.0 },
        default: "0",
    },
    Key { name: "vertical", label: "EPUB 直排（由上往下、由右往左）", kind: Kind::Bool, default: "false" },
    Key { name: "margin", label: "留白（像素）", kind: Kind::Integer { min: 0, max: 400 }, default: "80" },
    Key {
        name: "pen-width", label: "手寫筆粗細（像素）", kind: Kind::Float { min: 0.5, max: 30.0 }, default: "4"
    },
    Key {
        name: "full-refresh-every",
        label: "翻幾頁全畫面重刷（0 不做）",
        kind: Kind::Integer { min: 0, max: 100 },
        default: "8",
    },
    Key {
        name: "rotation",
        label: "螢幕方向（0 直式，1～3 順時針轉 90 度的倍數）",
        kind: Kind::Integer { min: 0, max: 3 },
        default: "0",
    },
    Key {
        name: "sleep-after",
        label: "多久沒操作自動休眠（分鐘，0 不自動休眠）",
        kind: Kind::Integer { min: 0, max: 1440 },
        default: "10",
    },
    Key {
        name: "power-off-after",
        label: "休眠後多久沒人叫醒就關機（小時，0 不關機）",
        kind: Kind::Integer { min: 0, max: 720 },
        default: "24",
    },
    Key {
        name: "power-saving",
        label: "省電模式（閱讀時不預先準備下一頁、下一章）",
        kind: Kind::Bool,
        default: "false",
    },
    Key {
        name: "light-off-after",
        label: "多久沒操作先關前光（分鐘，0 不關；有操作就開回來）",
        kind: Kind::Integer { min: 0, max: 1440 },
        default: "0",
    },
    Key {
        name: "tabs", label: "閱讀時下方的按鈕（依序；可選的照 Kobo 上 Zen 的清單）", kind: Kind::Tabs, default: ""
    },
    Key { name: "light.on", label: "前光開著", kind: Kind::Bool, default: "true" },
    Key {
        name: "light.brightness",
        label: "前光亮度（0～100）",
        kind: Kind::Integer { min: 0, max: 100 },
        default: "30",
    },
    Key {
        name: "light.warmth",
        label: "前光色溫（0 最冷～10）",
        kind: Kind::Integer { min: 0, max: 10 },
        default: "3",
    },
    Key {
        name: "sort.by",
        label: "書庫排序（recent、added、file、field）",
        kind: Kind::Choice(&SORT_CHOICES),
        default: "recent",
    },
    Key {
        name: "sort.field", label: "依哪個自訂欄位排序（sort.by = field）", kind: Kind::Text, default: ""
    },
    Key { name: "sort.descending", label: "反向排序", kind: Kind::Bool, default: "false" },
];

pub fn key(name: &str) -> Result<&'static Key, String> {
    KEYS.iter().find(|key| key.name == name).ok_or_else(|| format!("不認得「{name}」（settings 列出全部）"))
}

/// 照型別與範圍把文字轉成值
pub fn parse(key: &Key, raw: &str) -> Result<Value, String> {
    let text = raw.trim();
    match key.kind {
        Kind::Float { min, max } => {
            let number: f64 = text.parse().map_err(|error| format!("{} 要是數字：{raw}（{error}）", key.name))?;
            if (min..=max).contains(&number) {
                Ok(Value::Float(number))
            } else {
                Err(format!("{} 要在 {min}～{max} 之間：{raw}", key.name))
            }
        }
        Kind::Integer { min, max } => {
            let number: i64 = text.parse().map_err(|error| format!("{} 要是整數：{raw}（{error}）", key.name))?;
            if (min..=max).contains(&number) {
                Ok(Value::Integer(number))
            } else {
                Err(format!("{} 要在 {min}～{max} 之間：{raw}", key.name))
            }
        }
        Kind::Bool => match text {
            "true" | "on" | "yes" | "開" => Ok(Value::Boolean(true)),
            "false" | "off" | "no" | "關" => Ok(Value::Boolean(false)),
            _ => Err(format!("{} 要是 true 或 false：{raw}", key.name)),
        },
        Kind::Choice(choices) if choices.contains(&text) => Ok(Value::String(text.to_owned())),
        Kind::Choice(choices) => Err(format!("{} 只能是 {}：{raw}", key.name, choices.join("、"))),
        Kind::Text => Ok(Value::String(text.to_owned())),
        Kind::Tabs => Err(format!("{} 的選項要從 Kobo 上讀（Settings::parse）", key.name)),
    }
}

impl Key {
    /// 預設值的說法（空字串寫「空白」）
    pub const fn default_shown(&self) -> &'static str {
        if self.default.is_empty() { "空白" } else { self.default }
    }
}

/// 顯示用：字串不加引號
pub fn shown(value: &Value) -> String {
    value.as_str().map_or_else(|| value.to_string(), str::to_owned)
}

/// 讀到的設定
#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    pub table: Table,
    pub seen: Option<String>,
    /// Kobo 上 Zen 的分頁列選項；讀不到時是原因
    pub tab_choices: Result<TabChoices, String>,
}

impl Settings {
    /// 沒有檔案是空的（Zen 用預設值）；格式錯時拒絕改寫
    pub fn load(layout: &Layout) -> Outcome<Self> {
        let path = layout.settings();
        let seen = fingerprint(&path)?;
        let table = match fs::read_to_string(&path) {
            Ok(text) => text
                .parse::<Table>()
                .map_err(|error| Problem::Refused(format!("{} 格式錯誤，沒有變更：{error}", path.display())))?,
            Err(error) if error.kind() == ErrorKind::NotFound => Table::new(),
            Err(error) => return Err(Problem::Fatal(format!("讀不到 {}：{error}", path.display()))),
        };
        Ok(Self { table, seen, tab_choices: TabChoices::load(layout) })
    }

    /// 照型別與範圍把文字轉成值；分頁列照 Kobo 上的清單
    pub fn parse(&self, key: &Key, raw: &str) -> Result<Value, String> {
        match key.kind {
            Kind::Tabs => self.tab_choices.as_ref().map_err(Clone::clone)?.parse_list(key.name, raw.trim()),
            Kind::Float { .. } | Kind::Integer { .. } | Kind::Bool | Kind::Choice(_) | Kind::Text => parse(key, raw),
        }
    }

    /// 顯示用：分頁列換成畫面上的文字、以頓號連接，其他同 [`shown`]
    pub fn show(&self, key: &Key, value: &Value) -> String {
        match (key.kind, value.as_array(), &self.tab_choices) {
            (Kind::Tabs, Some(items), Ok(choices)) => {
                choices.show(&items.iter().filter_map(Value::as_str).collect::<Vec<_>>())
            }
            _ => shown(value),
        }
    }

    /// 預設值的說法（空字串寫「空白」；分頁列照 Kobo 上的清單）
    pub fn default_shown(&self, key: &Key) -> String {
        match (key.kind, &self.tab_choices) {
            (Kind::Tabs, Ok(choices)) => choices.default_shown(),
            (Kind::Tabs, Err(_)) => "（Kobo 上的 Zen 沒有清單）".to_owned(),
            _ => key.default_shown().to_owned(),
        }
    }

    /// 閱讀時分頁列的按鈕（名稱，由左到右）：跟 Zen 一樣略過不認得的，一個都沒有時是預設；沒有清單時是空的
    pub fn tabs(&self) -> Vec<String> {
        let Ok(choices) = &self.tab_choices else { return Vec::new() };
        let mut names: Vec<String> = Vec::new();
        for item in self.get("tabs").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str) {
            if choices.tabs.iter().any(|tab| tab.name == item) && !names.iter().any(|name| name == item) {
                names.push(item.to_owned());
            }
        }
        if names.is_empty() {
            return choices.default.clone();
        }
        names
    }

    /// 目前的值；沒寫的是 None（Zen 用預設值）
    pub fn get(&self, name: &str) -> Option<&Value> {
        let mut parts = name.split('.');
        let first = parts.next()?;
        parts.try_fold(self.table.get(first)?, |value, part| value.as_table()?.get(part))
    }

    /// 不認得的鍵與原始值（TOML 的寫法）：上層的鍵，或表格裡的一層（`light.schedule`）；寫回時原樣保留。
    /// 書庫的篩選（[`FILTER_TABLE`]）由 Zen 管，不算
    pub fn unknown(&self) -> Vec<(String, String)> {
        self.table
            .iter()
            .filter(|(name, _)| name.as_str() != FILTER_TABLE)
            .flat_map(|(name, value)| {
                value.as_table().map_or_else(
                    || vec![(name.clone(), value.to_string())],
                    |inner| inner.iter().map(|(child, raw)| (format!("{name}.{child}"), raw.to_string())).collect(),
                )
            })
            .filter(|(name, _)| key(name).is_err())
            .collect()
    }

    /// 設定一個值；上層不是表格（例如舊版的 `sort = "recent"`）時換成表格
    pub fn set(&mut self, name: &str, value: Value) {
        let parts: Vec<&str> = name.split('.').collect();
        let Some((last, parents)) = parts.split_last() else { return };
        let mut table = &mut self.table;
        for part in parents {
            let entry = table.entry((*part).to_owned()).or_insert_with(|| Value::Table(Table::new()));
            if !entry.is_table() {
                *entry = Value::Table(Table::new());
            }
            let Value::Table(inner) = entry else { return };
            table = inner;
        }
        table.insert((*last).to_owned(), value);
    }

    /// 拿掉一個值（Zen 用預設值）；空了的表格一起拿掉
    pub fn reset(&mut self, name: &str) -> bool {
        match name.split_once('.') {
            None => self.table.remove(name).is_some(),
            Some((parent, child)) => {
                let Some(Value::Table(inner)) = self.table.get_mut(parent) else { return false };
                let removed = inner.remove(child).is_some();
                if inner.is_empty() {
                    self.table.remove(parent);
                }
                removed
            }
        }
    }

    pub fn store(&self, layout: &Layout, local: &Local) -> Outcome<Option<PathBuf>> {
        let text = toml::to_string_pretty(&self.table).map_err(|error| Problem::Fatal(error.to_string()))?;
        let backups = local.backups.join(SETTINGS_BACKUP_DIR);
        let target = layout.settings();
        storage::write(&storage::Write {
            target: &target,
            bytes: text.as_bytes(),
            seen: self.seen.as_deref(),
            backups: &backups,
            naming: NAMING,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn find(name: &str) -> &'static Key {
        key(name).unwrap()
    }

    #[test]
    fn values_are_checked_by_type_and_range() {
        assert_eq!(parse(find("font-size"), "50"), Ok(Value::Float(50.0)), "整數寫成浮點數，Zen 的 f32 才讀得懂");
        assert!(parse(find("font-size"), "大").is_err());
        assert!(parse(find("rotation"), "4").is_err());
        assert_eq!(parse(find("sleep-after"), "30"), Ok(Value::Integer(30)));
        assert!(parse(find("sleep-after"), "-1").is_err());
        assert_eq!(parse(find("light.on"), "off"), Ok(Value::Boolean(false)));
        assert!(parse(find("sort.by"), "title").is_err());
        assert!(key("unknown").is_err());
    }

    #[test]
    fn tabs_follow_the_list_on_the_kobo() {
        let tabs = find("tabs");
        let mut settings = Settings { table: Table::new(), seen: None, tab_choices: Ok(tabs::tests::sample()) };
        assert_eq!(settings.tabs(), ["contents", "bookmarks", "jumps"], "沒設定時是清單的預設");
        let flipped = settings.parse(tabs, "目錄、翻轉").unwrap();
        assert_eq!(settings.show(tabs, &flipped), "目錄、翻轉");
        settings.set("tabs", flipped);
        assert_eq!(settings.tabs(), ["contents", "flip"]);
        settings.tab_choices = Err("沒有清單".to_owned());
        assert_eq!(settings.parse(tabs, "目錄"), Err("沒有清單".to_owned()), "舊版 Zen：不能改");
        assert_eq!(settings.tabs(), Vec::<String>::new());
    }

    #[test]
    fn keeps_unknown_keys_and_replaces_old_sort_string() {
        let directory = tempfile::tempdir().unwrap();
        let layout = Layout::of(directory.path());
        fs::create_dir_all(&layout.config).unwrap();
        fs::write(
            layout.settings(),
            "font-size = 44.0\nsort = \"recent\"\nfuture-key = 1\n\n[light]\non = true\n\n[filter]\nauthor = [\"x\"]\nfield = \"a\"\n",
        )
            .unwrap();
        let mut settings = Settings::load(&layout).unwrap();
        assert_eq!(settings.get("light.on"), Some(&Value::Boolean(true)));
        let unknown = vec![("future-key".to_owned(), "1".to_owned()), ("sort".to_owned(), "\"recent\"".to_owned())];
        assert_eq!(
            settings.unknown(),
            unknown,
            "原始值照 TOML 的寫法；filter（含舊版的 field／value）由 Zen 管，不算不認得"
        );
        settings.set("sort.by", Value::String("added".to_owned()));
        settings.set("light.warmth", Value::Integer(5));
        assert!(settings.reset("font-size"));
        let local = Local::under(&directory.path().join("mac"));
        assert!(settings.store(&layout, &local).unwrap().is_some(), "原本有檔就有備份");
        let text = fs::read_to_string(layout.settings()).unwrap();
        let written: Table = text.parse().unwrap();
        assert_eq!(written["future-key"], Value::Integer(1), "{text}");
        assert_eq!(written["sort"]["by"], Value::String("added".to_owned()));
        assert_eq!(written["light"]["warmth"], Value::Integer(5));
        assert!(!written.contains_key("font-size"));
    }
}
