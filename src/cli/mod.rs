//! 命令列：只做參數解析與串接，邏輯在各模組（視窗呼叫同樣的函式）。
//!
//! 每個子命令都接受 --volume（預設 /Volumes/KOBOeReader）。有副作用的子命令沒帶 --apply 只印出將執行的動作。
//! exit code：0 成功；1 無法完成；2 參數有誤；3 拒絕（Kobo 沒有變更）；4 寫入失敗、已從備份還原；5 寫入失敗且還原失敗。

mod import;
mod library;
mod settings;

use std::path::{Path, PathBuf};

use clap::{Args, Parser, Subcommand};

use crate::device::eject::{EJECTED_NOTICE, eject, interrupted_leftovers, interrupted_lines};
use crate::device::layout::DEFAULT_VOLUME;
use crate::maintenance::{apply_clean, clean_plan_lines, plan_clean};
use crate::migrate::report::{done_lines, preview_lines};
use crate::migrate::{apply as apply_migration, preview as preview_migration};
use crate::paths::{Kind, Local, app_dir, display};
use crate::problem::{Outcome, Problem};
use crate::zen::install;
use crate::zen::layout::Layout;

const ABOUT: &str = "管理 Kobo 上的 Zen 閱讀器（Kobo 以 USB 連線、掛載成磁碟時使用）";
const AFTER_HELP: &str = "每個子命令都接受 --volume（預設 /Volumes/KOBOeReader）。\n\
有副作用的子命令沒帶 --apply 只印出將執行的動作；寫入前一律先備份（位置見 zen-management paths）。\n\
exit code：0 成功；1 無法完成；2 參數有誤；3 拒絕（Kobo 沒有變更）；\n\
4 寫入失敗、已從備份還原；5 寫入失敗且還原失敗（照訊息手動還原）。";
pub const APPLY_HINT: &str = "加上 --apply 執行。";
/// Kobo 的系統資料夾：有它才是 Kobo
const KOBO_FOLDER: &str = ".kobo";

#[derive(Debug, Parser)]
#[command(name = "zen-management", about = ABOUT, after_help = AFTER_HELP)]
pub struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Args)]
pub struct Volume {
    /// Kobo 掛載位置
    #[arg(long, global = true, default_value = DEFAULT_VOLUME)]
    pub volume: PathBuf,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// 從 Kobo 搬移：側載的 EPUB、PDF 複製到 Zen 的書庫，書名、作者、系列、書櫃寫成自訂欄位，
    /// 然後把 Kobo 的書櫃標記刪除（原本的書檔不動；預設只預覽）
    Migrate {
        #[command(flatten)]
        volume: Volume,
        /// 不動 Kobo 的書櫃
        #[arg(long)]
        keep_shelves: bool,
        /// 真的執行
        #[arg(long)]
        apply: bool,
    },
    /// 把電腦上的 EPUB、PDF、txt 匯入 Zen 的書庫，可同時寫欄位值（預設只預覽）
    Import(import::ImportArgs),
    /// 列出或修改 Zen 書庫的自訂欄位（沒有子命令時列出）
    Fields(library::FieldsArgs),
    /// 列出 Zen 書庫裡的書與各欄位的值
    Books(library::BooksArgs),
    /// 改一本書某個欄位的值（預設只預覽）
    Set(library::SetArgs),
    /// 從 Zen 書庫移除書：書檔移到電腦的 ~/zen-removed/<日期>/books/（預設只預覽）
    Remove(library::RemoveArgs),
    /// 列出或修改 Zen 的設定（沒有子命令時列出）
    Settings(settings::SettingsArgs),
    /// 安裝或更新 Kobo 上的 Zen（.adds/zen 與 `NickelMenu` 的選單項目；預設只預覽）
    InstallZen {
        #[command(flatten)]
        volume: Volume,
        /// Zen 的發佈檔（Zen repo 的 target/zen-dist）；從 .app 執行時用內建的
        #[arg(long)]
        from: Option<PathBuf>,
        /// 真的執行
        #[arg(long)]
        apply: bool,
    },
    /// 清除 macOS 在 Kobo 上留下的殘留檔並停止 Spotlight 索引（預設只預覽）
    Clean {
        #[command(flatten)]
        volume: Volume,
        /// 真的執行
        #[arg(long)]
        apply: bool,
    },
    /// 退出 Kobo（diskutil eject，不強制）
    Eject {
        #[command(flatten)]
        volume: Volume,
        /// 有上次寫入中斷留下的暫存檔時照樣退出
        #[arg(long)]
        ignore_interrupted: bool,
    },
    /// 列出這個工具在電腦與 Kobo 上用到的位置
    Paths {
        #[command(flatten)]
        volume: Volume,
    },
}

/// 命令列唯一的輸出口
#[expect(clippy::print_stdout, reason = "CLI 的結果印到 stdout")]
pub fn print_lines(lines: &[String]) {
    println!("{}", lines.join("\n"));
}

