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
    /// 場次、節、第幾首、移到第幾節的第幾首（`None` 是最後面）
    Transfer(usize, usize, usize, usize, Option<usize>),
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
        Change::Transfer(at, part, index, to, position) => {
            let length = section(setlist, *at, *to)?.books.len();
            let length = if part == to { length.saturating_sub(1) } else { length };
            let position = position.unwrap_or(length);
            if position > length {
                return Err(format!("位置超出範圍（那一節共 {length} 首）"));
            }
            let piece = take(section(setlist, *at, *part)?, *index)?;
            section(setlist, *at, *to)?.books.insert(position, piece);
        }
    }
    Ok(())
}

/// 視窗把一個場次攤平成一列一列拖曳：節的標題列與曲子列
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Row {
    /// 第幾節的標題
    Header(usize),
    /// 第幾節的第幾首
    Piece(usize, usize),
}

/// 只有一個沒有名稱的節時沒有標題列
pub fn rows(concert: &Concert) -> Vec<Row> {
    let headed = concert.sections.len() > 1 || concert.sections.iter().any(|section| !section.name.is_empty());
    let mut rows = Vec::new();
    for (part, section) in concert.sections.iter().enumerate() {
        if headed {
            rows.push(Row::Header(part));
        }
        rows.extend((0..section.books.len()).map(|index| Row::Piece(part, index)));
    }
    rows
}

/// 拿掉第 `from` 列後，第 `to` 列前面的那些列
fn above(rows: &[Row], from: usize, to: usize) -> impl Iterator<Item = Row> + '_ {
    rows.iter().enumerate().filter(move |(at, _)| *at != from).map(|(_, row)| *row).take(to)
}

/// 第 `from` 列拖到第 `to` 列（拿掉原本那列後的位置）要做的修改；位置沒變是 `None`。
/// 曲子落在它上面最近的節標題那一節（第一個標題之前算第一節最前面）；標題是整節移動
pub fn drag_row(at: usize, concert: &Concert, from: usize, to: usize) -> Option<Change> {
    let rows = rows(concert);
    match *rows.get(from)? {
        Row::Header(part) => {
            let target = above(&rows, from, to).filter(|row| matches!(row, Row::Header(_))).count();
            (target != part).then_some(Change::MoveSection(at, part, target))
        }
        Row::Piece(part, index) => {
            let (mut section, mut position) = (0, 0);
            for row in above(&rows, from, to) {
                match row {
                    Row::Header(found) => (section, position) = (found, 0),
                    Row::Piece(..) => position += 1,
                }
            }
            if section == part {
                (position != index).then_some(Change::Move(at, part, index, position))
            } else {
                Some(Change::Transfer(at, part, index, section, Some(position)))
            }
        }
    }
}

/// 拖著節標題時，輔助線要畫在整節實際會落下的邊界（其他列原樣）
pub fn shown_slot(concert: &Concert, from: usize, slot: usize) -> usize {
    let rows = rows(concert);
    let Some(Row::Header(part)) = rows.get(from).copied() else { return slot };
    let to = if slot > from { slot - 1 } else { slot };
    let target = above(&rows, from, to).filter(|row| matches!(row, Row::Header(_))).count();
    if target == part {
        return from;
    }
    let mut others =
        rows.iter().enumerate().filter(|(at, row)| *at != from && matches!(row, Row::Header(_))).map(|(at, _)| at);
    others.nth(target).unwrap_or(rows.len())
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
                Change::Transfer(0, 0, 0, 1, None),
                Change::MoveConcert(1, 0),
            ],
        );
        assert_eq!(setlist.concerts[0].name, "二");
        let sections = &setlist.concerts[1].sections;
        assert_eq!(sections[0].books, [piece("乙")]);
        assert_eq!(sections[1].books, [piece("甲")]);
        assert!(apply(&mut setlist, &Change::Remove(1, 1, 1)).is_err());
        assert!(apply(&mut setlist, &Change::Transfer(1, 0, 0, 5, None)).is_err());
        assert_eq!(setlist.concerts[1].sections[0].books, [piece("乙")], "失敗時不動");
        assert!(apply(&mut setlist, &Change::AddConcert("  ".to_owned())).is_err());
        assert!(apply(&mut setlist, &Change::RemoveSection(0, 0)).is_err(), "最後一節");
        run(&mut setlist, &[Change::RemoveSection(1, 0), Change::Add(1, 0, vec![piece("甲")])]);
        run(&mut setlist, &[Change::RemoveBook(1, 0, "甲".to_owned())]);
        assert!(setlist.concerts[1].sections[0].books.is_empty(), "重複的一起拿掉");
    }

    fn concert(sections: &[(&str, &[&str])]) -> Concert {
        let sections = sections
            .iter()
            .map(|(name, books)| Section {
                name: (*name).to_owned(),
                books: books.iter().map(|id| piece(id)).collect(),
            })
            .collect();
        Concert { name: "場".to_owned(), sections }
    }

    fn dragged(concert: &Concert, from: usize, to: usize) -> Vec<(String, String)> {
        let mut setlist = Setlist { concerts: vec![concert.clone()] };
        if let Some(change) = drag_row(0, concert, from, to) {
            apply(&mut setlist, &change).unwrap();
        }
        setlist.concerts[0]
            .sections
            .iter()
            .map(|section| {
                (section.name.clone(), section.books.iter().map(|piece| piece.id.as_str()).collect::<String>())
            })
            .collect()
    }

    fn expect(found: &[(String, String)], wanted: &[(&str, &str)]) {
        let found: Vec<(&str, &str)> = found.iter().map(|(name, books)| (name.as_str(), books.as_str())).collect();
        assert_eq!(found, wanted);
    }

    #[test]
    fn dragging_rows_moves_pieces_and_sections() {
        // 列：0 上、1 甲、2 乙、3 下、4 丙、5 空
        let split = concert(&[("上", &["甲", "乙"]), ("下", &["丙"]), ("空", &[])]);
        expect(&dragged(&split, 1, 2), &[("上", "乙甲"), ("下", "丙"), ("空", "")]);
        expect(&dragged(&split, 1, 3), &[("上", "乙"), ("下", "甲丙"), ("空", "")]);
        expect(&dragged(&split, 4, 1), &[("上", "丙甲乙"), ("下", ""), ("空", "")]);
        expect(&dragged(&split, 1, 5), &[("上", "乙"), ("下", "丙"), ("空", "甲")]);
        expect(&dragged(&split, 4, 0), &[("上", "丙甲乙"), ("下", ""), ("空", "")]);
        expect(&dragged(&split, 3, 0), &[("下", "丙"), ("上", "甲乙"), ("空", "")]);
        expect(&dragged(&split, 0, 5), &[("下", "丙"), ("空", ""), ("上", "甲乙")]);
        assert_eq!(drag_row(0, &split, 3, 2), None, "落在原本的節裡面等於沒動");
        assert_eq!(drag_row(0, &split, 1, 1), None);
        assert_eq!(shown_slot(&split, 0, 5), 5, "輔助線貼到節的邊界");
        assert_eq!(shown_slot(&split, 3, 0), 0);
        assert_eq!(shown_slot(&split, 3, 1), 3, "還在上一節裡面：留在原位");
        assert_eq!(shown_slot(&split, 1, 4), 4, "曲子列原樣");
        let plain = concert(&[("", &["甲", "乙", "丙"])]);
        assert_eq!(rows(&plain).len(), 3, "沒有標題列");
        expect(&dragged(&plain, 2, 0), &[("", "丙甲乙")]);
        expect(&dragged(&plain, 0, 2), &[("", "乙丙甲")]);
    }
}
