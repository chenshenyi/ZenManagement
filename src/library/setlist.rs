//! 演出清單的修改：場次、節與曲序。編號都從 0 開始；超出範圍時回傳原因。

use crate::zen::setlist::{Concert, Piece, Section, Setlist};

/// 一個修改
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    AddConcert(String),
    RenameConcert(usize, String),
    RemoveConcert(usize),
    /// 第幾個場次移到第幾個
    MoveConcert(usize, usize),
    /// 場次、節的名稱（可以是空的）
    AddSection(usize, String),
    RenameSection(usize, usize, String),
    /// 場次、節；場次的最後一節不能刪
    RemoveSection(usize, usize),
    /// 場次、第幾節移到第幾節
    MoveSection(usize, usize, usize),
    /// 場次、節；加在最後面
    Add(usize, usize, Vec<Piece>),
    /// 場次、節、第幾首
    Remove(usize, usize, usize),
    /// 場次、節、書的識別碼：這一節裡這本書全部拿掉
    RemoveBook(usize, usize, String),
    /// 場次、節、第幾首、移到第幾首
    Move(usize, usize, usize, usize),
    /// 場次、節、第幾首、移到第幾節的最後面
    Transfer(usize, usize, usize, usize),
}

fn concert(setlist: &mut Setlist, at: usize) -> Result<&mut Concert, String> {
    setlist.concerts.get_mut(at).ok_or_else(|| format!("沒有第 {} 個場次", at + 1))
}

fn section(setlist: &mut Setlist, at: usize, part: usize) -> Result<&mut Section, String> {
    concert(setlist, at)?.sections.get_mut(part).ok_or_else(|| format!("這個場次沒有第 {} 節", part + 1))
}

fn named(name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() { Err("場次要有名稱".to_owned()) } else { Ok(name.to_owned()) }
}

fn shift<T>(items: &mut Vec<T>, from: usize, to: usize) -> Result<(), String> {
    if from >= items.len() || to >= items.len() {
        return Err(format!("位置超出範圍（共 {} 個）", items.len()));
    }
    let item = items.remove(from);
    items.insert(to, item);
    Ok(())
}

fn take(section: &mut Section, index: usize) -> Result<Piece, String> {
    if index >= section.books.len() {
        return Err(format!("這一節沒有第 {} 首", index + 1));
    }
    Ok(section.books.remove(index))
}

pub fn apply(setlist: &mut Setlist, change: &Change) -> Result<(), String> {
    match change {
        Change::AddConcert(name) => {
            setlist.concerts.push(Concert { name: named(name)?, sections: vec![Section::default()] });
        }
        Change::RenameConcert(at, name) => concert(setlist, *at)?.name = named(name)?,
        Change::RemoveConcert(at) => {
            concert(setlist, *at)?;
            setlist.concerts.remove(*at);
        }
        Change::MoveConcert(from, to) => shift(&mut setlist.concerts, *from, *to)?,
        Change::AddSection(at, name) => {
            let section = Section { name: name.trim().to_owned(), books: Vec::new() };
            concert(setlist, *at)?.sections.push(section);
        }
        Change::RenameSection(at, part, name) => {
            name.trim().clone_into(&mut section(setlist, *at, *part)?.name);
        }
        Change::RemoveSection(at, part) => {
            section(setlist, *at, *part)?;
            let sections = &mut concert(setlist, *at)?.sections;
            if sections.len() == 1 {
                return Err("場次至少要有一節".to_owned());
            }
            sections.remove(*part);
        }
        Change::MoveSection(at, from, to) => shift(&mut concert(setlist, *at)?.sections, *from, *to)?,
        Change::Add(at, part, pieces) => section(setlist, *at, *part)?.books.extend(pieces.iter().cloned()),
        Change::Remove(at, part, index) => {
            take(section(setlist, *at, *part)?, *index)?;
        }
        Change::RemoveBook(at, part, id) => section(setlist, *at, *part)?.books.retain(|piece| piece.id != *id),
        Change::Move(at, part, from, to) => shift(&mut section(setlist, *at, *part)?.books, *from, *to)?,
        Change::Transfer(at, part, index, to) => {
            section(setlist, *at, *to)?;
            let piece = take(section(setlist, *at, *part)?, *index)?;
            section(setlist, *at, *to)?.books.push(piece);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn piece(id: &str) -> Piece {
        Piece { id: id.to_owned(), file: format!("{id}.pdf") }
    }

    fn run(setlist: &mut Setlist, changes: &[Change]) {
        for change in changes {
            apply(setlist, change).unwrap();
        }
    }

    #[test]
    fn concerts_sections_and_pieces_can_be_edited() {
        let mut setlist = Setlist::default();
        run(
            &mut setlist,
            &[
                Change::AddConcert("一".to_owned()),
                Change::AddConcert(" 二 ".to_owned()),
                Change::Add(0, 0, vec![piece("甲"), piece("乙"), piece("甲")]),
                Change::Move(0, 0, 2, 0),
                Change::Remove(0, 0, 1),
                Change::AddSection(0, "下半".to_owned()),
                Change::Transfer(0, 0, 0, 1),
                Change::MoveConcert(1, 0),
            ],
        );
        assert_eq!(setlist.concerts[0].name, "二");
        let sections = &setlist.concerts[1].sections;
        assert_eq!(sections[0].books, [piece("乙")]);
        assert_eq!(sections[1].books, [piece("甲")]);
        assert!(apply(&mut setlist, &Change::Remove(1, 1, 1)).is_err());
        assert!(apply(&mut setlist, &Change::Transfer(1, 0, 0, 5)).is_err());
        assert_eq!(setlist.concerts[1].sections[0].books, [piece("乙")], "失敗時不動");
        assert!(apply(&mut setlist, &Change::AddConcert("  ".to_owned())).is_err());
        assert!(apply(&mut setlist, &Change::RemoveSection(0, 0)).is_err(), "最後一節");
        run(&mut setlist, &[Change::RemoveSection(1, 0), Change::Add(1, 0, vec![piece("甲")])]);
        run(&mut setlist, &[Change::RemoveBook(1, 0, "甲".to_owned())]);
        assert!(setlist.concerts[1].sections[0].books.is_empty(), "重複的一起拿掉");
    }
}
