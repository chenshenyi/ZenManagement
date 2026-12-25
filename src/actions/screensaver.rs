//! 螢幕保護圖的動作：列出、加入、移除（`zen::screensaver`）。

use std::path::{Path, PathBuf};

use super::{Report, require_kobo};
use crate::device::database::EJECT_NOTICE;
use crate::device::report::format_size;
use crate::paths::{Local, display};
use crate::problem::{Outcome, Problem};
use crate::zen::layout::Layout;
use crate::zen::screensaver::{self, Picture, picture::SCREEN};
use crate::zen::support;

/// Kobo 上的螢幕保護圖
pub fn pictures(volume: &Path) -> Outcome<Vec<Picture>> {
    require_kobo(volume)?;
    support::check(volume)?;
    Ok(screensaver::list(&Layout::of(volume)))
}

/// 列出的文字
pub fn list_lines(pictures: &[Picture]) -> Vec<String> {
    if pictures.is_empty() {
        return vec!["Kobo 上還沒有螢幕保護圖；Zen 休眠時畫「Zen 休眠中」。".to_owned()];
    }
    let mut lines: Vec<String> =
        pictures.iter().map(|picture| format!("{}（{}）", picture.name, format_size(picture.size))).collect();
    lines.push(format!("共 {} 張；Zen 每次休眠挑一張。", pictures.len()));
    lines
}

/// 加入：轉成灰階、Sage 螢幕大小的 PNG 再複製
pub fn add(volume: &Path, files: &[PathBuf], apply: bool) -> Outcome<Report> {
    require_kobo(volume)?;
    support::check(volume)?;
    let layout = Layout::of(volume);
    let additions = screensaver::plan(&layout, files)?;
    if additions.is_empty() {
        return Err(Problem::Usage("沒有選圖".to_owned()));
    }
    let mut lines: Vec<String> =
        additions.iter().map(|addition| format!("加入 {} → {}", addition.source.display(), addition.name)).collect();
    lines.push(format!("轉成灰階 PNG，比 {}×{} 大的等比例縮小。", SCREEN.0, SCREEN.1));
    if !apply {
        return Ok(Report::preview(lines));
    }
    screensaver::add(&layout, &additions)?;
    lines.push(format!("已加入 {} 張，Zen 下次休眠時就會用到。", additions.len()));
    lines.push(EJECT_NOTICE.to_owned());
    Ok(Report::done(lines))
}

/// 移除：先移到電腦的 `~/zen-removed/<日期>/screensaver/`
pub fn remove(volume: &Path, names: &[String], apply: bool) -> Outcome<Report> {
    require_kobo(volume)?;
    support::check(volume)?;
    let layout = Layout::of(volume);
    let chosen = screensaver::find(&layout, names)?;
    if chosen.is_empty() {
        return Err(Problem::Usage("沒有選圖".to_owned()));
    }
    let local = Local::from_environment()?;
    let directory = screensaver::removed_pictures_dir(&local);
    let mut lines: Vec<String> = chosen.iter().map(|picture| format!("移除 {}", picture.name)).collect();
    lines.push(format!("移到電腦的 {}。", display(&directory)));
    if !apply {
        return Ok(Report::preview(lines));
    }
    let failed = screensaver::remove(&chosen, &directory)?;
    if failed.is_empty() {
        lines.push(format!("已移除 {} 張。", chosen.len()));
    } else {
        lines.push(format!("已複製到電腦，但 Kobo 上這些刪不掉：{}", failed.join("、")));
    }
    lines.push(EJECT_NOTICE.to_owned());
    Ok(Report::done(lines))
}
