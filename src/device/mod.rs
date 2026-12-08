//! Kobo 磁碟：目錄結構、原廠資料庫（只在從 Kobo 搬移時讀寫）、退出。

pub mod database;
pub mod eject;
pub mod layout;
pub mod natural;
pub mod report;
pub mod sqlite;
