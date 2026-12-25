//! 演出清單頁：改的是記在視窗裡的草稿，按「儲存…」才經 `actions::setlist`（跟命令列同一個函式）寫回。

use std::rc::Rc;
use std::sync::Arc;

use super::library::concerts;
use super::{model, strings};
use crate::actions::setlist::{load, save as save_setlist, title};
use crate::gui::shell::Gui;
use crate::gui::ui::SetlistRow;
use crate::library::setlist::{Change, Row, apply, drag_row, rows, shown_slot};
use crate::problem::Problem;
use crate::zen::setlist::{Concert, Loaded, Setlist};

/// 草稿與它是從哪個內容改起的
#[derive(Debug, Default)]
pub struct Draft {
    /// 改到一半的清單；`seen` 是讀到時的雜湊
    pub loaded: Option<Loaded>,
    /// 讀到的原樣，用來判斷有沒有改過
    original: Setlist,
    /// 右欄的名稱欄位該重填了
    revision: i32,
    /// 右欄是第幾個場次
    pub selected: usize,
}

impl Draft {
    /// 改過、還沒儲存
    pub fn dirty(&self) -> bool {
        self.loaded.as_ref().is_some_and(|loaded| loaded.setlist != self.original)
    }

    fn take(&mut self, loaded: Option<Loaded>) {
        self.original = loaded.as_ref().map_or_default(|loaded| loaded.setlist.clone());
        self.loaded = loaded;
    }
}

/// 重新讀取後：還沒儲存的草稿一律留著（按「還原」才放棄），Kobo 上的清單變了或讀不到時顯示原因
pub fn refresh(gui: &Rc<Gui>) {
    let globals = gui.globals();
    let mut state = gui.state.borrow_mut();
    let opened = match &state.session {
        Some(session) => load(session),
        None => Err(Problem::Fatal(state.problem.clone().unwrap_or_default())),
    };
    let draft = &mut state.setlist;
    let problem = match opened {
        Ok(loaded) if draft.dirty() => {
            let changed = draft.loaded.as_ref().is_some_and(|old| old.seen != loaded.seen);
            let note = "Kobo 上的演出清單已經改過，這裡的修改存不回去；按「還原」放棄後重新編輯。";
            if changed { note.to_owned() } else { String::new() }
        }
        Ok(loaded) => {
            draft.take(Some(loaded));
            String::new()
        }
        Err(problem) if draft.dirty() => format!("還沒儲存的修改先留著。{}", problem.message()),
        Err(problem) => {
            draft.take(None);
            problem.message().to_owned()
        }
    };
    globals.set_setlist_problem(problem.into());
    drop(state);
    show(gui);
    concerts::load(gui);
}

/// 把草稿寫到畫面
fn show(gui: &Rc<Gui>) {
    let globals = gui.globals();
    let mut state = gui.state.borrow_mut();
    let count = state.setlist.loaded.as_ref().map_or(0, |loaded| loaded.setlist.concerts.len());
    state.setlist.selected = state.setlist.selected.min(count.saturating_sub(1));
    state.setlist.revision = state.setlist.revision.wrapping_add(1);
    let draft = &state.setlist;
    let (Some(session), Some(loaded)) = (state.session.as_ref(), draft.loaded.as_ref()) else {
        globals.set_setlist_concerts(strings(Vec::new()));
        globals.set_setlist_rows(model(Vec::new()));
        globals.set_setlist_dirty(false);
        return;
    };
    let concerts = &loaded.setlist.concerts;
    globals.set_setlist_concerts(strings(concerts.iter().map(|concert| concert.name.clone())));
    globals.set_setlist_selected(i32::try_from(draft.selected).unwrap_or_default());
    let chosen = concerts.get(draft.selected);
    let sections = chosen.map_or(0, |concert| concert.sections.len());
    globals.set_setlist_section_count(i32::try_from(sections).unwrap_or(i32::MAX));
    globals.set_setlist_name(chosen.map_or_default(|concert| concert.name.as_str().into()));
    let shown: Vec<SetlistRow> = chosen.map_or_else(Vec::new, |concert| {
        let mut number = 0;
        let row = |found: Row| match found {
            Row::Header(part) => {
                number = 0;
                let name = concert.sections.get(part).map_or("", |section| section.name.as_str());
                let empty = concert.sections.get(part).is_none_or(|section| section.books.is_empty());
                let note = if empty { "（空的，把曲子拖進來）" } else { "" };
                SetlistRow {
                    header: true,
                    section: i32::try_from(part).unwrap_or_default(),
                    title: name.into(),
                    hint: format!("第 {} 節{note}", part + 1).into(),
                }
            }
            Row::Piece(part, index) => {
                number += 1;
                let piece = concert.sections.get(part).and_then(|section| section.books.get(index));
                let name = piece.map_or_else(String::new, |piece| title(session, piece));
                SetlistRow { header: false, section: 0, title: format!("{number}. {name}").into(), hint: "".into() }
            }
        };
        rows(concert).into_iter().map(row).collect()
    });
    globals.set_setlist_headed(shown.iter().any(|row| row.header));
    globals.set_setlist_rows(model(shown));
    globals.set_setlist_dirty(draft.dirty());
    // 最後才設：欄位收到時，名稱與各列都是新的
    globals.set_setlist_revision(draft.revision);
}

