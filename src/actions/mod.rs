//! 命令列與視窗共用的動作：同一個函式先預覽（`apply` 是 false）、確認後再執行一次（`apply` 是 true），
//! 回傳要顯示的文字。命令列印出來，視窗放進確認與結果的對話框；兩邊不各寫一份邏輯。

pub mod import;
pub mod library;
pub mod marks;
pub mod screensaver;
pub mod setlist;
pub mod settings;
pub mod update;

use std::path::Path;

use crate::device::database::EJECT_NOTICE;
use crate::device::eject::{EJECTED_NOTICE, eject, interrupted_leftovers, interrupted_lines};
use crate::maintenance::{CleanPlan, apply_clean, clean_plan_lines, plan_clean};
use crate::migrate::report::{done_lines, preview_lines};
use crate::migrate::{apply as apply_migration, preview as preview_migration};
use crate::paths::{Local, display};
use crate::problem::{Outcome, Problem};
use crate::zen::install;
use crate::zen::layout::Layout;
use crate::zen::nickelmenu::{self, State as MenuState};
use crate::zen::release::ZenDist;

/// Kobo 的系統資料夾：有它才是 Kobo
const KOBO_FOLDER: &str = ".kobo";

/// 動作的結果：預覽時 `pending` 表示有東西可以執行（命令列加上「加上 --apply 執行」，視窗才顯示確認鈕）
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Report {
    pub lines: Vec<String>,
    pub pending: bool,
}

impl Report {
    pub const fn preview(lines: Vec<String>) -> Self {
        Self { lines, pending: true }
    }

    pub const fn done(lines: Vec<String>) -> Self {
        Self { lines, pending: false }
    }
}

/// Kobo 有沒有掛載
pub fn require_kobo(volume: &Path) -> Outcome {
    if volume.join(KOBO_FOLDER).is_dir() {
        Ok(())
    } else {
        Err(Problem::Fatal(format!("找不到 Kobo（{}），請確認已用 USB 連線並掛載。", volume.display())))
    }
}

/// 從 Kobo 原廠書庫搬到 Zen
pub fn migrate(volume: &Path, delete_shelves: bool, apply: bool) -> Outcome<Report> {
    let (plan, seen) = preview_migration(volume)?;
    let mut lines = preview_lines(&plan, delete_shelves);
    if !apply {
        let pending = plan.has_books() || (delete_shelves && !plan.shelves.is_empty());
        return Ok(Report { lines, pending });
    }
    let done = apply_migration(volume, &plan, seen.as_deref(), &Local::from_environment()?, delete_shelves)?;
    lines.push(String::new());
    lines.extend(done_lines(&done));
    Ok(Report::done(lines))
}

/// 安裝或更新 Kobo 上的 Zen；沒有 `NickelMenu` 時一起放它的安裝檔
pub fn install_zen(volume: &Path, zen: &ZenDist, apply: bool) -> Outcome<Report> {
    let plan = install::plan(volume, &zen.dist)?;
    let menu = nickelmenu::state(volume);
    let mut lines = vec![format!("來源：{}", zen.source)];
    lines.extend(install::lines(&plan));
    lines.push(if menu == MenuState::Missing {
        nickelmenu::plan_line()
    } else {
        format!("NickelMenu：{}", nickelmenu::describe(menu))
    });
    let pending = !plan.is_current() || menu == MenuState::Missing;
    if !pending || !apply {
        return Ok(Report { lines, pending });
    }
    let count = install::apply(volume, &plan)?;
    lines.push(format!("已安裝 {count} 個 Zen 的檔。"));
    if menu == MenuState::Missing {
        nickelmenu::apply(volume).map_err(|problem| problem.with_note(&format!("Zen 已經裝好（{count} 個檔）。")))?;
        lines.push(format!("已放好 NickelMenu {} 的安裝檔。", nickelmenu::VERSION));
    }
    lines.push(START_HINT.to_owned());
    Ok(Report::done(lines))
}

/// 重新放 `NickelMenu` 的安裝檔（韌體更新後 Zen 的按鈕不見時用）；不管 Kobo 上看起來有沒有裝，
/// 只有安裝檔已經放好時不需要動作
pub fn install_nickel_menu(volume: &Path, apply: bool) -> Outcome<Report> {
    let Report { mut lines, pending } = nickel_menu_preview(nickelmenu::state(volume));
    if !pending || !apply {
        return Ok(Report { lines, pending });
    }
    nickelmenu::apply(volume)?;
    lines.push(format!("已放好 NickelMenu {} 的安裝檔。", nickelmenu::VERSION));
    lines.push(START_HINT.to_owned());
    Ok(Report::done(lines))
}

