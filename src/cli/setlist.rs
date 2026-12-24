//! setlist：列出或修改演出清單。場次與曲目的編號從 1 開始。

use std::num::NonZeroUsize;

use clap::{Args, Subcommand};

use super::library::Apply;
use super::{Volume, print_lines, print_report};
use crate::actions::setlist::{edit, lines, open};
use crate::library::setlist::Change;
use crate::problem::Outcome;
use crate::zen::setlist::Piece;

#[derive(Debug, Args)]
pub struct SetlistArgs {
    #[command(flatten)]
    volume: Volume,
    #[command(subcommand)]
    action: Option<SetlistAction>,
}

#[derive(Debug, Subcommand)]
enum SetlistAction {
    /// 新增場次（預設只預覽）
    SectionAdd {
        name: String,
        #[command(flatten)]
        apply: Apply,
    },
    /// 場次改名
    SectionRename {
        section: NonZeroUsize,
        name: String,
        #[command(flatten)]
        apply: Apply,
    },
    /// 刪除場次（書檔不動）
    SectionRemove {
        section: NonZeroUsize,
        #[command(flatten)]
        apply: Apply,
    },
    /// 調整場次順序
    SectionMove {
        section: NonZeroUsize,
        #[arg(long)]
        position: NonZeroUsize,
        #[command(flatten)]
        apply: Apply,
    },
    /// 把書加到場次最後面（--book 可給很多次，照給的順序）
    Add {
        section: NonZeroUsize,
        #[arg(long = "book", required = true)]
        books: Vec<String>,
        #[command(flatten)]
        apply: Apply,
    },
    /// 從場次拿掉一首
    Remove {
        section: NonZeroUsize,
        number: NonZeroUsize,
        #[command(flatten)]
        apply: Apply,
    },
    /// 調整曲序
    Move {
        section: NonZeroUsize,
        number: NonZeroUsize,
        #[arg(long)]
        position: NonZeroUsize,
        #[command(flatten)]
        apply: Apply,
    },
}

const fn at(number: NonZeroUsize) -> usize {
    number.get() - 1
}

pub fn run(args: &SetlistArgs) -> Outcome {
    let volume = args.volume.volume.as_path();
    let Some(action) = &args.action else {
        let (session, loaded) = open(volume)?;
        print_lines(&lines(&session, &loaded.setlist));
        return Ok(());
    };
    let (change, apply) = match action {
        SetlistAction::SectionAdd { name, apply } => (Change::AddSection(name.clone()), apply),
        SetlistAction::SectionRename { section, name, apply } => {
            (Change::RenameSection(at(*section), name.clone()), apply)
        }
        SetlistAction::SectionRemove { section, apply } => (Change::RemoveSection(at(*section)), apply),
        SetlistAction::SectionMove { section, position, apply } => {
            (Change::MoveSection(at(*section), at(*position)), apply)
        }
        SetlistAction::Add { section, books, apply } => {
            let (session, _) = open(volume)?;
            let pieces = books
                .iter()
                .map(|query| session.find(query).map(|book| Piece { id: book.id, file: book.file }))
                .collect::<Outcome<Vec<_>>>()?;
            (Change::Add(at(*section), pieces), apply)
        }
        SetlistAction::Remove { section, number, apply } => (Change::Remove(at(*section), at(*number)), apply),
        SetlistAction::Move { section, number, position, apply } => {
            (Change::Move(at(*section), at(*number), at(*position)), apply)
        }
    };
    print_report(edit(volume, &change, apply.apply))
}
