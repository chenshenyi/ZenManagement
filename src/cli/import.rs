//! import：把電腦上的書匯入 Zen 的書庫。

use std::path::PathBuf;

use clap::Args;

use super::library::Apply;
use super::{APPLY_HINT, Volume, print_lines};
use crate::device::database::EJECT_NOTICE;
use crate::import::converters::TextEncoding;
use crate::import::{Options, apply, lines, plan};
use crate::library::Session;
use crate::paths::Local;
use crate::problem::{Outcome, Problem};

#[derive(Debug, Args)]
pub struct ImportArgs {
    #[command(flatten)]
    volume: Volume,
    /// EPUB、PDF、txt
    #[arg(required = true)]
    files: Vec<PathBuf>,
    /// 放在 Zen 書檔資料夾的哪個子資料夾（例：小說/長篇）
    #[arg(long, default_value = "")]
    folder: String,
    /// 每本書都寫的欄位值：欄位=值（可以寫好幾次，例：--value 書櫃=小說 --value 作者=某人）
    #[arg(long = "value")]
    values: Vec<String>,
    /// txt 的編碼：auto、utf-8-sig、gb18030、big5
    #[arg(long, default_value = "auto")]
    encoding: String,
    /// txt 不轉繁體
    #[arg(long)]
    keep_simplified: bool,
    /// PDF 裁白邊、每頁畫成 Sage 螢幕大小的灰階圖（翻頁快，但不能選字、放大會糊）
    #[arg(long)]
    optimize_pdf: bool,
    #[command(flatten)]
    apply: Apply,
}

pub fn run(args: &ImportArgs) -> Outcome {
    let encoding = TextEncoding::from_name(&args.encoding).ok_or_else(|| {
        Problem::Usage(format!("不認得的編碼「{}」（auto、utf-8-sig、gb18030、big5）", args.encoding))
    })?;
    let values = args
        .values
        .iter()
        .map(|pair| {
            pair.split_once('=')
                .map(|(field, value)| (field.trim().to_owned(), value.trim().to_owned()))
                .ok_or_else(|| Problem::Usage(format!("--value 要寫成 欄位=值：{pair}")))
        })
        .collect::<Outcome<Vec<_>>>()?;
    let options = Options {
        encoding,
        traditional: !args.keep_simplified,
        optimize_pdf: args.optimize_pdf,
        folder: args.folder.clone(),
        values,
    };
    let session = Session::open(&args.volume.volume)?;
    let items = plan(&session, &args.files, &options)?;
    let mut output = lines(&items, &options);
    if !args.apply.apply {
        output.push(APPLY_HINT.to_owned());
        print_lines(&output);
        return Ok(());
    }
    let skipped = apply(&session, &items, &options, &Local::from_environment()?)?;
    output.push(format!("已匯入 {} 本，書目已更新（Zen 直接看得到，不用重新連線）。", items.len() - skipped.len()));
    if !skipped.is_empty() {
        output.push("略過：".to_owned());
        output.extend(skipped.iter().map(|line| format!("  {line}")));
    }
    output.push(EJECT_NOTICE.to_owned());
    print_lines(&output);
    Ok(())
}
