//! 唯讀查詢 `KoboReader.sqlite`：一律讀暫存複本（WAL 模式的資料庫在 FAT 上直接開會留下 -wal／-shm），
//! 讀之前先確認沒有上次寫入中斷留下的暫存檔。

use std::fs;
use std::path::Path;

use rusqlite::Connection;
use rusqlite::types::ValueRef;

use crate::device::database::check_interrupted_write;
use crate::device::layout::{WAL_HEADER_BYTES, WAL_SUFFIX, sidecar};
use crate::problem::{Outcome, Problem};

pub fn text_at(values: &[ValueRef<'_>], index: usize) -> String {
    match values.get(index) {
        Some(ValueRef::Text(text)) => String::from_utf8_lossy(text).into_owned(),
        _ => String::new(),
    }
}

/// 每一列轉成 `ValueRef` 陣列交給 convert
pub fn query_rows<T>(
    connection: &Connection,
    sql: &str,
    convert: impl Fn(&[ValueRef<'_>]) -> T,
) -> rusqlite::Result<Vec<T>> {
    let mut statement = connection.prepare(sql)?;
    let count = statement.column_count();
    let mut rows = statement.query([])?;
    let mut converted = Vec::new();
    while let Some(row) = rows.next()? {
        let values = (0..count).map(|index| row.get_ref(index)).collect::<rusqlite::Result<Vec<_>>>()?;
        converted.push(convert(&values));
    }
    Ok(converted)
}

/// 讀暫存複本；上次寫入中斷（有 `*.kobo-writing`）時拒絕
pub fn read_copy<T>(database: &Path, query: impl FnOnce(&Connection) -> rusqlite::Result<T>) -> Outcome<T> {
    check_interrupted_write(database)?;
    let result = (|| -> Result<T, String> {
        let directory = tempfile::tempdir().map_err(|error| error.to_string())?;
        let copy = directory.path().join(database.file_name().unwrap_or_default());
        fs::copy(database, &copy).map_err(|error| error.to_string())?;
        let wal = sidecar(database, WAL_SUFFIX);
        if fs::metadata(&wal).is_ok_and(|metadata| metadata.len() >= WAL_HEADER_BYTES) {
            fs::copy(&wal, sidecar(&copy, WAL_SUFFIX)).map_err(|error| error.to_string())?;
        }
        let connection = Connection::open(&copy).map_err(|error| error.to_string())?;
        let value = query(&connection).map_err(|error| error.to_string())?;
        connection.close().map_err(|(_, error)| error.to_string())?;
        Ok(value)
    })();
    result.map_err(|error| Problem::Fatal(format!("讀取 {} 失敗：{error}", database.display())))
}
