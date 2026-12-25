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
    ConcertAdd {
        name: String,
        #[command(flatten)]
        apply: Apply,
    },
    /// 場次改名
    ConcertRename {
        concert: NonZeroUsize,
        name: String,
        #[command(flatten)]
        apply: Apply,
    },
    /// 刪除場次（書檔不動）
    ConcertRemove {
        concert: NonZeroUsize,
        #[command(flatten)]
        apply: Apply,
    },
    /// 調整場次順序
    ConcertMove {
        concert: NonZeroUsize,
        #[arg(long)]
        position: NonZeroUsize,
        #[command(flatten)]
        apply: Apply,
    },
    /// 在場次最後面新增一節
    SectionAdd {
        concert: NonZeroUsize,
        #[arg(default_value = "")]
        name: String,
        #[command(flatten)]
        apply: Apply,
    },
    /// 節改名（空字串是沒有名稱）
    SectionRename {
        concert: NonZeroUsize,
        section: NonZeroUsize,
        name: String,
        #[command(flatten)]
        apply: Apply,
    },
    /// 刪除一節（裡面的曲子一起從清單拿掉）
    SectionRemove {
        concert: NonZeroUsize,
        section: NonZeroUsize,
        #[command(flatten)]
        apply: Apply,
    },
    /// 調整節的順序
    SectionMove {
        concert: NonZeroUsize,
        section: NonZeroUsize,
        #[arg(long)]
        position: NonZeroUsize,
        #[command(flatten)]
        apply: Apply,
    },
    /// 把書加到某一節最後面（--book 可給很多次，照給的順序）
    Add {
        concert: NonZeroUsize,
        #[arg(long, default_value = "1")]
        section: NonZeroUsize,
        #[arg(long = "book", required = true)]
        books: Vec<String>,
        #[command(flatten)]
        apply: Apply,
    },
    /// 從某一節拿掉一首
    Remove {
        concert: NonZeroUsize,
        number: NonZeroUsize,
        #[arg(long, default_value = "1")]
        section: NonZeroUsize,
        #[command(flatten)]
        apply: Apply,
    },
    /// 調整曲序；給 --to-section 時移到那一節（沒給 --position 是最後面）
    Move {
        concert: NonZeroUsize,
        number: NonZeroUsize,
        #[arg(long, default_value = "1")]
        section: NonZeroUsize,
        #[arg(long, required_unless_present = "to_section")]
        position: Option<NonZeroUsize>,
        #[arg(long)]
        to_section: Option<NonZeroUsize>,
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
        SetlistAction::ConcertAdd { name, apply } => (Change::AddConcert(name.clone()), apply),
        SetlistAction::ConcertRename { concert, name, apply } => {
            (Change::RenameConcert(at(*concert), name.clone()), apply)
        }
        SetlistAction::ConcertRemove { concert, apply } => (Change::RemoveConcert(at(*concert)), apply),
        SetlistAction::ConcertMove { concert, position, apply } => {
            (Change::MoveConcert(at(*concert), at(*position)), apply)
        }
        SetlistAction::SectionAdd { concert, name, apply } => (Change::AddSection(at(*concert), name.clone()), apply),
        SetlistAction::SectionRename { concert, section, name, apply } => {
            (Change::RenameSection(at(*concert), at(*section), name.clone()), apply)
        }
        SetlistAction::SectionRemove { concert, section, apply } => {
            (Change::RemoveSection(at(*concert), at(*section)), apply)
        }
        SetlistAction::SectionMove { concert, section, position, apply } => {
            (Change::MoveSection(at(*concert), at(*section), at(*position)), apply)
        }
        SetlistAction::Add { concert, section, books, apply } => {
            let (session, _) = open(volume)?;
            let pieces = books
                .iter()
                .map(|query| session.find(query).map(|book| Piece { id: book.id, file: book.file }))
                .collect::<Outcome<Vec<_>>>()?;
            (Change::Add(at(*concert), at(*section), pieces), apply)
        }
        SetlistAction::Remove { concert, number, section, apply } => {
            (Change::Remove(at(*concert), at(*section), at(*number)), apply)
        }
        SetlistAction::Move { concert, number, section, position, to_section, apply } => {
            let (concert, section, number) = (at(*concert), at(*section), at(*number));
            let change = to_section.map_or_else(
                || Change::Move(concert, section, number, position.map_or(number, at)),
                |to| Change::Transfer(concert, section, number, at(to), position.map(at)),
            );
            (change, apply)
        }
    };
    print_report(edit(volume, &change, apply.apply))
}
