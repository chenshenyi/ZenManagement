//! 書庫的子命令：fields（自訂欄位）、books（列出書）、set（改值）、remove（移除書）、repair-pdf（修復掃描）、rebuild-novel（重新產生小說）。

use std::path::Path;

use clap::{Args, Subcommand, ValueEnum};

use super::{Volume, print_lines, print_report};
use crate::actions;
use crate::actions::library::{BatchChange, Edit, edit};
use crate::library::fields::{Change, describe};
use crate::library::values::Mode;
use crate::library::{Listed, Session};
use crate::problem::{Outcome, Problem};
use crate::zen::catalog::{Field, FieldType, Show};

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum TypeChoice {
    Text,
    Number,
}

impl From<TypeChoice> for FieldType {
    fn from(choice: TypeChoice) -> Self {
        match choice {
            TypeChoice::Text => Self::Text,
            TypeChoice::Number => Self::Number,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum ShowChoice {
    /// 當書名（大字）
    Title,
    /// 書名下面的小字
    Detail,
    /// 不顯示（仍可排序、篩選）
    None,
}

impl From<ShowChoice> for Show {
    fn from(choice: ShowChoice) -> Self {
        match choice {
            ShowChoice::Title => Self::Title,
            ShowChoice::Detail => Self::Detail,
            ShowChoice::None => Self::None,
        }
    }
}

#[derive(Debug, Args)]
pub struct Apply {
    /// 真的執行；沒帶只預覽
    #[arg(long)]
    pub apply: bool,
}

#[derive(Debug, Args)]
pub struct FieldsArgs {
    #[command(flatten)]
    volume: Volume,
    #[command(subcommand)]
    action: Option<FieldAction>,
}

#[derive(Debug, Subcommand)]
enum FieldAction {
    /// 新增欄位
    Add {
        name: String,
        /// 數字欄位（排序照大小）
        #[arg(long)]
        number: bool,
        /// 可以有好幾個值（例如書櫃、作者）
        #[arg(long)]
        multiple: bool,
        /// Zen 書庫怎麼顯示
        #[arg(long, value_enum, default_value = "none")]
        show: ShowChoice,
        /// 不列在篩選裡（書名、ISBN 這種每本都不同的欄位）
        #[arg(long)]
        no_filter: bool,
        #[command(flatten)]
        apply: Apply,
    },
    /// 改名（每本書的值跟著搬）
    Rename {
        from: String,
        to: String,
        #[command(flatten)]
        apply: Apply,
    },
    /// 刪除欄位與每本書在這個欄位的值
    Delete {
        name: String,
        #[command(flatten)]
        apply: Apply,
    },
    /// 改型別、單複數、顯示方式、能不能篩選或順序（值轉不過去時整個不改）
    Change {
        name: String,
        #[arg(long = "type", value_enum)]
        kind: Option<TypeChoice>,
        #[arg(long, conflicts_with = "single")]
        multiple: bool,
        #[arg(long)]
        single: bool,
        #[arg(long, value_enum)]
        show: Option<ShowChoice>,
        /// 可以篩選
        #[arg(long, conflicts_with = "no_filter")]
        filter: bool,
        /// 不列在篩選裡
        #[arg(long)]
        no_filter: bool,
        /// 移到第幾個（從 1 開始）
        #[arg(long)]
        position: Option<usize>,
        #[command(flatten)]
        apply: Apply,
    },
}

#[derive(Debug, Args)]
pub struct BooksArgs {
    #[command(flatten)]
    volume: Volume,
    /// 只列這個欄位有 --value 的書
    #[arg(long, requires = "value")]
    field: Option<String>,
    #[arg(long, requires = "field")]
    value: Option<String>,
}

#[derive(Debug, Args)]
pub struct SetArgs {
    #[command(flatten)]
    volume: Volume,
    /// 書：路徑（相對於 Zen 的書檔資料夾）、識別碼，或路徑、書名的一部分（要只符合一本）
    book: String,
    field: String,
    /// 值；不給（而且沒帶 --add、--remove）就是清空
    values: Vec<String>,
    /// 加上這些值（保留原本的）
    #[arg(long, conflicts_with = "remove")]
    add: bool,
    /// 拿掉這些值
    #[arg(long)]
    remove: bool,
    #[command(flatten)]
    apply: Apply,
}

#[derive(Debug, Args)]
pub struct SetBatchArgs {
    #[command(flatten)]
    volume: Volume,
    /// 要改的書（寫法同 set；可給很多次）
    #[arg(long = "book", required = true)]
    books: Vec<String>,
    field: String,
    /// 值；不給（而且沒帶 --add、--remove）就是清空
    values: Vec<String>,
    /// 加上這些值（保留原本的）
    #[arg(long, conflicts_with = "remove")]
    add: bool,
    /// 拿掉這些值
    #[arg(long)]
    remove: bool,
    #[command(flatten)]
    apply: Apply,
}

#[derive(Debug, Args)]
pub struct RemoveArgs {
    #[command(flatten)]
    volume: Volume,
    /// 要移除的書（寫法同 set）
    #[arg(required = true)]
    books: Vec<String>,
    #[command(flatten)]
    apply: Apply,
}

#[derive(Debug, Args)]
pub struct RebuildNovelArgs {
    #[command(flatten)]
    volume: Volume,
    /// 要重新產生的書（寫法同 set）；不給時是書庫裡全部的 EPUB
    books: Vec<String>,
    #[command(flatten)]
    apply: Apply,
}

#[derive(Debug, Args)]
pub struct RepairPdfArgs {
    #[command(flatten)]
    volume: Volume,
    /// 要修復的 PDF（寫法同 set）
    #[arg(required = true)]
    books: Vec<String>,
    #[command(flatten)]
    apply: Apply,
}

pub fn fields(args: &FieldsArgs) -> Outcome {
    let volume = args.volume.volume.as_path();
    match &args.action {
        None => list_fields(volume),
        Some(FieldAction::Add { name, number, multiple, show, no_filter, apply }) => {
            let kind = if *number { FieldType::Number } else { FieldType::Text };
            let field =
                Field { name: name.clone(), kind, multiple: *multiple, show: (*show).into(), filter: !no_filter };
            print_report(edit(volume, &Edit::AddField(field), apply.apply))
        }
        Some(FieldAction::Rename { from, to, apply }) => {
            print_report(edit(volume, &Edit::RenameField { from: from.clone(), to: to.clone() }, apply.apply))
        }
        Some(FieldAction::Delete { name, apply }) => {
            print_report(edit(volume, &Edit::DeleteField(name.clone()), apply.apply))
        }
        Some(FieldAction::Change { name, kind, multiple, single, show, filter, no_filter, position, apply }) => {
            let multiple = if *multiple { Some(true) } else { single.then_some(false) };
            let filter = if *filter { Some(true) } else { no_filter.then_some(false) };
            let change = Change {
                kind: kind.map(Into::into),
                multiple,
                show: show.map(Into::into),
                filter,
                position: *position,
            };
            print_report(edit(volume, &Edit::ChangeField { name: name.clone(), change }, apply.apply))
        }
    }
}

fn list_fields(volume: &Path) -> Outcome {
    let session = Session::open(volume)?;
    let catalog = &session.catalog;
    let mut lines: Vec<String> = catalog
        .fields
        .iter()
        .enumerate()
        .map(|(index, field)| {
            let count = catalog.books.iter().filter(|book| book.values.contains_key(&field.name)).count();
            format!("{}. {}　{count} 本有值", index + 1, describe(field))
        })
        .collect();
    if lines.is_empty() {
        lines.push("還沒有自訂欄位（fields add 新增）。".to_owned());
    }
    print_lines(&lines);
    Ok(())
}

fn book_lines(session: &Session, book: &Listed) -> Vec<String> {
    let mut lines = vec![format!("{}　{}", book.title, book.file)];
    let values: Vec<String> = session
        .catalog
        .fields
        .iter()
        .filter_map(|field| {
            let values = book.values.get(&field.name)?;
            let joined: Vec<String> = values.iter().map(ToString::to_string).collect();
            Some(format!("{}：{}", field.name, joined.join("、")))
        })
        .collect();
    if !values.is_empty() {
        lines.push(format!("    {}", values.join(" · ")));
    } else if !book.cataloged {
        lines.push("    （書目還沒有這本）".to_owned());
    }
    lines
}

pub fn books(args: &BooksArgs) -> Outcome {
    let session = Session::open(&args.volume.volume)?;
    let filter = args.field.as_deref().zip(args.value.as_deref());
    let books: Vec<Listed> = session
        .books()
        .into_iter()
        .filter(|book| {
            filter.is_none_or(|(field, value)| {
                book.values
                    .get(field)
                    .is_some_and(|values| values.iter().any(|candidate| candidate.to_string() == value))
            })
        })
        .collect();
    let mut lines: Vec<String> = books.iter().flat_map(|book| book_lines(&session, book)).collect();
    lines.push(format!("共 {} 本", books.len()));
    print_lines(&lines);
    Ok(())
}

fn mode(add: bool, remove: bool, values: &[String]) -> Outcome<Mode> {
    let mode = if add {
        Mode::Add
    } else if remove {
        Mode::Remove
    } else {
        Mode::Replace
    };
    if mode != Mode::Replace && values.is_empty() {
        return Err(Problem::Usage("--add、--remove 要給至少一個值".to_owned()));
    }
    Ok(mode)
}

pub fn set_values(args: &SetArgs) -> Outcome {
    let mode = mode(args.add, args.remove, &args.values)?;
    let changes = vec![BatchChange { field: args.field.clone(), mode, values: args.values.clone() }];
    print_report(edit(&args.volume.volume, &Edit::SetValues { book: args.book.clone(), changes }, args.apply.apply))
}

pub fn set_batch(args: &SetBatchArgs) -> Outcome {
    let mode = mode(args.add, args.remove, &args.values)?;
    let change = BatchChange { field: args.field.clone(), mode, values: args.values.clone() };
    print_report(edit(
        &args.volume.volume,
        &Edit::SetBatch { books: args.books.clone(), changes: vec![change] },
        args.apply.apply,
    ))
}

pub fn remove_books(args: &RemoveArgs) -> Outcome {
    print_report(actions::library::remove_books(&args.volume.volume, &args.books, args.apply.apply))
}

pub fn repair_pdfs(args: &RepairPdfArgs) -> Outcome {
    print_report(actions::library::repair_pdfs(&args.volume.volume, &args.books, args.apply.apply))
}

pub fn rebuild_novels(args: &RebuildNovelArgs) -> Outcome {
    print_report(actions::library::rebuild_novels(&args.volume.volume, &args.books, args.apply.apply))
}
