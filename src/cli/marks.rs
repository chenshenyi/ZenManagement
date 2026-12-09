//! marks：列出、刪除一本書的書籤與跳轉標記，或替跳轉標記改名（Zen 的 `progress/<識別碼>.json`）。

use clap::Args;

use super::library::Apply;
use super::{Volume, print_lines, print_report};
use crate::actions::marks::{MarkEdit, edit, list};
use crate::library::marks::MarkRef;
use crate::problem::{Outcome, Problem};

#[derive(Debug, Args)]
pub struct MarksArgs {
    #[command(flatten)]
    volume: Volume,
    /// 哪本書（路徑、識別碼，或書名的一部分）
    book: String,
    /// 刪除：b1 是第 1 個書籤、j2 是第 2 個跳轉標記（可以給很多次；編號是沒帶參數時列出的）
    #[arg(long, value_name = "編號", conflicts_with = "rename")]
    delete: Vec<String>,
    /// 替跳轉標記改名：j1=新名稱
    #[arg(long, value_name = "編號=名稱")]
    rename: Option<String>,
    #[command(flatten)]
    apply: Apply,
}

pub fn run(args: &MarksArgs) -> Outcome {
    let volume = args.volume.volume.as_path();
    let change = if let Some(pair) = &args.rename {
        let (at, name) = pair.split_once('=').ok_or_else(|| Problem::Usage(format!("要寫成 j1=新名稱：{pair}")))?;
        MarkEdit::Rename(MarkRef::parse(at).map_err(Problem::Usage)?, name.to_owned())
    } else if !args.delete.is_empty() {
        let targets = args.delete.iter().map(|at| MarkRef::parse(at)).collect::<Result<Vec<_>, _>>();
        MarkEdit::Delete(targets.map_err(Problem::Usage)?)
    } else {
        let (book, marks) = list(volume, &args.book)?;
        let mut lines = vec![format!("《{}》", book.title)];
        if marks.is_empty() {
            lines.push("沒有書籤或跳轉標記。".to_owned());
        }
        lines.extend(marks.iter().map(|mark| format!("  {}", mark.line())));
        print_lines(&lines);
        return Ok(());
    };
    print_report(edit(volume, &args.book, &change, args.apply.apply))
}
