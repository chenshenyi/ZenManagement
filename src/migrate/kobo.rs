//! 從 Kobo 原廠資料庫讀側載書的書名、作者、系列與書櫃；搬完後把書櫃標記刪除。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use jiff::Timestamp;
use rusqlite::{Transaction, params};

use crate::device::database::{kobo_timestamp, write_database};
use crate::device::layout::relative_path;
use crate::device::sqlite::{query_rows, read_copy, text_at};
use crate::paths::Local;
use crate::problem::Outcome;

/// 側載書（`ContentType` 6、`ContentID` 是 `file:///mnt/onboard/…`）
const BOOKS_SQL: &str = "select ContentID, Title, Attribution, Series, SeriesNumber from content \
                         where ContentType = '6' and ContentID like 'file:///mnt/onboard/%' order by ContentID";
/// 書櫃與書都沒標記刪除的書櫃內容
const MEMBERSHIPS_SQL: &str = "select ShelfName, ContentId from ShelfContent where _IsDeleted = 'false' and exists \
                               (select 1 from Shelf where Name = ShelfName and _IsDeleted = 'false')";
const SHELVES_SQL: &str = "select Name from Shelf where Type = 'UserTag' and _IsDeleted = 'false' order by Name";
const DELETE_SHELVES_SQL: &str = "update Shelf set _IsDeleted = 'true', _IsSynced = 'false', LastModified = ?1 \
                                  where Type = 'UserTag' and _IsDeleted = 'false'";
const DELETE_MEMBERSHIPS_SQL: &str = "update ShelfContent set _IsDeleted = 'true', _IsSynced = 'false', \
                                      DateModified = ?1 where _IsDeleted = 'false'";

/// Kobo 資料庫裡的一本側載書
#[derive(Debug, Clone, PartialEq)]
pub struct KoboBook {
    /// 相對於磁碟根目錄（例：`Books/小說/甲.epub`）
    pub relative: String,
    pub title: String,
    pub author: String,
    pub series: String,
    pub series_number: Option<f64>,
    /// 所在的書櫃（沒標記刪除的），依名稱排序
    pub shelves: Vec<String>,
}

/// Kobo 資料庫的內容（搬移用）
#[derive(Debug, Clone, PartialEq, Default)]
pub struct KoboLibrary {
    pub books: Vec<KoboBook>,
    /// 沒標記刪除的使用者書櫃
    pub shelves: Vec<String>,
}

pub fn read(database: &Path) -> Outcome<KoboLibrary> {
    read_copy(database, |connection| {
        let mut memberships: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for (shelf, content) in query_rows(connection, MEMBERSHIPS_SQL, |row| (text_at(row, 0), text_at(row, 1)))? {
            memberships.entry(content).or_default().push(shelf);
        }
        let books = query_rows(connection, BOOKS_SQL, |row| {
            let content = text_at(row, 0);
            let mut shelves = memberships.get(&content).cloned().unwrap_or_default();
            shelves.sort();
            shelves.dedup();
            KoboBook {
                relative: relative_path(&content).unwrap_or_default().to_owned(),
                title: text_at(row, 1).trim().to_owned(),
                author: text_at(row, 2).trim().to_owned(),
                series: text_at(row, 3).trim().to_owned(),
                series_number: text_at(row, 4).trim().parse().ok().filter(|number: &f64| number.is_finite()),
                shelves,
            }
        })?;
        let shelves = query_rows(connection, SHELVES_SQL, |row| text_at(row, 0))?;
        Ok(KoboLibrary { books, shelves })
    })
}

/// 跟 Kobo 刪除書櫃一樣標記 `_IsDeleted='true'`、`_IsSynced='false'`，不實際刪列；書本身不動。
/// 回傳 (標記刪除的書櫃數, 書櫃內容數) 與資料庫的備份位置
pub fn delete_shelves(database: &Path, local: &Local) -> Outcome<((usize, usize), PathBuf)> {
    let mut counts = (0, 0);
    let backup = write_database(database, local, |transaction: &Transaction<'_>| -> rusqlite::Result<()> {
        let now = kobo_timestamp(Timestamp::now());
        counts = (
            transaction.execute(DELETE_SHELVES_SQL, params![now])?,
            transaction.execute(DELETE_MEMBERSHIPS_SQL, params![now])?,
        );
        Ok(())
    })?;
    Ok((counts, backup))
}
