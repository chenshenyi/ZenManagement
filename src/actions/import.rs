//! 匯入書的動作。

use std::path::{Path, PathBuf};

use super::Report;
use crate::device::database::EJECT_NOTICE;
use crate::import::{Options, apply as apply_import, lines, plan};
use crate::library::Session;
use crate::paths::Local;
use crate::problem::Outcome;

/// 匯入：預覽或執行（轉檔在這裡做，視窗放在背景執行緒呼叫）
pub fn import(volume: &Path, files: &[PathBuf], options: &Options, apply: bool) -> Outcome<Report> {
    let session = Session::open(volume)?;
    let items = plan(&session, files, options)?;
    let mut output = lines(&items, options);
    output.extend(session.catalog.upgrade_note());
    if !apply {
        return Ok(Report::preview(output));
    }
    let skipped = apply_import(&session, &items, options, &Local::from_environment()?)?;
    output.push(format!("已匯入 {} 本，書目已更新（Zen 直接看得到，不用重新連線）。", items.len() - skipped.len()));
    if !skipped.is_empty() {
        output.push("略過：".to_owned());
        output.extend(skipped.iter().map(|line| format!("  {line}")));
    }
    output.push(EJECT_NOTICE.to_owned());
    Ok(Report::done(output))
}
