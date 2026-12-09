//! Zen 的書目（`library.json`）：Zen Management 寫、Zen 只讀。欄位全部由使用者定義（名稱、文字或數字、
//! 能不能多個值、怎麼顯示），每本書記各欄位的值。格式見 Zen 的 `docs/formats.md`「library.json」，兩邊要一致。

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::device::database::backup::BackupNaming;
use crate::paths::{CATALOG_BACKUP_DIR, Local};
use crate::problem::{Outcome, Problem};
use crate::zen::layout::Layout;
use crate::zen::storage::{self, fingerprint};

/// 這版寫的格式
pub const VERSION: u32 = 1;
const NAMING: BackupNaming = BackupNaming { prefix: "library-", suffix: ".json" };

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FieldType {
    #[default]
    Text,
    Number,
}

/// Zen 書庫一列怎麼顯示這個欄位
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Show {
    /// 當書名（大字）
    Title,
    /// 書名下面的小字
    Detail,
    /// 不顯示（仍可排序、篩選）
    #[default]
    None,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Field {
    pub name: String,
    #[serde(default, rename = "type")]
    pub kind: FieldType,
    #[serde(default)]
    pub multiple: bool,
    #[serde(default)]
    pub show: Show,
    /// 能不能用來篩選（書名、ISBN 這種每本都不同的欄位關掉；預設可以）
    #[serde(default = "yes")]
    pub filter: bool,
}

const fn yes() -> bool {
    true
}

/// 欄位的一個值
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Value {
    Number(f64),
    Text(String),
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Number(number) => write!(f, "{number}"),
            Self::Text(text) => f.write_str(text),
        }
    }
}

/// 一本書的紀錄
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    /// 書檔內容算出的識別碼（`identity`）
    pub id: String,
    /// 相對於 `books/`，以「/」分隔
    pub file: String,
    /// 加入書庫的時間（Unix 秒）
    #[serde(default)]
    pub added: u64,
    /// 欄位名稱 → 值；沒有值的欄位不寫
    #[serde(default)]
    pub values: BTreeMap<String, Vec<Value>>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Catalog {
    #[serde(default)]
    pub version: u32,
    #[serde(default)]
    pub fields: Vec<Field>,
    #[serde(default)]
    pub books: Vec<Entry>,
}

/// 讀到的書目與讀取時的雜湊（寫回前比對，沒有檔案是 None）
#[derive(Debug, Clone, PartialEq)]
pub struct Loaded {
    pub catalog: Catalog,
    pub seen: Option<String>,
}

