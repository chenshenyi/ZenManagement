//! Zen 的設定（`.config/zen/settings.toml`）：Zen 讀寫、這裡也改。哪些鍵、型別與範圍照 Kobo 上 Zen 附的 schema（[`schema`]），
//! 設定頁怎麼排照 layout（[`look`]），這裡不寫死；值先照型別與範圍檢查（Zen 讀到型別不對的檔會整個改用預設值），
//! 不認得的鍵原樣保留。寫回經 `zen::storage::write`。

pub mod look;
pub mod schema;

use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;

use toml::{Table, Value};

use crate::device::database::backup::BackupNaming;
use crate::paths::{Local, SETTINGS_BACKUP_DIR};
use crate::problem::{Outcome, Problem};
use crate::zen::layout::Layout;
use crate::zen::storage::{self, fingerprint};
use look::{Item, Look};
use schema::{Key, Kind, Schema};

const NAMING: BackupNaming = BackupNaming { prefix: "settings-", suffix: ".toml" };

/// layout 沒列的鍵放在這一區
pub const OTHER_SECTION: &str = "其他";

/// 顯示用：字串不加引號
pub fn shown(value: &Value) -> String {
    value.as_str().map_or_else(|| value.to_string(), str::to_owned)
}

/// 設定頁的一區：標題、說明與依序的鍵（layout 沒列的鍵沒有 [`Item`]）
#[derive(Debug, Clone, PartialEq)]
pub struct Group<'a> {
    pub title: &'a str,
    pub caption: &'a str,
    pub entries: Vec<(&'a Key, Option<&'a Item>)>,
}

/// 讀到的設定
#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    pub table: Table,
    pub seen: Option<String>,
    pub schema: Schema,
    pub look: Look,
    /// layout 讀不到時的原因（設定照型別列在「其他」）
    pub look_note: Option<String>,
}

impl Settings {
    /// 沒有檔案是空的（Zen 用預設值）；格式錯，或 Kobo 上的 Zen 沒有 schema（舊版）時拒絕改寫
    pub fn load(layout: &Layout) -> Outcome<Self> {
        let schema = Schema::load(layout).map_err(Problem::Refused)?;
        let (look, look_note) =
            Look::load(layout).map_or_else(|note| (Look::default(), Some(note)), |look| (look, None));
        let path = layout.settings();
        let seen = fingerprint(&path)?;
        let table = match fs::read_to_string(&path) {
            Ok(text) => text
                .parse::<Table>()
                .map_err(|error| Problem::Refused(format!("{} 格式錯誤，沒有變更：{error}", path.display())))?,
            Err(error) if error.kind() == ErrorKind::NotFound => Table::new(),
            Err(error) => return Err(Problem::Fatal(format!("讀不到 {}：{error}", path.display()))),
        };
        Ok(Self { table, seen, schema, look, look_note })
    }

    /// 能改的鍵（不認得的型別是錯誤）
    pub fn key(&self, name: &str) -> Result<&Key, String> {
        self.schema.key(name)
    }

    /// 清單型的值在畫面上的文字（layout 的選項）
    fn labels(&self, key: &Key) -> Vec<(String, String)> {
        self.look.item(&key.name).map_or_else(Vec::new, Item::labels)
    }

    /// 照型別與範圍把文字轉成值；清單型也收畫面上的文字
    pub fn parse(&self, key: &Key, raw: &str) -> Result<Value, String> {
        key.parse(raw, &self.labels(key))
    }

    /// 顯示用：清單型換成畫面上的文字、以頓號連接，其他同 [`shown`]
    pub fn show(&self, key: &Key, value: &Value) -> String {
        match (&key.kind, value.as_array()) {
            (Kind::List { .. }, Some(items)) => {
                let labels = self.labels(key);
                let names = items.iter().filter_map(Value::as_str).map(|name| schema::label(&labels, name));
                names.collect::<Vec<_>>().join("、")
            }
            _ => shown(value),
        }
    }

    /// 預設值的說法（空字串寫「空白」）
    pub fn default_shown(&self, key: &Key) -> String {
        match &key.default {
            None => "（Zen 沒有寫）".to_owned(),
            Some(Value::String(text)) if text.is_empty() => "空白".to_owned(),
            Some(value) => self.show(key, value),
        }
    }

