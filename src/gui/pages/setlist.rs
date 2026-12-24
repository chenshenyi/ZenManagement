//! 演出清單頁：改的是記在視窗裡的草稿，按「儲存…」才經 `actions::setlist`（跟命令列同一個函式）寫回。

use std::rc::Rc;
use std::sync::Arc;

use super::{model, strings};
use crate::actions::setlist::{open, save as save_setlist, title};
use crate::gui::shell::Gui;
use crate::gui::ui::{SetlistPiece, SetlistSection};
use crate::library::Listed;
use crate::library::setlist::{Change, apply};
use crate::zen::setlist::{Loaded, Piece};

/// 草稿與它是從哪個內容改起的
#[derive(Debug, Default)]
pub struct Draft {
    pub loaded: Option<Loaded>,
    /// 改過、還沒儲存
    pub dirty: bool,
    pub search: String,
}

/// 搜尋到的書（下拉選單的內容）
fn matches(books: Vec<Listed>, search: &str) -> Vec<Listed> {
    let search = search.to_lowercase();
    books
        .into_iter()
        .filter(|book| book.title.to_lowercase().contains(&search) || book.file.to_lowercase().contains(&search))
        .collect()
}

/// 重新讀取後：Kobo 上的清單沒變時留著還沒儲存的草稿
pub fn refresh(gui: &Rc<Gui>) {
    let opened = open(&gui.volume());
    let globals = gui.globals();
    let mut state = gui.state.borrow_mut();
    match opened {
        Ok((_, loaded)) => {
            let draft = &mut state.setlist;
            let kept = draft.dirty && draft.loaded.as_ref().is_some_and(|old| old.seen == loaded.seen);
            if !kept {
                draft.loaded = Some(loaded);
                draft.dirty = false;
            }
            globals.set_setlist_problem("".into());
        }
        Err(problem) => {
            state.setlist.loaded = None;
            state.setlist.dirty = false;
            globals.set_setlist_problem(problem.message().into());
        }
    }
    drop(state);
    show(gui);
}

/// 把草稿寫到畫面
fn show(gui: &Rc<Gui>) {
    let globals = gui.globals();
    let state = gui.state.borrow();
    let draft = &state.setlist;
    let (Some(session), Some(loaded)) = (state.session.as_ref(), draft.loaded.as_ref()) else {
        globals.set_setlist_sections(model(Vec::new()));
        globals.set_setlist_choices(strings(Vec::new()));
        globals.set_setlist_dirty(false);
        return;
    };
    let sections = loaded.setlist.sections.iter().map(|section| {
        let pieces = section.books.iter().map(|piece| SetlistPiece { title: title(session, piece).into() });
        SetlistSection { name: section.name.as_str().into(), pieces: model(pieces.collect()) }
    });
    globals.set_setlist_sections(model(sections.collect()));
    let choices = matches(session.books(), &draft.search);
    globals.set_setlist_choices(strings(choices.into_iter().map(|book| book.title)));
    globals.set_setlist_dirty(draft.dirty);
}

fn change(gui: &Rc<Gui>, change: &Change) {
    let result = {
        let mut state = gui.state.borrow_mut();
        let draft = &mut state.setlist;
        let Some(loaded) = draft.loaded.as_mut() else { return };
        let result = apply(&mut loaded.setlist, change);
        draft.dirty |= result.is_ok();
        result
    };
    if let Err(reason) = result {
        gui.show_error("演出清單", &reason);
    }
    show(gui);
}

pub fn search(gui: &Rc<Gui>, text: &str) {
    text.clone_into(&mut gui.state.borrow_mut().setlist.search);
    show(gui);
}

fn index(value: i32) -> usize {
    usize::try_from(value).unwrap_or(usize::MAX)
}

pub fn add_section(gui: &Rc<Gui>, name: &str) {
    change(gui, &Change::AddSection(name.to_owned()));
}

pub fn rename_section(gui: &Rc<Gui>, section: i32, name: &str) {
    change(gui, &Change::RenameSection(index(section), name.to_owned()));
}

pub fn remove_section(gui: &Rc<Gui>, section: i32) {
    change(gui, &Change::RemoveSection(index(section)));
}

pub fn move_section(gui: &Rc<Gui>, from: i32, to: i32) {
    change(gui, &Change::MoveSection(index(from), index(to)));
}

/// `choice` 是下拉選單（搜尋結果）的第幾本
pub fn add_piece(gui: &Rc<Gui>, section: i32, choice: i32) {
    let piece = {
        let state = gui.state.borrow();
        let books = state.session.as_ref().map(|session| matches(session.books(), &state.setlist.search));
        books.and_then(|books| books.into_iter().nth(index(choice)))
    };
    if let Some(book) = piece {
        change(gui, &Change::Add(index(section), vec![Piece { id: book.id, file: book.file }]));
    }
}

pub fn remove_piece(gui: &Rc<Gui>, section: i32, piece: i32) {
    change(gui, &Change::Remove(index(section), index(piece)));
}

pub fn move_piece(gui: &Rc<Gui>, section: i32, from: i32, to: i32) {
    change(gui, &Change::Move(index(section), index(from), index(to)));
}

pub fn revert(gui: &Rc<Gui>) {
    gui.state.borrow_mut().setlist.dirty = false;
    refresh(gui);
}

pub fn save(gui: &Rc<Gui>) {
    let Some(loaded) = gui.state.borrow().setlist.loaded.clone() else { return };
    let volume = gui.volume();
    gui.propose_then(
        "儲存演出清單",
        "儲存",
        false,
        Arc::new(move |apply| save_setlist(&volume, &loaded.setlist, loaded.seen.as_deref(), apply)),
        Some(Box::new(|saved: &Rc<Gui>| saved.state.borrow_mut().setlist.dirty = false)),
    );
}
