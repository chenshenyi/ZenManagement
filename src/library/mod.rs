//! Zen 的書庫：列出書、找書、改欄位與值、移除書。讀一次 Kobo 上的書目與書檔資料夾（[`Session`]），
//! 在記憶體裡改，預覽與 `--apply` 印出同樣的變更說明，`--apply` 才經 `Catalog::store` 寫回。

pub mod fields;
pub mod marks;
pub mod order;
pub mod removing;
pub mod replacing;
pub mod setlist;
#[cfg(test)]
mod tests;
pub mod values;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use jiff::Timestamp;

use crate::device::layout::book_stem;
use crate::device::natural::natural_order;
use crate::paths::Local;
use crate::problem::{Outcome, Problem};
use crate::zen::books::existing;
use crate::zen::catalog::{Catalog, Entry, Loaded, Show, Value};
use crate::zen::layout::Layout;
use crate::zen::support;

/// 書庫裡的一本書（跟 Zen 的書庫頁一樣：書目裡有的與書檔資料夾裡有、書目還沒有的）
#[derive(Debug, Clone, PartialEq)]
pub struct Listed {
    /// 相對於 `books/`
    pub file: String,
    pub id: String,
    pub title: String,
    pub values: BTreeMap<String, Vec<Value>>,
    /// 加入書庫的時間（Unix 秒；書目還沒有這本時是 0）
    pub added: u64,
    /// 書目裡有這本
    pub cataloged: bool,
}

/// Zen 記的最後一次打開這本書的時間；讀不到或沒打開過時是 `None`
fn last_opened(layout: &Layout, id: &str) -> Option<u64> {
    let bytes = fs::read(layout.progress(id)).ok()?;
    let progress: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    progress.get("opened")?.as_u64().filter(|opened| *opened > 0)
}

/// 讀好的書庫
#[derive(Debug, Clone, PartialEq)]
pub struct Session {
    pub layout: Layout,
    /// 讀取時的書目；檔名已依識別碼對到目前的位置（書被改名或搬資料夾時）
    pub catalog: Catalog,
    pub seen: Option<String>,
    /// 書檔資料夾裡的檔：(路徑, 識別碼)
    pub files: Vec<(String, String)>,
    /// 在 Zen 裡最後一次打開的時間（Unix 秒，讀自 `progress/<識別碼>.json` 的 `opened`）；沒打開過的不放
    pub opened: BTreeMap<String, u64>,
}

impl Session {
    pub fn open(volume: &Path) -> Outcome<Self> {
        if !volume.join(".kobo").is_dir() {
            return Err(Problem::Fatal(format!("找不到 Kobo（{}），請確認已用 USB 連線並掛載。", volume.display())));
        }
        support::check(volume)?;
        let layout = Layout::of(volume);
        let Loaded { mut catalog, seen } = Catalog::load(&layout)?;
        let files = existing(&layout.books)?;
        for entry in &mut catalog.books {
            if let Some((file, _)) = files.iter().find(|(_, id)| *id == entry.id) {
                entry.file.clone_from(file);
            }
        }
        let opened = files.iter().filter_map(|(_, id)| Some((id.clone(), last_opened(&layout, id)?))).collect();
        Ok(Self { layout, catalog, seen, files, opened })
    }

    /// 書名：第一個「當書名」而且有值的欄位，沒有時用檔名
    pub fn title(catalog: &Catalog, file: &str, values: &BTreeMap<String, Vec<Value>>) -> String {
        catalog
            .fields
            .iter()
            .filter(|field| field.show == Show::Title)
            .find_map(|field| values.get(&field.name).and_then(|values| values.first()))
            .map_or_else(|| book_stem(file).to_owned(), ToString::to_string)
    }

    /// 書檔資料夾裡的書，依書名的自然順序；書目裡有、檔案已經不在的不列（Zen 也不列）
    pub fn books(&self) -> Vec<Listed> {
        let mut books: Vec<Listed> = self
            .files
            .iter()
            .map(|(file, id)| {
                let entry = self.catalog.books.iter().find(|entry| entry.id == *id);
                let values = entry.map_or_else(BTreeMap::new, |entry| entry.values.clone());
                Listed {
                    file: file.clone(),
                    id: id.clone(),
                    title: Self::title(&self.catalog, file, &values),
                    values,
                    added: entry.map_or(0, |entry| entry.added),
                    cataloged: entry.is_some(),
                }
            })
            .collect();
        books.sort_by(|first, second| {
            natural_order(&first.title, &second.title).then_with(|| first.file.cmp(&second.file))
        });
        books
    }

    /// 找一本書：完全符合路徑或識別碼，否則路徑或書名包含 `query`（不分大小寫）而且只有一本
    pub fn find(&self, query: &str) -> Outcome<Listed> {
        let books = self.books();
        if let Some(book) = books.iter().find(|book| book.file == query || book.id == query) {
            return Ok(book.clone());
        }
        let lower = query.to_lowercase();
        let matches: Vec<&Listed> = books
            .iter()
            .filter(|book| book.file.to_lowercase().contains(&lower) || book.title.to_lowercase().contains(&lower))
            .collect();
        match matches.as_slice() {
            [book] => Ok((*book).clone()),
            [] => Err(Problem::Usage(format!("找不到「{query}」這本書（`books` 列出全部）"))),
            many => Err(Problem::Usage(format!(
                "「{query}」符合 {} 本，請寫完整路徑：\n{}",
                many.len(),
                many.iter().map(|book| format!("  {}", book.file)).collect::<Vec<_>>().join("\n")
            ))),
        }
    }

    /// 書目裡這本書的位置；還沒有時加一筆（加入時間是現在）
    pub fn entry_index(catalog: &mut Catalog, book: &Listed) -> usize {
        if let Some(index) = catalog.books.iter().position(|entry| entry.id == book.id) {
            return index;
        }
        let added = u64::try_from(Timestamp::now().as_second()).unwrap_or_default();
        catalog.books.push(Entry { id: book.id.clone(), file: book.file.clone(), added, values: BTreeMap::new() });
        catalog.books.len() - 1
    }

    /// 寫回 Kobo（比對讀取時的雜湊）；成功時回傳書目的備份
    pub fn save(&self, catalog: &Catalog, local: &Local) -> Outcome<Option<PathBuf>> {
        catalog.store(&self.layout, local, self.seen.as_deref())
    }
}
