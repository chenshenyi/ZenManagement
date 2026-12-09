//! 整理 Zen 的書籤與跳轉標記（`progress/<識別碼>.json` 的 `bookmarks`、`jumps`，格式見 Zen 的 `docs/formats.md`）：
//! 列出、刪除、替跳轉標記改名。只改這兩個陣列，閱讀進度等其他鍵原樣保留；
//! 寫回經 `zen::storage::write`（寫入前比對讀取時的雜湊、備份在 `backups/progress/`、暫存檔換回）。

pub mod places;
#[cfg(test)]
mod tests;

use std::fmt;
use std::path::PathBuf;

use serde_json::{Map, Value};

use crate::device::database::backup::BackupNaming;
use crate::library::replacing::read_json;
use crate::paths::{Local, PROGRESS_BACKUP_DIR};
use crate::problem::{Outcome, Problem};
use crate::zen::layout::Layout;
use crate::zen::storage::{self, fingerprint};
use places::Places;

const BOOKMARKS: &str = "bookmarks";
const JUMPS: &str = "jumps";
const NAMING: BackupNaming = BackupNaming { prefix: "progress-", suffix: ".json" };
/// 跳轉標記名稱的上限（Zen 畫在頁尾的按鈕上）
const NAME_LIMIT: usize = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Bookmark,
    Jump,
}

impl Kind {
    const fn key(self) -> &'static str {
        match self {
            Self::Bookmark => BOOKMARKS,
            Self::Jump => JUMPS,
        }
    }

    const fn letter(self) -> char {
        match self {
            Self::Bookmark => 'b',
            Self::Jump => 'j',
        }
    }

    const fn label(self) -> &'static str {
        match self {
            Self::Bookmark => "書籤",
            Self::Jump => "跳轉",
        }
    }
}

/// 指到一個書籤或跳轉標記：`b1`、`j2`（從 1 開始，照檔案裡的順序）
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct MarkRef {
    pub kind: Kind,
    pub number: usize,
}

impl MarkRef {
    pub fn parse(text: &str) -> Result<Self, String> {
        let text = text.trim();
        let mut letters = text.chars();
        let kind = match letters.next().map(|letter| letter.to_ascii_lowercase()) {
            Some('b') => Kind::Bookmark,
            Some('j') => Kind::Jump,
            _ => return Err(format!("「{text}」要寫成 b1（書籤）或 j1（跳轉標記）")),
        };
        let number = letters
            .as_str()
            .parse()
            .ok()
            .filter(|number| *number > 0)
            .ok_or_else(|| format!("「{text}」後面要接從 1 開始的編號"))?;
        Ok(Self { kind, number })
    }
}

impl fmt::Display for MarkRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}{}", self.kind.letter(), self.number)
    }
}

/// 列出來的一個書籤或跳轉標記
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mark {
    pub at: MarkRef,
    /// 書籤的位置；跳轉標記的出發位置
    pub place: String,
    /// 跳轉標記的名稱與目的地（書籤是空的）
    pub name: String,
    pub target: String,
}

impl Mark {
    #[must_use]
    pub fn line(&self) -> String {
        match self.at.kind {
            Kind::Bookmark => format!("{}　書籤　{}", self.at, self.place),
            Kind::Jump => format!("{}　跳轉「{}」　{} → {}", self.at, self.name, self.place, self.target),
        }
    }
}

/// 讀好的一本書的進度檔
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Marks {
    progress: Map<String, Value>,
    /// 讀取時的雜湊（沒有檔案時是 None）
    pub seen: Option<String>,
}

impl Marks {
    pub fn load(layout: &Layout, id: &str) -> Outcome<Self> {
        let path = layout.progress(id);
        let seen = fingerprint(&path)?;
        let progress = match read_json(&path)? {
            None => Map::new(),
            Some(Value::Object(progress)) => progress,
            Some(_) => return Err(Problem::Refused(format!("{} 不是 Zen 的進度檔，沒有變更。", path.display()))),
        };
        Ok(Self { progress, seen })
    }