/// 改草稿；背景正在寫 Kobo 時不收。成功回傳 true
fn change(gui: &Rc<Gui>, change: &Change) -> bool {
    let result = {
        let mut state = gui.state.borrow_mut();
        if state.busy {
            return false;
        }
        let Some(loaded) = state.setlist.loaded.as_mut() else { return false };
        apply(&mut loaded.setlist, change)
    };
    let done = result.is_ok();
    if let Err(reason) = result {
        gui.show_error("演出清單", &reason);
    }
    show(gui);
    done
}

/// 打字改名稱：只改草稿與左欄，不重畫右欄（會失去焦點）。可以暫時是空的，儲存時才檢查
fn retype(gui: &Rc<Gui>, edit: impl FnOnce(&mut Concert)) {
    let mut state = gui.state.borrow_mut();
    if state.busy {
        return;
    }
    let at = state.setlist.selected;
    let Some(loaded) = state.setlist.loaded.as_mut() else { return };
    let Some(concert) = loaded.setlist.concerts.get_mut(at) else { return };
    edit(concert);
    let names = loaded.setlist.concerts.iter().map(|found| found.name.clone());
    let globals = gui.globals();
    globals.set_setlist_concerts(strings(names));
    globals.set_setlist_dirty(state.setlist.dirty());
}

fn index(value: i32) -> usize {
    usize::try_from(value).unwrap_or(usize::MAX)
}

/// 右欄那一場的編號與內容
fn chosen(gui: &Rc<Gui>) -> Option<(usize, Concert)> {
    let state = gui.state.borrow();
    let at = state.setlist.selected;
    let concert = state.setlist.loaded.as_ref()?.setlist.concerts.get(at)?.clone();
    Some((at, concert))
}

fn selected(gui: &Rc<Gui>) -> usize {
    gui.state.borrow().setlist.selected
}

pub fn select(gui: &Rc<Gui>, concert: i32) {
    gui.state.borrow_mut().setlist.selected = index(concert);
    show(gui);
}

/// 新增後選到新的那一場
pub fn add_concert(gui: &Rc<Gui>, name: &str) {
    if !change(gui, &Change::AddConcert(name.to_owned())) {
        return;
    }
    let count = gui.state.borrow().setlist.loaded.as_ref().map_or(0, |loaded| loaded.setlist.concerts.len());
    gui.state.borrow_mut().setlist.selected = count.saturating_sub(1);
    show(gui);
}

pub fn rename_concert(gui: &Rc<Gui>, name: &str) {
    retype(gui, |concert| name.clone_into(&mut concert.name));
}

pub fn remove_concert(gui: &Rc<Gui>) {
    change(gui, &Change::RemoveConcert(selected(gui)));
}

/// 選到的那一場跟著排序走
pub fn move_concert(gui: &Rc<Gui>, from: i32, to: i32) {
    let (from, to) = (index(from), index(to));
    {
        let mut state = gui.state.borrow_mut();
        let at = state.setlist.selected;
        state.setlist.selected = if at == from {
            to
        } else {
            let without = at - usize::from(at > from);
            without + usize::from(without >= to)
        };
    }
    change(gui, &Change::MoveConcert(from, to));
}

pub fn add_section(gui: &Rc<Gui>) {
    change(gui, &Change::AddSection(selected(gui), String::new()));
}

pub fn rename_section(gui: &Rc<Gui>, section: i32, name: &str) {
    retype(gui, |concert| {
        if let Some(found) = concert.sections.get_mut(index(section)) {
            name.clone_into(&mut found.name);
        }
    });
}

pub fn remove_section(gui: &Rc<Gui>, section: i32) {
    change(gui, &Change::RemoveSection(selected(gui), index(section)));
}

pub fn remove_piece(gui: &Rc<Gui>, row: i32) {
    let Some((at, concert)) = chosen(gui) else { return };
    if let Some(Row::Piece(part, piece)) = rows(&concert).get(index(row)).copied() {
        change(gui, &Change::Remove(at, part, piece));
    }
}

pub fn drag(gui: &Rc<Gui>, from: i32, to: i32) {
    let Some((at, concert)) = chosen(gui) else { return };
    if let Some(found) = drag_row(at, &concert, index(from), index(to)) {
        change(gui, &found);
    }
}

/// 鍵盤與輔助工具的上下一格：節標題是整節換一格
pub fn step(gui: &Rc<Gui>, row: i32, delta: i32) {
    let Some((at, concert)) = chosen(gui) else { return };
    let from = index(row);
    let Some(to) = from.checked_add_signed(if delta < 0 { -1 } else { 1 }) else { return };
    match rows(&concert).get(from).copied() {
        Some(Row::Header(part)) => {
            let target = part.checked_add_signed(if delta < 0 { -1 } else { 1 });
            if let Some(target) = target.filter(|target| *target < concert.sections.len()) {
                change(gui, &Change::MoveSection(at, part, target));
            }
        }
        Some(Row::Piece(..)) => {
            if let Some(found) = drag_row(at, &concert, from, to) {
                change(gui, &found);
            }
        }
        None => {}
    }
}

/// 拖曳時輔助線畫在哪個縫
pub fn slot(gui: &Rc<Gui>, from: i32, slot: i32) -> i32 {
    let found = chosen(gui).map(|(_, concert)| shown_slot(&concert, index(from), index(slot)));
    found.and_then(|found| i32::try_from(found).ok()).unwrap_or(slot)
}

pub fn revert(gui: &Rc<Gui>) {
    gui.state.borrow_mut().setlist.take(None);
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
        // 存好了：草稿跟 Kobo 上的一樣，接下來的重新讀取會換成新內容
        Some(Box::new(|saved: &Rc<Gui>| saved.state.borrow_mut().setlist.take(None))),
    );
}
