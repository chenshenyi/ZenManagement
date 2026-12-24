//! 演出清單的修改：場次與曲序。編號都從 0 開始；超出範圍時回傳原因。

use crate::zen::setlist::{Piece, Section, Setlist};

/// 一個修改
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    AddSection(String),
    RenameSection(usize, String),
    RemoveSection(usize),
    /// 第幾個場次移到第幾個
    MoveSection(usize, usize),
    /// 加在場次最後面
    Add(usize, Vec<Piece>),
    /// 場次、第幾首
    Remove(usize, usize),
    /// 場次、第幾首、移到第幾首
    Move(usize, usize, usize),
}

fn section(setlist: &mut Setlist, at: usize) -> Result<&mut Section, String> {
    setlist.sections.get_mut(at).ok_or_else(|| format!("沒有第 {} 個場次", at + 1))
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

pub fn apply(setlist: &mut Setlist, change: &Change) -> Result<(), String> {
    match change {
        Change::AddSection(name) => setlist.sections.push(Section { name: named(name)?, books: Vec::new() }),
        Change::RenameSection(at, name) => section(setlist, *at)?.name = named(name)?,
        Change::RemoveSection(at) => {
            section(setlist, *at)?;
            setlist.sections.remove(*at);
        }
        Change::MoveSection(from, to) => shift(&mut setlist.sections, *from, *to)?,
        Change::Add(at, pieces) => section(setlist, *at)?.books.extend(pieces.iter().cloned()),
        Change::Remove(at, index) => {
            let books = &mut section(setlist, *at)?.books;
            if *index >= books.len() {
                return Err(format!("這個場次沒有第 {} 首", index + 1));
            }
            books.remove(*index);
        }
        Change::Move(at, from, to) => shift(&mut section(setlist, *at)?.books, *from, *to)?,
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sections_and_pieces_can_be_reordered() {
        let piece = |id: &str| Piece { id: id.to_owned(), file: format!("{id}.pdf") };
        let mut setlist = Setlist::default();
        for change in [
            Change::AddSection("一".to_owned()),
            Change::AddSection(" 二 ".to_owned()),
            Change::Add(0, vec![piece("甲"), piece("乙"), piece("甲")]),
            Change::Move(0, 2, 0),
            Change::Remove(0, 1),
            Change::MoveSection(1, 0),
        ] {
            apply(&mut setlist, &change).unwrap();
        }
        assert_eq!(setlist.sections[0].name, "二");
        assert_eq!(setlist.sections[1].books, [piece("甲"), piece("乙")]);
        assert!(apply(&mut setlist, &Change::Remove(1, 2)).is_err());
        assert!(apply(&mut setlist, &Change::AddSection("  ".to_owned())).is_err());
        assert!(apply(&mut setlist, &Change::RemoveSection(2)).is_err());
    }
}
