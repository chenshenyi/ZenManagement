//! 搬移的預覽與結果寫成給人看的文字（命令列與視窗共用）。

use super::Done;
use super::plan::Plan;
use crate::device::database::{EJECT_NOTICE, backup_notice};
use crate::device::report::format_size;
use crate::paths::display;

pub const NOTHING_TO_DO: &str = "沒有要搬的書，Kobo 上也沒有書櫃要標記刪除。";

/// 預覽；`delete_shelves` 為 false 時不列書櫃
pub fn preview_lines(plan: &Plan, delete_shelves: bool) -> Vec<String> {
    let mut lines = Vec::new();
    if !plan.copies.is_empty() {
        lines.push(format!("複製 {} 本到 Zen 的書庫（共 {}）：", plan.copies.len(), format_size(plan.total_size())));
        lines.extend(plan.copies.iter().map(|copy| format!("  {} → {}", copy.from, copy.target)));
    }
    if !plan.adopted.is_empty() {
        lines.push(format!("已經在 Zen 的書檔資料夾、只加進書目：{}", plan.adopted.join("、")));
    }
    if !plan.new_fields.is_empty() && plan.has_books() {
        lines.push(format!("新增欄位：{}", plan.new_fields.join("、")));
    }
    if plan.has_books() {
        lines.extend(plan.catalog.upgrade_note());
    }
    let shelves = delete_shelves && !plan.shelves.is_empty();
    if shelves {
        lines.push(format!("Kobo 的書櫃標記刪除（書本身不動）：{}", plan.shelves.join("、")));
    }
    if !plan.skipped.is_empty() {
        lines.push("略過：".to_owned());
        lines.extend(plan.skipped.iter().map(|(path, reason)| format!("  {path}（{reason}）")));
    }
    if !plan.has_books() && !shelves {
        lines.push(NOTHING_TO_DO.to_owned());
    }
    lines
}

pub fn done_lines(done: &Done) -> Vec<String> {
    let mut lines = Vec::new();
    if done.copied > 0 {
        lines.push(format!("已複製 {} 本到 Zen 的書庫，書目已更新。", done.copied));
    }
    if let Some(backup) = &done.catalog_backup {
        lines.push(format!("已備份書目 → {}", display(backup)));
    }
    if let Some((shelves, memberships, backup)) = &done.shelves {
        lines.push(format!("已標記刪除 Kobo 的 {shelves} 個書櫃（{memberships} 筆書櫃內容）。"));
        lines.push(backup_notice(backup));
    }
    if lines.is_empty() {
        lines.push(NOTHING_TO_DO.to_owned());
    } else {
        lines.push(EJECT_NOTICE.to_owned());
    }
    lines
}
