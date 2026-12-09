//! Zen 的書目（`library.json`）：Zen Management 寫、Zen 只讀。欄位全部由使用者定義（名稱、文字／數字／標籤、
//! 怎麼顯示、能不能篩選），每本書記各欄位的值。格式見 Zen 的 `docs/formats.md`「library.json」，兩邊要一致。
//! 讀第 1 版（`multiple` 旗標）與第 2 版，一律寫第 2 版。

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs;
use std::io::ErrorKind;
#[cfg(test)]
use std::path::Path;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::device::database::backup::BackupNaming;
use crate::paths::{CATALOG_BACKUP_DIR, Local};
use crate::problem::{Outcome, Problem};
use crate::zen::install::installed_version;
use crate::zen::layout::Layout;
use crate::zen::storage::{self, fingerprint};

/// 這版寫的格式
pub const VERSION: u32 = 2;
/// 第一個讀得懂第 2 版書目的 Zen；Kobo 上的 Zen 比這舊（或讀不到版本）時不寫書目
pub const MIN_ZEN: &str = "0.1.8";
const NAMING: BackupNaming = BackupNaming { prefix: "library-", suffix: ".json" };

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FieldType {
    /// 單一文字
    #[default]
    Text,
    /// 單一數字
    Number,
    /// 標籤：可多個文字值
    Tag,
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
#[serde(from = "RawField")]
pub struct Field {
    pub name: String,
    #[serde(rename = "type")]
    pub kind: FieldType,
    pub show: Show,
    /// 能不能用來篩選（書名、ISBN 這種每本都不同的欄位關掉；預設可以）
    pub filter: bool,
}

impl Field {
    /// 可以有好幾個值（標籤）
    #[must_use]
    pub fn multiple(&self) -> bool {
        self.kind == FieldType::Tag
    }
}

/// 讀進來的欄位：第 1 版有 `multiple`，可多個的文字或數字欄位都是第 2 版的標籤
#[derive(Deserialize)]
struct RawField {
    name: String,
    #[serde(default, rename = "type")]
    kind: FieldType,
    #[serde(default)]
    multiple: bool,
    #[serde(default)]
    show: Show,
    #[serde(default = "yes")]
    filter: bool,
}

impl From<RawField> for Field {
    fn from(raw: RawField) -> Self {
        let kind = if raw.multiple { FieldType::Tag } else { raw.kind };
        Self { name: raw.name, kind, show: raw.show, filter: raw.filter }
    }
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
        let mut catalog = catalog;
        catalog.upgrade();
        if catalog.version > VERSION {
            return Err(Problem::Refused(format!(
                "{shown} 是較新的格式（第 {} 版），請更新 Zen Management。",
                catalog.version
            )));
        }
        catalog.check().map_err(|reason| Problem::Refused(format!("{shown} 內容不一致，沒有變更：{reason}")))?;
        Ok(Loaded { catalog, seen })
    }

    /// 讀到的是第 1 版：標籤欄位（原本可多個的數字欄位）裡的數字照顯示的寫法轉成文字。`version` 不改，
    /// 預覽靠它說明會轉成第 2 版
    fn upgrade(&mut self) {
        if self.version >= VERSION {
            return;
        }
        let tags: Vec<String> =
            self.fields.iter().filter(|field| field.kind == FieldType::Tag).map(|field| field.name.clone()).collect();
        for book in &mut self.books {
            for name in &tags {
                if let Some(values) = book.values.get_mut(name) {
                    for value in values.iter_mut() {
                        if let Value::Number(_) = value {
                            *value = Value::Text(value.to_string());
                        }
                    }
                }
            }
        }
    }

    /// 寫入時要說明的事：讀到的是舊格式時會轉成第 2 版
    #[must_use]
    pub fn upgrade_note(&self) -> Option<String> {
        (self.version < VERSION).then(|| format!("書目會從第 {} 版轉成第 {VERSION} 版的格式。", self.version.max(1)))
    }

    /// 檢查後寫回 Kobo；成功時回傳備份（原本沒有書目時是 None）。Kobo 上的 Zen 讀不懂第 2 版時拒絕
    pub fn store(&self, layout: &Layout, local: &Local, seen: Option<&str>) -> Outcome<Option<PathBuf>> {
        check_zen(layout)?;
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
                if values.is_empty() || (!field.multiple() && values.len() > 1) {
                    return Err(format!("{} 的「{name}」值的個數不對（{} 個）", book.file, values.len()));
                }
                let fits = |value: &Value| {
                    matches!(
                        (value, field.kind),
                        (Value::Number(_), FieldType::Number) | (Value::Text(_), FieldType::Text | FieldType::Tag)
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

/// 「0.1.8」「v0.1.8」「0.1.8 abc1234」（Zen 的 VERSION 是「版本 commit」）→ [0, 1, 8]；讀不懂時是 None
fn parse_version(text: &str) -> Option<Vec<u64>> {
    let text = text.split_whitespace().next()?.trim_start_matches('v');
    let core = text.split(['-', '+']).next()?;
    core.split('.').map(|part| part.parse().ok()).collect()
}

/// Kobo 上的 Zen 至少是 [`MIN_ZEN`]（讀得懂第 2 版書目）
pub fn check_zen(layout: &Layout) -> Outcome {
    let installed = installed_version(&layout.volume);
    let enough = installed
        .as_deref()
        .and_then(parse_version)
        .zip(parse_version(MIN_ZEN))
        .is_some_and(|(installed, minimum)| installed >= minimum);
    if enough {
        return Ok(());
    }
    let found = installed
        .map_or_else(|| "讀不到 Kobo 上 Zen 的版本".to_owned(), |version| format!("Kobo 上的 Zen 是 {version}"));
    Err(Problem::Refused(format!(
        "{found}，要 {MIN_ZEN} 以上才讀得懂新的書目格式；請先用「安裝或更新 Zen」更新，書目沒有變更。"
    )))
}

/// 測試用：在假的 Kobo 上放一個讀得懂第 2 版書目的 Zen
#[cfg(test)]
pub fn install_zen(volume: &Path, version: &str) {
    use crate::zen::install::VERSION_FILE;
    use crate::zen::layout::PROGRAM_RELATIVE;
    let program = volume.join(PROGRAM_RELATIVE);
    fs::create_dir_all(&program).unwrap();
    fs::write(program.join(VERSION_FILE), format!("{version}\n")).unwrap();
}

#[cfg(test)]
mod tests;