    /// 清單型目前的值：跟 Zen 一樣略過不認得與重複的，一個都沒有時是預設
    pub fn list(&self, key: &Key) -> Vec<String> {
        let Kind::List { choices, .. } = &key.kind else { return Vec::new() };
        let strings = |value: Option<&Value>| -> Vec<String> {
            let mut names: Vec<String> = Vec::new();
            for item in value.and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str) {
                if choices.iter().any(|choice| choice == item) && !names.iter().any(|name| name == item) {
                    names.push(item.to_owned());
                }
            }
            names
        };
        let names = strings(self.get(&key.name));
        if names.is_empty() { strings(key.default.as_ref()) } else { names }
    }

    /// 依 layout 分區的鍵；layout 沒列、型別認得的鍵放最後的「其他」。schema 沒有的、型別不認得的不列
    pub fn groups(&self) -> Vec<Group<'_>> {
        let editable = |name: &str| self.key(name).ok();
        let mut groups: Vec<Group<'_>> = self
            .look
            .sections
            .iter()
            .map(|section| Group {
                title: &section.title,
                caption: &section.caption,
                entries: section.items.iter().filter_map(|item| Some((editable(&item.key)?, Some(item)))).collect(),
            })
            .filter(|group| !group.entries.is_empty())
            .collect();
        let rest: Vec<(&Key, Option<&Item>)> = self
            .schema
            .keys
            .iter()
            .filter(|key| !matches!(key.kind, Kind::Unsupported(_)) && self.look.item(&key.name).is_none())
            .map(|key| (key, None))
            .collect();
        if !rest.is_empty() {
            groups.push(Group {
                title: OTHER_SECTION, caption: "Zen 有、但沒說怎麼排的設定。", entries: rest
            });
        }
        groups
    }

    /// 目前的值；沒寫的是 None（Zen 用預設值）
    pub fn get(&self, name: &str) -> Option<&Value> {
        let mut parts = name.split('.');
        let first = parts.next()?;
        parts.try_fold(self.table.get(first)?, |value, part| value.as_table()?.get(part))
    }

    /// 不認得的鍵與原始值（TOML 的寫法）：上層的鍵，或表格裡的一層（`light.schedule`）；寫回時原樣保留。
    /// schema 有、但型別不認得的也算；Zen 自己管的表格（`managed`，例如書庫的篩選）不算
    pub fn unknown(&self) -> Vec<(String, String)> {
        self.table
            .iter()
            .filter(|(name, _)| !self.schema.managed.contains(name))
            .flat_map(|(name, value)| {
                value.as_table().map_or_else(
                    || vec![(name.clone(), value.to_string())],
                    |inner| inner.iter().map(|(child, raw)| (format!("{name}.{child}"), raw.to_string())).collect(),
                )
            })
            .filter(|(name, _)| self.key(name).is_err())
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
pub mod tests {
    use super::*;

    /// 假 Kobo 上放好 Zen 附的 schema 與 layout（合成的樣本）
    pub fn install_samples(layout: &Layout) {
        fs::create_dir_all(layout.program()).unwrap();
        fs::write(layout.program().join(schema::FILE), schema::tests::SAMPLE).unwrap();
        fs::write(layout.program().join(look::FILE), look::tests::SAMPLE).unwrap();
    }

    fn sample() -> Settings {
        Settings {
            table: Table::new(),
            seen: None,
            schema: schema::tests::sample(),
            look: look::tests::sample_look(),
            look_note: None,
        }
    }

    #[test]
    fn lists_follow_the_schema_and_show_layout_labels() {
        let mut settings = sample();
        let tabs = settings.key("tabs").unwrap().clone();
        assert_eq!(settings.list(&tabs), ["contents", "bookmarks", "jumps"], "沒設定時是 schema 的預設");
        assert_eq!(settings.default_shown(&tabs), "目錄、書籤、跳轉");
        let flipped = settings.parse(&tabs, "目錄、翻轉").unwrap();
        assert_eq!(settings.show(&tabs, &flipped), "目錄、翻轉");
        settings.set("tabs", flipped);
        assert_eq!(settings.list(&tabs), ["contents", "flip"]);
        let sort_field = settings.key("sort.field").unwrap().clone();
        assert_eq!(settings.default_shown(&sort_field), "空白");
    }

    #[test]
    fn groups_follow_the_layout_and_the_rest_go_last() {
        let settings = sample();
        let groups = settings.groups();
        let titles: Vec<&str> = groups.iter().map(|group| group.title).collect();
        assert_eq!(titles, ["排版", "前光", "書庫", "分頁列", OTHER_SECTION]);
        let keys = |index: usize| groups[index].entries.iter().map(|(key, _)| key.name.as_str()).collect::<Vec<_>>();
        assert_eq!(keys(1), ["light.on", "light.warmth"], "schema 沒有的鍵略過");
        assert_eq!(keys(4), ["sleep-after"], "layout 沒列的；型別不認得的不列");
    }

    #[test]
    fn keeps_unknown_keys_and_replaces_old_sort_string() {
        let directory = tempfile::tempdir().unwrap();
        let layout = Layout::of(directory.path());
        install_samples(&layout);
        fs::create_dir_all(&layout.config).unwrap();
        fs::write(
            layout.settings(),
            "font-size = 44.0\nsort = \"recent\"\nfuture-key = 1\n\n[future]\ncolor = \"blue\"\n\n[light]\non = true\n\n\
             [filter]\nauthor = [\"x\"]\nfield = \"a\"\n",
        )
        .unwrap();
        let mut settings = Settings::load(&layout).unwrap();
        assert_eq!(settings.get("light.on"), Some(&Value::Boolean(true)));
        let unknown = vec![
            ("future.color".to_owned(), "\"blue\"".to_owned()),
            ("future-key".to_owned(), "1".to_owned()),
            ("sort".to_owned(), "\"recent\"".to_owned()),
        ];
        assert_eq!(
            settings.unknown(),
            unknown,
            "原始值照 TOML 的寫法；型別不認得的也列；filter（含舊版的 field／value）由 Zen 管，不算不認得"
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

    #[test]
    fn an_old_zen_without_the_schema_is_refused_and_a_missing_layout_is_noted() {
        let directory = tempfile::tempdir().unwrap();
        let layout = Layout::of(directory.path());
        assert!(matches!(Settings::load(&layout), Err(Problem::Refused(reason)) if reason.contains("安裝 Zen")));
        install_samples(&layout);
        fs::remove_file(layout.program().join(look::FILE)).unwrap();
        let settings = Settings::load(&layout).unwrap();
        assert!(settings.look_note.is_some());
        assert_eq!(settings.groups().len(), 1, "全部在「其他」");
    }
}
