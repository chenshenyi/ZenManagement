//! 閱讀時分頁列可選的按鈕：Zen 跟程式一起裝的 `.adds/zen/tabs.toml`（格式見 Zen 的 `docs/formats.md`）。
//! 選項、顯示的文字、預設與最多幾個都照它，這裡不寫死；舊版 Zen 沒有這個檔時不能改分頁列。

use std::fs;
use std::io::ErrorKind;

use serde::Deserialize;
use toml::Value;

use crate::zen::layout::Layout;

/// Kobo 上 `.adds/zen/` 裡的檔名
pub const FILE: &str = "tabs.toml";
/// 讀得懂的格式版本
const VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Tab {
    /// 寫進 `settings.toml` 的名稱
    pub name: String,
    /// 畫面上的文字
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct TabChoices {
    pub version: u32,
    /// 最多幾個
    pub max: usize,
    /// Zen 沒設定時的按鈕
    pub default: Vec<String>,
    #[serde(rename = "tab")]
    pub tabs: Vec<Tab>,
}

impl TabChoices {
    /// 讀 Kobo 上的清單；沒有檔、格式錯或版本較新時是說明（改不了分頁列）
    pub fn load(layout: &Layout) -> Result<Self, String> {
        let path = layout.program().join(FILE);
        let text = fs::read_to_string(&path).map_err(|error| {
            if error.kind() == ErrorKind::NotFound {
                format!("Kobo 上的 Zen 沒有分頁列的選項清單（{FILE}），先用「安裝 Zen」把 Zen 更新到最新版。")
            } else {
                format!("讀不到 {}：{error}", path.display())
            }
        })?;
        Self::parse(&text).map_err(|error| format!("{} {error}", path.display()))
    }

    fn parse(text: &str) -> Result<Self, String> {
        let choices: Self = toml::from_str(text).map_err(|error| format!("格式錯誤：{error}"))?;
        if choices.version > VERSION {
            return Err(format!("是較新的格式（第 {} 版），請更新 Zen Management。", choices.version));
        }
        Ok(choices)
    }

    /// 名稱或文字對到的按鈕
    pub fn find(&self, word: &str) -> Option<&Tab> {
        self.tabs.iter().find(|tab| tab.name == word || tab.label == word)
    }

    /// 名稱換成畫面上的文字（不認得的原樣）
    pub fn label<'a>(&'a self, name: &'a str) -> &'a str {
        self.tabs.iter().find(|tab| tab.name == name).map_or(name, |tab| tab.label.as_str())
    }

    /// 「目錄、翻轉」或「contents, flip」：逗號、頓號、空白分隔；不認得、重複或太多時拒絕
    pub fn parse_list(&self, key: &str, text: &str) -> Result<Value, String> {
        let mut picked: Vec<&str> = Vec::new();
        for word in text.split([',', '，', '、', ' ', '　']).map(str::trim).filter(|word| !word.is_empty()) {
            let Some(tab) = self.find(word) else {
                return Err(format!("{key} 不認得「{word}」，可選：{}", self.labels()));
            };
            if picked.contains(&tab.name.as_str()) {
                return Err(format!("{key} 的「{word}」重複了"));
            }
            picked.push(&tab.name);
        }
        if picked.is_empty() {
            return Err(format!("{key} 至少要一個；要回到預設請用 reset"));
        }
        if picked.len() > self.max {
            return Err(format!("{key} 最多 {} 個：{text}", self.max));
        }
        Ok(Value::Array(picked.into_iter().map(|name| Value::String(name.to_owned())).collect()))
    }

    /// 名稱的清單換成文字、以頓號連接
    pub fn show(&self, names: &[&str]) -> String {
        names.iter().map(|name| self.label(name)).collect::<Vec<_>>().join("、")
    }

    /// 全部可選的文字
    pub fn labels(&self) -> String {
        self.tabs.iter().map(|tab| tab.label.as_str()).collect::<Vec<_>>().join("、")
    }

    /// 預設的按鈕，以頓號連接
    pub fn default_shown(&self) -> String {
        self.show(&self.default.iter().map(String::as_str).collect::<Vec<_>>())
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// 跟 Zen 發佈的格式相同的清單（合成）
    pub const SAMPLE: &str = "version = 1\nmax = 6\ndefault = [\"contents\", \"bookmarks\", \"jumps\"]\n\n\
        [[tab]]\nname = \"contents\"\nlabel = \"目錄\"\n\n[[tab]]\nname = \"bookmarks\"\nlabel = \"書籤\"\n\n\
        [[tab]]\nname = \"flip\"\nlabel = \"翻轉\"\n\n[[tab]]\nname = \"jumps\"\nlabel = \"跳轉\"\n";

    pub fn sample() -> TabChoices {
        TabChoices::parse(SAMPLE).unwrap()
    }

    #[test]
    fn choices_come_from_the_file_zen_ships() {
        let choices = sample();
        let flipped = choices.parse_list("tabs", "目錄、翻轉, jumps").unwrap();
        assert_eq!(flipped.as_array().map(Vec::len), Some(3));
        assert_eq!(choices.show(&["contents", "flip", "jumps"]), "目錄、翻轉、跳轉", "存名稱、顯示文字");
        assert!(choices.parse_list("tabs", "目錄、目錄").is_err(), "重複");
        assert!(choices.parse_list("tabs", "放大").is_err(), "不認得");
        assert!(choices.parse_list("tabs", "、").is_err(), "空的");
        assert_eq!(choices.default_shown(), "目錄、書籤、跳轉");
        assert!(TabChoices::parse(&SAMPLE.replace("version = 1", "version = 2")).is_err(), "較新的格式");
    }

    #[test]
    fn an_old_zen_without_the_file_cannot_change_tabs() {
        let directory = tempfile::tempdir().unwrap();
        let missing = TabChoices::load(&Layout::of(directory.path())).unwrap_err();
        assert!(missing.contains("安裝 Zen"), "{missing}");
    }
}