    fn items(&self, kind: Kind) -> &[Value] {
        self.progress.get(kind.key()).and_then(Value::as_array).map_or(&[], Vec::as_slice)
    }

    /// 有沒有 EPUB 的文字位置（要讀書檔才能寫出章名與片段）
    #[must_use]
    pub fn has_text_positions(&self) -> bool {
        let text = |position: Option<&Value>| {
            position.and_then(|position| position.get("type")).and_then(Value::as_str) == Some("text")
        };
        self.items(Kind::Bookmark).iter().any(|item| text(Some(item)))
            || self.items(Kind::Jump).iter().any(|item| text(item.get("from")) || text(item.get("to")))
    }

    /// 書籤在前、跳轉標記在後，各照檔案裡的順序
    #[must_use]
    pub fn list(&self, places: &Places) -> Vec<Mark> {
        let bookmarks = self.items(Kind::Bookmark).iter().enumerate().map(|(index, item)| Mark {
            at: MarkRef { kind: Kind::Bookmark, number: index + 1 },
            place: places.describe(item),
            name: String::new(),
            target: String::new(),
        });
        let jumps = self.items(Kind::Jump).iter().enumerate().map(|(index, item)| Mark {
            at: MarkRef { kind: Kind::Jump, number: index + 1 },
            place: places.describe(item.get("from").unwrap_or(&Value::Null)),
            name: item.get("name").and_then(Value::as_str).unwrap_or_default().to_owned(),
            target: places.describe(item.get("to").unwrap_or(&Value::Null)),
        });
        bookmarks.chain(jumps).collect()
    }

    fn check(&self, at: MarkRef) -> Result<(), String> {
        if at.number <= self.items(at.kind).len() {
            Ok(())
        } else {
            Err(format!("沒有 {at}（{}只有 {} 個）", at.kind.label(), self.items(at.kind).len()))
        }
    }

    /// 刪除；編號是刪之前的，同一個寫兩次只算一次
    pub fn delete(&mut self, targets: &[MarkRef]) -> Result<(), String> {
        let mut targets = targets.to_vec();
        targets.sort_unstable();
        targets.dedup();
        for at in &targets {
            self.check(*at)?;
        }
        for at in targets.iter().rev() {
            if let Some(Value::Array(items)) = self.progress.get_mut(at.kind.key())
                && at.number <= items.len()
            {
                items.remove(at.number - 1);
            }
        }
        Ok(())
    }

    /// 替跳轉標記改名
    pub fn rename(&mut self, at: MarkRef, name: &str) -> Result<(), String> {
        if at.kind != Kind::Jump {
            return Err(format!("{at} 是書籤，只有跳轉標記有名稱"));
        }
        self.check(at)?;
        let name = name.trim();
        if name.is_empty() {
            return Err("名稱不能是空的".to_owned());
        }
        if name.chars().count() > NAME_LIMIT {
            return Err(format!("名稱最多 {NAME_LIMIT} 個字"));
        }
        if let Some(Value::Object(jump)) =
            self.progress.get_mut(JUMPS).and_then(Value::as_array_mut).and_then(|items| items.get_mut(at.number - 1))
        {
            jump.insert("name".to_owned(), Value::String(name.to_owned()));
        }
        Ok(())
    }

    /// 寫回 Kobo；成功時回傳備份
    pub fn store(&self, layout: &Layout, id: &str, local: &Local) -> Outcome<Option<PathBuf>> {
        let bytes = serde_json::to_vec(&self.progress).map_err(|error| Problem::Fatal(error.to_string()))?;
        let backups = local.backups.join(PROGRESS_BACKUP_DIR).join(id);
        let target = layout.progress(id);
        storage::write(&storage::Write {
            target: &target,
            bytes: &bytes,
            seen: self.seen.as_deref(),
            backups: &backups,
            naming: NAMING,
        })
    }
}
