//! screensaver：列出、加入、移除 Zen 的螢幕保護圖。

use std::path::PathBuf;

use clap::{Args, Subcommand};

use super::library::Apply;
use super::{Volume, print_lines, print_report};
use crate::actions::screensaver::{add, list_lines, pictures, remove};
use crate::problem::Outcome;

#[derive(Debug, Args)]
pub struct ScreensaverArgs {
    #[command(flatten)]
    volume: Volume,
    #[command(subcommand)]
    action: Option<ScreensaverAction>,
}

#[derive(Debug, Subcommand)]
enum ScreensaverAction {
    /// 加入 PNG、JPEG：轉成灰階、Sage 螢幕大小的 PNG（預設只預覽）
    Add {
        #[arg(required = true)]
        files: Vec<PathBuf>,
        #[command(flatten)]
        apply: Apply,
    },
    /// 移除（Kobo 上的檔名）：移到電腦的 ~/zen-removed/<日期>/screensaver/（預設只預覽）
    Remove {
        #[arg(required = true)]
        names: Vec<String>,
        #[command(flatten)]
        apply: Apply,
    },
}

pub fn run(args: &ScreensaverArgs) -> Outcome {
    let volume = args.volume.volume.as_path();
    match &args.action {
        None => {
            print_lines(&list_lines(&pictures(volume)?));
            Ok(())
        }
        Some(ScreensaverAction::Add { files, apply }) => print_report(add(volume, files, apply.apply)),
        Some(ScreensaverAction::Remove { names, apply }) => print_report(remove(volume, names, apply.apply)),
    }
}
