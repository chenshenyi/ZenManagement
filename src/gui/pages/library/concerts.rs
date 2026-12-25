//! 書庫側欄的「演出清單」分頁：選到的書在哪些場次的哪一節，點了直接加入或移出（經 `actions::setlist`）。

use std::rc::Rc;

use super::super::model;
use crate::actions::setlist::{edit_opened, open};
use crate::gui::shell::Gui;
use crate::gui::ui::{BookConcert, BookSection};
use crate::library::setlist::Change;
use crate::zen::setlist::{Piece, Setlist};

fn rows(setlist: &Setlist, id: &str) -> Vec<BookConcert> {
    let concerts = setlist.concerts.iter().map(|concert| {
        let split = concert.sections.len() > 1;
        let sections = concert.sections.iter().enumerate().map(|(part, section)| {
            let label = match section.name.as_str() {
                "" if split => format!("第 {} 節", part + 1),
                name => name.to_owned(),
            };
            let member = section.books.iter().any(|piece| piece.id == id);
            BookSection { label: label.into(), member }
        });
        BookConcert { name: concert.name.as_str().into(), sections: model(sections.collect()) }
    });
    concerts.collect()
}

/// 選到的書或清單換了之後；只用已經讀好的清單，不再讀 Kobo
pub fn load(gui: &Rc<Gui>) {
    let state = gui.state.borrow();
    let concerts = match (&state.setlist.loaded, &state.selected) {
        (Some(loaded), Some(id)) => rows(&loaded.setlist, id),
        _ => Vec::new(),
    };
    gui.globals().set_book_concerts(model(concerts));
}

/// 這本書在這一節就移出，不在就加到最後面；直接存檔
pub fn toggle(gui: &Rc<Gui>, concert: i32, section: i32) {
    const TITLE: &str = "沒有存檔";
    let state = gui.state.borrow();
    // 上一次按的還在寫：再按一次會照舊內容再加一次
    if state.busy {
        return;
    }
    if state.setlist.dirty() {
        drop(state);
        gui.show_error(TITLE, "「演出清單」頁有還沒儲存的修改，請先到那一頁儲存或還原。");
        return;
    }
    let Some(id) = state.selected.clone() else { return };
    let file = state.session.as_ref().and_then(|session| session.files.iter().find(|(_, found)| *found == id));
    let Some((file, _)) = file.cloned() else { return };
    let volume = state.volume.clone();
    drop(state);
    let (Ok(concert), Ok(section)) = (usize::try_from(concert), usize::try_from(section)) else { return };
    gui.spawn(
        move || {
            let (session, loaded) = open(&volume)?;
            let found = loaded.setlist.concerts.get(concert).and_then(|found| found.sections.get(section));
            let change = if found.is_some_and(|found| found.books.iter().any(|piece| piece.id == id)) {
                Change::RemoveBook(concert, section, id)
            } else {
                Change::Add(concert, section, vec![Piece { id, file }])
            };
            edit_opened(&session, &loaded, &change, true)
        },
        |gui, result| {
            if let Err(problem) = result {
                gui.show_error(TITLE, problem.message());
            }
            gui.reload();
        },
    );
}