/// `install-nickelmenu` 的預覽：安裝檔已經放好時（等退出 USB）再放一次也什麼都不做，所以不提示執行
fn nickel_menu_preview(menu: MenuState) -> Report {
    let status = format!("Kobo 上的 NickelMenu：{}", nickelmenu::describe(menu));
    if menu == MenuState::Waiting {
        return Report::done(vec![status, "不需要動作。".to_owned()]);
    }
    Report::preview(vec![status, nickelmenu::plan_line()])
}

const START_HINT: &str =
    "退出 Kobo、拔掉 USB 後（要裝 NickelMenu 時 Kobo 會先安裝並重新開機），點主畫面底下的「Zen」啟動。";

/// 清理 macOS 的殘留；中途失敗時已完成的步驟接在錯誤訊息後面
pub fn clean(volume: &Path, apply: bool) -> Outcome<Report> {
    clean_planned(volume, &plan_clean(volume), apply)
}

/// 照掃描好的名單清理：視窗確認後刪的就是預覽列的那些（之後才丟進垃圾桶的不刪）
pub fn clean_planned(volume: &Path, plan: &CleanPlan, apply: bool) -> Outcome<Report> {
    require_kobo(volume)?;
    let mut lines = clean_plan_lines(volume, plan, apply);
    if !apply {
        return Ok(Report::preview(lines));
    }
    let mut messages = Vec::new();
    match apply_clean(volume, plan, &mut |line| messages.push(line)) {
        Ok(()) => {
            lines.extend(messages);
            Ok(Report::done(lines))
        }
        Err(problem) if messages.is_empty() => Err(problem),
        Err(problem) => Err(problem.with_note(&messages.join("\n"))),
    }
}

/// 退出前的檢查：上次寫入中斷留下的檔（`None` 是沒有）
pub fn eject_warning(volume: &Path) -> Option<Vec<String>> {
    let leftovers = interrupted_leftovers(volume);
    (!leftovers.is_empty()).then(|| interrupted_lines(volume, &leftovers))
}

/// 退出 Kobo
pub fn eject_kobo(volume: &Path) -> Outcome<Report> {
    Ok(Report::done(vec![eject(volume)?, EJECTED_NOTICE.to_owned()]))
}

/// 電腦與 Kobo 上的檔案位置：(說明, 路徑)
pub fn locations(volume: &Path) -> Outcome<Vec<(&'static str, String)>> {
    let local = Local::from_environment()?;
    let layout = Layout::of(volume);
    Ok(vec![
        ("備份", display(&local.backups)),
        ("移除的檔案", display(&local.removed)),
        ("Zen 的設定", layout.settings().display().to_string()),
        ("Zen 的書目", layout.catalog().display().to_string()),
        ("Zen 的書檔", layout.books.display().to_string()),
        ("Zen 的螢幕保護圖", layout.screensaver().display().to_string()),
        ("Zen 的程式", layout.program().display().to_string()),
    ])
}

/// 寫入書目或設定後的結尾：已更新、備份位置、退出提醒
fn finish(mut lines: Vec<String>, done: &str, backup: Option<&Path>, what: &str) -> Report {
    lines.push(done.to_owned());
    lines.extend(backup.map(|backup| format!("已備份{what} → {}", display(backup))));
    lines.push(EJECT_NOTICE.to_owned());
    Report::done(lines)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nickel_menu_preview_has_nothing_to_do_once_the_update_is_in_place() {
        let waiting = nickel_menu_preview(MenuState::Waiting);
        assert!(!waiting.pending);
        assert!(waiting.lines.iter().any(|line| line.contains("不需要動作")), "{:?}", waiting.lines);
        // 看起來裝了也照樣放（韌體更新會把 NickelMenu 從系統分割區拿掉）
        for menu in [MenuState::Installed, MenuState::Missing] {
            let preview = nickel_menu_preview(menu);
            assert!(preview.pending, "{menu:?}");
            assert_eq!(preview.lines.get(1), Some(&nickelmenu::plan_line()));
        }
    }
}
