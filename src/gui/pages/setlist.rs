//! 演出清單頁：改的是記在視窗裡的草稿，按「儲存…」才經 `actions::setlist`（跟命令列同一個函式）寫回。

use std::rc::Rc;
use std::sync::Arc;

use super::library::concerts;
use super::model;
use crate::actions::setlist::{open, save as save_setlist, title};
use crate::gui::shell::Gui;
use crate::gui::ui::{SetlistConcert, SetlistPiece, SetlistSection};
use crate::library::setlist::{Change, apply};
use crate::zen::setlist::Loaded;

/// 草稿與它是從哪個內容改起的
#[derive(Debug, Default)]
pub struct Draft {
    pub loaded: Option<Loaded>,
    /// 改過、還沒儲存
    pub dirty: bool,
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
    concerts::load(gui);
}

/// 把草稿寫到畫面
fn show(gui: &Rc<Gui>) {
    let globals = gui.globals();
    let state = gui.state.borrow();
    let draft = &state.setlist;
    let (Some(session), Some(loaded)) = (state.session.as_ref(), draft.loaded.as_ref()) else {
        globals.set_setlist_concerts(model(Vec::new()));
        globals.set_setlist_dirty(false);
        return;
    };
    let concerts = loaded.setlist.concerts.iter().map(|concert| {
        let sections = concert.sections.iter().map(|section| {
            let pieces = section.books.iter().map(|piece| SetlistPiece { title: title(session, piece).into() });
            SetlistSection { name: section.name.as_str().into(), pieces: model(pieces.collect()) }
        });
        SetlistConcert { name: concert.name.as_str().into(), sections: model(sections.collect()) }
    });
    globals.set_setlist_concerts(model(concerts.collect()));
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

fn index(value: i32) -> usize {
    usize::try_from(value).unwrap_or(usize::MAX)
}

pub fn add_concert(gui: &Rc<Gui>, name: &str) {
    change(gui, &Change::AddConcert(name.to_owned()));
}

pub fn rename_concert(gui: &Rc<Gui>, concert: i32, name: &str) {
    change(gui, &Change::RenameConcert(index(concert), name.to_owned()));
}

pub fn remove_concert(gui: &Rc<Gui>, concert: i32) {
    change(gui, &Change::RemoveConcert(index(concert)));
}

pub fn move_concert(gui: &Rc<Gui>, from: i32, to: i32) {
    change(gui, &Change::MoveConcert(index(from), index(to)));
}

pub fn add_section(gui: &Rc<Gui>, concert: i32, name: &str) {
    change(gui, &Change::AddSection(index(concert), name.to_owned()));
}

pub fn rename_section(gui: &Rc<Gui>, concert: i32, section: i32, name: &str) {
    change(gui, &Change::RenameSection(index(concert), index(section), name.to_owned()));
}

pub fn remove_section(gui: &Rc<Gui>, concert: i32, section: i32) {
    change(gui, &Change::RemoveSection(index(concert), index(section)));
}

pub fn move_section(gui: &Rc<Gui>, concert: i32, from: i32, to: i32) {
    change(gui, &Change::MoveSection(index(concert), index(from), index(to)));
}

pub fn remove_piece(gui: &Rc<Gui>, concert: i32, section: i32, piece: i32) {
    change(gui, &Change::Remove(index(concert), index(section), index(piece)));
}

pub fn move_piece(gui: &Rc<Gui>, concert: i32, section: i32, from: i32, to: i32) {
    change(gui, &Change::Move(index(concert), index(section), index(from), index(to)));
}

pub fn transfer_piece(gui: &Rc<Gui>, concert: i32, section: i32, piece: i32, to: i32) {
    change(gui, &Change::Transfer(index(concert), index(section), index(piece), index(to)));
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
