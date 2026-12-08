//! 書庫的子命令：fields（自訂欄位）、books（列出書）、set（改值）、remove（移除書）。

use std::path::Path;

use clap::{Args, Subcommand, ValueEnum};

use super::{APPLY_HINT, Volume, print_lines};
use crate::device::database::EJECT_NOTICE;
use crate::library::fields::{self, Change, describe};
use crate::library::removing::{lines as removal_lines, remove, removed_books_dir};
use crate::library::values::{Mode, set};
use crate::library::{Listed, Session};
use crate::paths::{Local, display};
use crate::problem::{Outcome, Problem};
use crate::zen::catalog::{Catalog, Field, FieldType, Show};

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
    /// 改型別、單複數、顯示方式或順序（值轉不過去時整個不改）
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
pub struct RemoveArgs {
    #[command(flatten)]
    volume: Volume,
    /// 要移除的書（寫法同 set）
    #[arg(required = true)]
    books: Vec<String>,
    #[command(flatten)]
    apply: Apply,
}

/// 讀書庫、在記憶體裡改、預覽或寫回；預覽與執行印同樣的說明
fn edit(
    volume: &Path,
    apply: bool,
    change: impl FnOnce(&Session, &mut Catalog) -> Result<Vec<String>, String>,
) -> Outcome {
    let session = Session::open(volume)?;
    let mut catalog = session.catalog.clone();
    let mut lines =
        change(&session, &mut catalog).map_err(|reason| Problem::Refused(format!("{reason}；沒有變更。")))?;
    if !apply {
        lines.push(APPLY_HINT.to_owned());
        print_lines(&lines);
        return Ok(());
    }
    let backup = session.save(&catalog, &Local::from_environment()?)?;
    lines.push("書目已更新。".to_owned());
    lines.extend(backup.map(|backup| format!("已備份書目 → {}", display(&backup))));
    lines.push(EJECT_NOTICE.to_owned());
    print_lines(&lines);
    Ok(())
}

pub fn fields(args: &FieldsArgs) -> Outcome {
    let volume = args.volume.volume.as_path();
    match &args.action {
        None => list_fields(volume),
        Some(FieldAction::Add { name, number, multiple, show, apply }) => edit(volume, apply.apply, |_, catalog| {
            let kind = if *number { FieldType::Number } else { FieldType::Text };
            let field = Field { name: name.clone(), kind, multiple: *multiple, show: (*show).into() };
            fields::add(catalog, field).map(|line| vec![line])
        }),
        Some(FieldAction::Rename { from, to, apply }) => {
            edit(volume, apply.apply, |_, catalog| fields::rename(catalog, from, to).map(|line| vec![line]))
        }
        Some(FieldAction::Delete { name, apply }) => {
            edit(volume, apply.apply, |_, catalog| fields::delete(catalog, name).map(|line| vec![line]))
        }
        Some(FieldAction::Change { name, kind, multiple, single, show, position, apply }) => {
            let multiple = if *multiple { Some(true) } else { single.then_some(false) };
            let change =
                Change { kind: kind.map(Into::into), multiple, show: show.map(Into::into), position: *position };
            edit(volume, apply.apply, |_, catalog| fields::change(catalog, name, change))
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

pub fn set_values(args: &SetArgs) -> Outcome {
    let mode = if args.add {
        Mode::Add
    } else if args.remove {
        Mode::Remove
    } else {
        Mode::Replace
    };
    if mode != Mode::Replace && args.values.is_empty() {
        return Err(Problem::Usage("--add、--remove 要給至少一個值".to_owned()));
    }
    let session = Session::open(&args.volume.volume)?;
    let book = session.find(&args.book)?;
    edit(&args.volume.volume, args.apply.apply, |_, catalog| {
        let index = Session::entry_index(catalog, &book);
        set(catalog, index, &args.field, mode, &args.values).map(|line| vec![line])
    })
}

pub fn remove_books(args: &RemoveArgs) -> Outcome {
    let session = Session::open(&args.volume.volume)?;
    let mut books: Vec<Listed> = Vec::new();
    for query in &args.books {
        let book = session.find(query)?;
        if books.iter().all(|chosen| chosen.id != book.id) {
            books.push(book);
        }
    }
    let local = Local::from_environment()?;
    let directory = removed_books_dir(&local);
    let mut lines = removal_lines(&books, &directory);
    if !args.apply.apply {
        lines.push(APPLY_HINT.to_owned());
        print_lines(&lines);
        return Ok(());
    }
    let failed = remove(&session, &books, &local, &directory)?;
    lines.push(format!("已移除 {} 本。", books.len() - failed.len()));
    if !failed.is_empty() {
        lines.push("這些已從書目拿掉，但 Kobo 上的檔刪不掉（Zen 會當成沒有資料的書列出）：".to_owned());
        lines.extend(failed.iter().map(|line| format!("  {line}")));
    }
    lines.push(EJECT_NOTICE.to_owned());
    print_lines(&lines);
    Ok(())
}
