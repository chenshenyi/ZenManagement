//! 命令列：只做參數解析與串接，邏輯在各模組（視窗呼叫同樣的函式）。
//!
//! 每個子命令都接受 --volume（預設 /Volumes/KOBOeReader）。有副作用的子命令沒帶 --apply 只印出將執行的動作。
//! exit code：0 成功；1 無法完成；2 參數有誤；3 拒絕（Kobo 沒有變更）；4 寫入失敗、已從備份還原；5 寫入失敗且還原失敗。

mod import;
mod library;
mod marks;
mod screensaver;
mod settings;

use std::path::{Path, PathBuf};

use clap::{Args, Parser, Subcommand};

use crate::actions::{self, Report};
use crate::device::layout::DEFAULT_VOLUME;
use crate::gui;
use crate::problem::{Outcome, Problem};
use crate::update;
use crate::zen::release::{self, Source};

const ABOUT: &str = "管理 Kobo 上的 Zen 閱讀器（Kobo 以 USB 連線、掛載成磁碟時使用）";
const AFTER_HELP: &str = "每個子命令都接受 --volume（預設 /Volumes/KOBOeReader）。\n\
有副作用的子命令沒帶 --apply 只印出將執行的動作；寫入前一律先備份（位置見 zen-management paths）。\n\
exit code：0 成功；1 無法完成；2 參數有誤；3 拒絕（Kobo 沒有變更）；\n\
4 寫入失敗、已從備份還原；5 寫入失敗且還原失敗（照訊息手動還原）。";
pub const APPLY_HINT: &str = "加上 --apply 執行。";

#[derive(Debug, Parser)]
#[command(name = "zen-management", about = ABOUT, after_help = AFTER_HELP)]
pub struct Cli {
    /// 沒給時開視窗
    #[command(subcommand)]
    command: Option<Command>,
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
    /// 批次編輯：一次改多本書的同一個欄位（--book 給很多次；預設只預覽）
    SetBatch(library::SetBatchArgs),
    /// 從 Zen 書庫移除書：書檔移到電腦的 ~/zen-removed/<日期>/books/（預設只預覽）
    Remove(library::RemoveArgs),
    /// 修復書庫裡掃描的 PDF：每頁拉正、裁白邊、拉開對比、銳利化；原檔備份到電腦（預設只預覽）
    RepairPdf(library::RepairPdfArgs),
    /// 重新產生書庫裡的小說：照現在的切章節規則重新切成 Zen 的文字 EPUB，進度跟著換算（不給書時是全部；預設只預覽）
    RebuildNovel(library::RebuildNovelArgs),
    /// 列出一本書的書籤與跳轉標記；--delete 刪除、--rename 替跳轉標記改名（預設只預覽）
    Marks(marks::MarksArgs),
    /// 列出、加入或移除 Zen 的螢幕保護圖（沒有子命令時列出）
    Screensaver(screensaver::ScreensaverArgs),
    /// 列出或修改 Zen 的設定（沒有子命令時列出）
    Settings(settings::SettingsArgs),
    /// 安裝或更新 Kobo 上的 Zen（.adds/zen 與 `NickelMenu` 的選單項目，沒有 `NickelMenu` 時一起放它的安裝檔；預設只預覽）
    InstallZen {
        #[command(flatten)]
        volume: Volume,
        /// 用這個發佈檔（Zen repo 的 target/zen-dist），不下載
        #[arg(long, conflicts_with = "bundled")]
        from: Option<PathBuf>,
        /// 用 .app 內建的發佈檔，不下載（預設下載 Zen 最新的 GitHub release）
        #[arg(long)]
        bundled: bool,
        /// 真的執行
        #[arg(long)]
        apply: bool,
    },
    /// 重新放 `NickelMenu` 的安裝檔（韌體更新後 Zen 的按鈕不見時用；預設只預覽）
    InstallNickelmenu {
        #[command(flatten)]
        volume: Volume,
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
    /// 更新這個 app：下載 GitHub 上最新的 release、比對雜湊後取代目前的 .app（不需要 Kobo；預設只預覽）
    SelfUpdate {
        /// 真的執行
        #[arg(long)]
        apply: bool,
    },
}

/// 命令列唯一的輸出口
#[expect(clippy::print_stdout, reason = "CLI 的結果印到 stdout")]
pub fn print_lines(lines: &[String]) {
    println!("{}", lines.join("\n"));
}

/// 印出動作的結果；預覽時有東西可以執行就提示 --apply
pub fn print_report(report: Outcome<Report>) -> Outcome {
    let report = report?;
    let mut lines = report.lines;
    if report.pending {
        lines.push(APPLY_HINT.to_owned());
    }
    print_lines(&lines);
    Ok(())
}

pub fn run(cli: &Cli) -> Outcome {
    let Some(command) = &cli.command else {
        return gui::run();
    };
    match command {
        Command::Migrate { volume, keep_shelves, apply } => {
            print_report(actions::migrate(&volume.volume, !keep_shelves, *apply))
        }
        Command::Import(args) => import::run(args),
        Command::Fields(args) => library::fields(args),
        Command::Books(args) => library::books(args),
        Command::Set(args) => library::set_values(args),
        Command::SetBatch(args) => library::set_batch(args),
        Command::Remove(args) => library::remove_books(args),
        Command::RepairPdf(args) => library::repair_pdfs(args),
        Command::RebuildNovel(args) => library::rebuild_novels(args),
        Command::Marks(args) => marks::run(args),
        Command::Screensaver(args) => screensaver::run(args),
        Command::Settings(args) => settings::run(args),
        Command::InstallZen { volume, from, bundled, apply } => {
            let source = match (from, bundled) {
                (Some(folder), _) => Source::Folder(folder.clone()),
                (None, true) => Source::Bundled,
                (None, false) => Source::Latest { fallback: false },
            };
            print_report(actions::install_zen(&volume.volume, &release::prepare(source)?, *apply))
        }
        Command::InstallNickelmenu { volume, apply } => {
            print_report(actions::install_nickel_menu(&volume.volume, *apply))
        }
        Command::Clean { volume, apply } => print_report(actions::clean(&volume.volume, *apply)),
        Command::Eject { volume, ignore_interrupted } => eject_kobo(&volume.volume, *ignore_interrupted),
        Command::Paths { volume } => paths(&volume.volume),
        Command::SelfUpdate { apply } => print_report(actions::update::self_update(&update::check()?, *apply)),
    }
}

fn eject_kobo(volume: &Path, ignore_interrupted: bool) -> Outcome {
    if let Some(warning) = actions::eject_warning(volume) {
        if !ignore_interrupted {
            return Err(Problem::Refused(format!(
                "{}\n確定要照樣退出時加上 --ignore-interrupted。",
                warning.join("\n")
            )));
        }
        print_lines(&warning);
    }
    print_report(actions::eject_kobo(volume))
}

fn paths(volume: &Path) -> Outcome {
    let locations = actions::locations(volume)?;
    let (computer, kobo) = locations.split_at(2);
    let row = |(label, path): &(&str, String)| {
        let label = label.trim_start_matches("Zen 的");
        format!("  {label}{}{path}", "　".repeat(6usize.saturating_sub(label.chars().count())))
    };
    let mut lines = vec!["電腦上：".to_owned()];
    lines.extend(computer.iter().map(row));
    lines.push("Kobo 上（Zen）：".to_owned());
    lines.extend(kobo.iter().map(row));
    print_lines(&lines);
    Ok(())
}
