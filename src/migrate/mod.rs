//! 從 Kobo 搬移：把 Kobo 原廠書庫裡的側載書（EPUB、PDF）複製到 Zen 的書檔資料夾，書名、作者、系列與書櫃
//! 寫成 Zen 書目的自訂欄位，然後把 Kobo 的書櫃標記刪除。原本的書檔不動。
//!
//! 順序：檢查空間 → 逐本複製（暫存檔 rename、寫後比對雜湊）→ 寫書目 → 標記書櫃刪除。
//! 複製或寫書目失敗時刪掉這次複製的檔，Kobo 的資料庫不動；書櫃標記失敗時書已經搬好，重跑只會再做標記。

pub mod kobo;
pub mod plan;
pub mod report;
#[cfg(test)]
mod tests;

use std::fs;
use std::path::{Path, PathBuf};

use jiff::Timestamp;

use crate::device::database::{digest, remove_if_exists, replace_with};
use crate::device::layout::{database_path, disk_usage};
use crate::device::report::format_size;
use crate::paths::Local;
use crate::problem::{Outcome, Problem};
use crate::zen::books::existing;
use crate::zen::catalog::Catalog;
use crate::zen::layout::Layout;
use kobo::KoboLibrary;
use plan::Plan;

/// 複製之外再留的空間
const SPACE_HEADROOM_BYTES: u64 = 16 * 1024 * 1024;

/// 預覽：讀 Kobo 的資料庫與 Zen 的書目，算出計畫；回傳計畫與讀取時書目的雜湊（寫回前比對）
pub fn preview(volume: &Path) -> Outcome<(Plan, Option<String>)> {
    let database = database_path(volume)?;
    let kobo: KoboLibrary = kobo::read(&database)?;
    let layout = Layout::of(volume);
    let loaded = Catalog::load(&layout)?;
    let now = u64::try_from(Timestamp::now().as_second()).unwrap_or_default();
    let plan = plan::plan(volume, &kobo, &loaded.catalog, &existing(&layout.books)?, now)?;
    Ok((plan, loaded.seen))
}

/// 做完的結果
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Done {
    pub copied: usize,
    pub catalog_backup: Option<PathBuf>,
    /// (標記刪除的書櫃數, 書櫃內容數, 資料庫備份)
    pub shelves: Option<(usize, usize, PathBuf)>,
}

/// 照計畫做；`delete_shelves` 為 false 時不動 Kobo 的資料庫
pub fn apply(volume: &Path, plan: &Plan, seen: Option<&str>, local: &Local, delete_shelves: bool) -> Outcome<Done> {
    let layout = Layout::of(volume);
    let mut done = Done::default();
    if plan.has_books() {
        let free = disk_usage(volume)?.free;
        let needed = plan.total_size() + SPACE_HEADROOM_BYTES;
        if free < needed {
            return Err(Problem::Refused(format!(
                "Kobo 的空間不夠：要複製 {}，剩 {}；什麼都沒有複製。",
                format_size(plan.total_size()),
                format_size(free)
            )));
        }
        let copied = copy_all(&layout, plan)?;
        if let Err(problem) = plan.catalog.store(&layout, local, seen) {
            remove_copies(&copied);
            return Err(problem.with_note("這次複製的書檔已刪掉，Kobo 的資料庫沒有變更。"));
        }
        done.copied = copied.len();
    }
    if delete_shelves && !plan.shelves.is_empty() {
        let database = database_path(volume)?;
        let ((shelves, memberships), backup) = kobo::delete_shelves(&database, local)
            .map_err(|problem| problem.with_note("書已經搬到 Zen；重新執行搬移只會再標記書櫃刪除。"))?;
        done.shelves = Some((shelves, memberships, backup));
    }
    Ok(done)
}

/// 逐本複製並比對；任何一本失敗就刪掉這次複製的檔
fn copy_all(layout: &Layout, plan: &Plan) -> Outcome<Vec<PathBuf>> {
    let mut copied: Vec<PathBuf> = Vec::new();
    for copy in &plan.copies {
        let target = layout.book(&copy.target);
        if let Err(reason) = copy_one(&copy.source, &target) {
            remove_copies(&copied);
            return Err(Problem::Fatal(format!(
                "複製 {} 失敗：{reason}\n這次複製的書檔已刪掉，Zen 書目與 Kobo 的資料庫沒有變更。",
                copy.source.display()
            )));
        }
        copied.push(target);
    }
    Ok(copied)
}

fn copy_one(source: &Path, target: &Path) -> Result<(), String> {
    if target.exists() {
        return Err(format!("{} 已經有檔案", target.display()));
    }
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).map_err(|error| format!("建不了 {}：{error}", parent.display()))?;
    }
    replace_with(source, target, || Ok(()))?;
    let same = digest(source).and_then(|expected| digest(target).map(|written| written == expected));
    if same.is_ok_and(|same| same) {
        return Ok(());
    }
    remove_if_exists(target).unwrap_or_default();
    Err("複製後的內容跟原檔不同".to_owned())
}

fn remove_copies(copied: &[PathBuf]) {
    for path in copied {
        remove_if_exists(path).unwrap_or_default();
    }
}