impl Catalog {
    /// 讀 Kobo 上的書目；沒有檔案是空的書目。格式錯或版本比這版新時拒絕（避免寫回時弄丟內容）
    pub fn load(layout: &Layout) -> Outcome<Loaded> {
        let path = layout.catalog();
        let shown = path.display();
        let seen = fingerprint(&path)?;
        let bytes = match fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == ErrorKind::NotFound => {
                return Ok(Loaded { catalog: Self { version: VERSION, ..Self::default() }, seen: None });
            }
            Err(error) => return Err(Problem::Fatal(format!("讀不到 {shown}：{error}"))),
        };
        let catalog: Self = serde_json::from_slice(&bytes)
            .map_err(|error| Problem::Refused(format!("{shown} 格式錯誤，沒有變更：{error}")))?;
        if catalog.version > VERSION {
            return Err(Problem::Refused(format!(
                "{shown} 是較新的格式（第 {} 版），請更新 Zen Management。",
                catalog.version
            )));
        }
        catalog.check().map_err(|reason| Problem::Refused(format!("{shown} 內容不一致，沒有變更：{reason}")))?;
        Ok(Loaded { catalog, seen })
    }

    /// 檢查後寫回 Kobo；成功時回傳備份（原本沒有書目時是 None）
    pub fn store(&self, layout: &Layout, local: &Local, seen: Option<&str>) -> Outcome<Option<PathBuf>> {
        self.check().map_err(|reason| Problem::Fatal(format!("書目內容不一致，沒有寫入：{reason}")))?;
        let mut catalog = self.clone();
        catalog.version = VERSION;
        let mut bytes = serde_json::to_vec_pretty(&catalog).map_err(|error| Problem::Fatal(error.to_string()))?;
        bytes.push(b'\n');
        let backups = local.backups.join(CATALOG_BACKUP_DIR);
        let target = layout.catalog();
        storage::write(&storage::Write { target: &target, bytes: &bytes, seen, backups: &backups, naming: NAMING })
    }

    pub fn field(&self, name: &str) -> Option<&Field> {
        self.fields.iter().find(|field| field.name == name)
    }

    /// 書目自己的規則：欄位名稱不空、不重複；書的識別碼與檔案不重複；值只用定義過的欄位、
    /// 單一值的欄位最多一個值、數字欄位只放數字、文字欄位只放文字、沒有空的值陣列
    pub fn check(&self) -> Result<(), String> {
        let mut names = BTreeSet::new();
        for field in &self.fields {
            if field.name.trim().is_empty() {
                return Err("有欄位沒有名稱".to_owned());
            }
            if !names.insert(field.name.as_str()) {
                return Err(format!("欄位「{}」重複", field.name));
            }
        }
        let mut ids = BTreeSet::new();
        let mut files = BTreeSet::new();
        for book in &self.books {
            if !ids.insert(book.id.as_str()) {
                return Err(format!("識別碼 {} 重複", book.id));
            }
            if !files.insert(book.file.as_str()) {
                return Err(format!("書檔 {} 重複", book.file));
            }
            for (name, values) in &book.values {
                let field = self.field(name).ok_or_else(|| format!("{} 用了沒定義的欄位「{name}」", book.file))?;
                if values.is_empty() || (!field.multiple && values.len() > 1) {
                    return Err(format!("{} 的「{name}」值的個數不對（{} 個）", book.file, values.len()));
                }
                let fits = |value: &Value| {
                    matches!(
                        (value, field.kind),
                        (Value::Number(_), FieldType::Number) | (Value::Text(_), FieldType::Text)
                    )
                };
                if !values.iter().all(fits) {
                    return Err(format!("{} 的「{name}」有型別不符的值", book.file));
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Catalog {
        Catalog {
            version: VERSION,
            fields: vec![
                Field {
                    name: "書名".to_owned(),
                    kind: FieldType::Text,
                    multiple: false,
                    show: Show::Title,
                    filter: true,
                },
                Field {
                    name: "集數".to_owned(),
                    kind: FieldType::Number,
                    multiple: false,
                    show: Show::Detail,
                    filter: true,
                },
            ],
            books: vec![Entry {
                id: "0123456789abcdef".to_owned(),
                file: "小說/甲.epub".to_owned(),
                added: 5,
                values: BTreeMap::from([
                    ("書名".to_owned(), vec![Value::Text("甲".to_owned())]),
                    ("集數".to_owned(), vec![Value::Number(2.0)]),
                ]),
            }],
        }
    }

    #[test]
    fn writes_the_format_zen_reads() {
        let text = serde_json::to_string(&sample()).unwrap();
        assert!(text.contains(r#""type":"number""#), "{text}");
        assert!(text.contains(r#""show":"title""#), "{text}");
        assert!(text.contains(r#""集數":[2.0]"#), "{text}");
        assert_eq!(serde_json::from_str::<Catalog>(&text).unwrap(), sample());
    }

    #[test]
    fn check_finds_inconsistencies() {
        assert_eq!(sample().check(), Ok(()));
        let with = |field: &str, values: Vec<Value>| {
            let mut changed = sample();
            changed.books[0].values.insert(field.to_owned(), values);
            changed.check()
        };
        let text = |value: &str| Value::Text(value.to_owned());
        assert!(with("集數", vec![text("二")]).is_err(), "數字欄位放文字");
        assert!(with("書名", vec![text("a"), text("b")]).is_err(), "單一值放兩個");
        assert!(with("作者", vec![text("a")]).is_err(), "沒定義的欄位");
        let mut duplicated = sample();
        duplicated.fields.push(duplicated.fields[0].clone());
        assert!(duplicated.check().is_err(), "欄位重複");
    }

    #[test]
    fn load_and_store_round_trip() {
        let directory = tempfile::tempdir().unwrap();
        let layout = Layout::of(directory.path());
        let local = Local::under(&directory.path().join("mac"));
        let empty = Catalog::load(&layout).unwrap();
        assert_eq!(empty.seen, None);
        assert_eq!(sample().store(&layout, &local, None).unwrap(), None);
        let loaded = Catalog::load(&layout).unwrap();
        assert_eq!(loaded.catalog, sample());
        let mut changed = sample();
        changed.books.clear();
        let backup = changed.store(&layout, &local, loaded.seen.as_deref()).unwrap().unwrap();
        assert!(backup.starts_with(local.backups.join(CATALOG_BACKUP_DIR)));
        assert_eq!(Catalog::load(&layout).unwrap().catalog.books, []);
        assert!(sample().store(&layout, &local, loaded.seen.as_deref()).is_err(), "讀取後被改過");
        fs::write(layout.catalog(), r#"{"version": 99}"#).unwrap();
        assert!(Catalog::load(&layout).is_err());
    }
}