pub fn run(cli: &Cli) -> Outcome {
    match &cli.command {
        Command::Migrate { volume, keep_shelves, apply } => migrate(&volume.volume, !keep_shelves, *apply),
        Command::Import(args) => import::run(args),
        Command::Fields(args) => library::fields(args),
        Command::Books(args) => library::books(args),
        Command::Set(args) => library::set_values(args),
        Command::Remove(args) => library::remove_books(args),
        Command::Settings(args) => settings::run(args),
        Command::InstallZen { volume, from, apply } => install_zen(&volume.volume, from.as_deref(), *apply),
        Command::Clean { volume, apply } => clean(&volume.volume, *apply),
        Command::Eject { volume, ignore_interrupted } => eject_kobo(&volume.volume, *ignore_interrupted),
        Command::Paths { volume } => paths(&volume.volume),
    }
}

fn migrate(volume: &Path, delete_shelves: bool, apply: bool) -> Outcome {
    let (plan, seen) = preview_migration(volume)?;
    let mut lines = preview_lines(&plan, delete_shelves);
    if !apply {
        if plan.has_books() || (delete_shelves && !plan.shelves.is_empty()) {
            lines.push(APPLY_HINT.to_owned());
        }
        print_lines(&lines);
        return Ok(());
    }
    let done = apply_migration(volume, &plan, seen.as_deref(), &Local::from_environment()?, delete_shelves)?;
    lines.push(String::new());
    lines.extend(done_lines(&done));
    print_lines(&lines);
    Ok(())
}

fn install_zen(volume: &Path, from: Option<&Path>, apply: bool) -> Outcome {
    let dist = from.map(Path::to_path_buf).or_else(install::bundled_dist).ok_or_else(|| {
        Problem::Usage(
            "找不到 Zen 的發佈檔：用 --from 指定（在 Zen repo 跑 mise run build 產生 target/zen-dist）。".to_owned(),
        )
    })?;
    let plan = install::plan(volume, &dist)?;
    let mut lines = install::lines(&plan);
    if plan.is_current() {
        print_lines(&lines);
        return Ok(());
    }
    if !apply {
        lines.push(APPLY_HINT.to_owned());
        print_lines(&lines);
        return Ok(());
    }
    let count = install::apply(volume, &plan)?;
    lines.push(format!("已安裝 {count} 個檔。退出 Kobo、拔掉 USB 後，從 NickelMenu 的「Zen」啟動。"));
    print_lines(&lines);
    Ok(())
}

/// 完成後才印動作清單；中途失敗時只印已完成的步驟，不宣稱全部做完
fn clean(volume: &Path, apply: bool) -> Outcome {
    if !volume.join(KOBO_FOLDER).is_dir() {
        return Err(Problem::Fatal(format!("找不到 Kobo（{}），請確認已用 USB 連線並掛載。", volume.display())));
    }
    let plan = plan_clean(volume);
    let mut lines = clean_plan_lines(volume, &plan, apply);
    if !apply {
        lines.push(APPLY_HINT.to_owned());
        print_lines(&lines);
        return Ok(());
    }
    let mut messages = Vec::new();
    let result = apply_clean(volume, &plan, &mut |line| messages.push(line));
    if result.is_ok() {
        print_lines(&lines);
    }
    if !messages.is_empty() {
        print_lines(&messages);
    }
    result
}

/// 有中斷的暫存檔時沒帶 `ignore_interrupted` 就拒絕（exit 3），帶了照樣退出並印出警告
fn eject_kobo(volume: &Path, ignore_interrupted: bool) -> Outcome {
    let leftovers = interrupted_leftovers(volume);
    if !leftovers.is_empty() {
        let warning = interrupted_lines(volume, &leftovers);
        if !ignore_interrupted {
            return Err(Problem::Refused(format!(
                "{}\n確定要照樣退出時加上 --ignore-interrupted。",
                warning.join("\n")
            )));
        }
        print_lines(&warning);
    }
    print_lines(&[eject(volume)?, EJECTED_NOTICE.to_owned()]);
    Ok(())
}

fn paths(volume: &Path) -> Outcome {
    let local = Local::from_environment()?;
    let layout = Layout::of(volume);
    print_lines(&[
        "電腦上：".to_owned(),
        format!("  備份　　　　{}", display(&local.backups)),
        format!("  移除的檔案　{}", display(&local.removed)),
        format!("  視窗設定　　{}", display(&app_dir(Kind::Config)?)),
        "Kobo 上（Zen）：".to_owned(),
        format!("  設定　　　　{}", layout.settings().display()),
        format!("  書目　　　　{}", layout.catalog().display()),
        format!("  書檔　　　　{}", layout.books.display()),
        format!("  記錄檔　　　{}", layout.log().display()),
        format!("  程式　　　　{}", layout.program().display()),
    ]);
    Ok(())
}
