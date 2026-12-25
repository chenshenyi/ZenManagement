//! Slint 視窗，跟命令列共用同一套邏輯（`actions`：預覽 → 確認 → 執行）。
//!
//! 畫面在 ui/*.slint；`shell` 是狀態、對話框與背景工作，`pages` 是各頁的事件，只做輸入、確認與呼叫跟命令列相同的函式。
//! 寫入在背景執行緒跑，完成後經 `background-finished` 回到 UI 執行緒。

mod pages;
mod shell;
mod ui;

use std::env;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use slint::{CloseRequestResponse, ComponentHandle as _, SharedString, Timer, TimerMode};

use crate::device::layout::DEFAULT_VOLUME;
use crate::problem::{Outcome, Problem};
use pages::{batch, fields, import, kobo, library, screensaver, setlist, settings};
use shell::Gui;
use ui::{AppState, AppWindow, DialogKind};

/// 測試時換掉 Kobo 的位置（例如合成的假 Kobo）
const VOLUME_VARIABLE: &str = "ZEN_VOLUME";
/// 多久看一次 Kobo 有沒有接上或拔掉
const POLL_INTERVAL: Duration = Duration::from_secs(2);

/// 把 Slint 的 callback 接到 Rust（`on!(gui, globals, on_x, |gui, 參數: 型別| 動作)`）
macro_rules! on {
    ($gui:expr, $globals:expr, $method:ident, |$name:ident $(, $argument:ident : $type:ty)*| $body:expr) => {{
        let $name = Rc::clone($gui);
        $globals.$method(move |$($argument: $type),*| $body);
    }};
}

fn connect_library(gui: &Rc<Gui>, globals: &AppState<'_>) {
    on!(gui, globals, on_search_edited, |gui, text: SharedString| library::search(&gui, &text));
    on!(gui, globals, on_sort_chosen, |gui, index: i32| library::arrange::choose_sort(&gui, index));
    on!(gui, globals, on_sort_reversed, |gui| library::arrange::reverse(&gui));
    on!(gui, globals, on_filter_toggled, |gui, field: SharedString, value: SharedString| {
        library::arrange::toggle_value(&gui, &field, &value);
    });
    on!(gui, globals, on_filter_field_cleared, |gui, field: SharedString| library::arrange::clear_field(&gui, &field));
    on!(gui, globals, on_filter_cleared, |gui| library::arrange::clear(&gui));
    on!(gui, globals, on_filter_group_toggled, |gui, field: SharedString| {
        library::arrange::toggle_group(&gui, &field);
    });
    on!(gui, globals, on_pick_book, |gui, id: SharedString| library::pick(&gui, &id));
    on!(gui, globals, on_toggle_book, |gui, id: SharedString| library::toggle(&gui, &id));
    on!(gui, globals, on_check_all, |gui, check: bool| library::check_all(&gui, check));
    on!(gui, globals, on_save_book, |gui| library::save(&gui));
    on!(gui, globals, on_value_chip, |gui, field: SharedString, value: SharedString, remove: bool, batch: bool| {
        library::chips::pick(&gui, &field, &value, remove, batch);
    });
    on!(gui, globals, on_revert_book, |gui| library::load_values(&gui));
    on!(gui, globals, on_remove_books, |gui| library::remove(&gui));
    on!(gui, globals, on_repair_books, |gui| library::repair(&gui));
    on!(gui, globals, on_rebuild_books, |gui| library::rebuild(&gui));
    on!(gui, globals, on_marks_shown, |gui| library::marks::load(&gui));
    on!(gui, globals, on_marks_delete, |gui| library::marks::delete(&gui));
    on!(gui, globals, on_mark_rename, |gui, key: SharedString, name: SharedString| {
        library::marks::rename(&gui, &key, &name);
    });
    on!(gui, globals, on_batch_save, |gui| batch::save(&gui));
    on!(gui, globals, on_batch_revert, |gui| batch::load(&gui, false));
}

fn connect_fields(gui: &Rc<Gui>, globals: &AppState<'_>) {
    on!(gui, globals, on_field_add, |gui, name: SharedString, kind: i32, show: i32, filter: bool| {
        fields::add(&gui, &name, kind, show, filter);
    });
    on!(gui, globals, on_field_rename, |gui, from: SharedString, to: SharedString| fields::rename(&gui, &from, &to));
    on!(gui, globals, on_field_delete, |gui, name: SharedString| fields::delete(&gui, &name));
    on!(gui, globals, on_field_kind, |gui, name: SharedString, kind: i32| fields::set_kind(&gui, &name, kind));
    on!(gui, globals, on_field_filter, |gui, name: SharedString, filter: bool| fields::set_filter(&gui, &name, filter));
    on!(gui, globals, on_field_show, |gui, name: SharedString, show: i32| fields::set_show(&gui, &name, show));
    on!(gui, globals, on_field_reorder, |gui, name: SharedString, to: i32| fields::reorder(&gui, &name, to));
}

fn connect_others(gui: &Rc<Gui>, globals: &AppState<'_>) {
    on!(gui, globals, on_import_add_files, |gui| import::add_files(&gui));
    on!(gui, globals, on_import_remove_file, |gui, index: i32| import::remove_file(&gui, index));
    on!(gui, globals, on_import_clear, |gui| import::clear(&gui));
    on!(gui, globals, on_import_run, |gui| import::run(&gui));
    on!(gui, globals, on_screensaver_add, |gui| screensaver::add(&gui));
    on!(gui, globals, on_screensaver_remove, |gui, name: SharedString| screensaver::remove(&gui, &name));
    on!(gui, globals, on_settings_save, |gui| settings::save(&gui));
    on!(gui, globals, on_settings_revert, |gui| settings::load(&gui));
    on!(gui, globals, on_setting_reset, |gui, key: SharedString| settings::reset(&gui, &key));
    on!(gui, globals, on_setting_remove, |gui, key: SharedString| settings::remove(&gui, &key));
    on!(gui, globals, on_setting_step, |gui, index: i32, delta: i32| settings::step(&gui, index, delta));
    on!(gui, globals, on_tab_reorder, |gui, from: i32, to: i32| settings::reorder_tab(&gui, from, to));
    on!(gui, globals, on_tabs_save, |gui| settings::save_tabs(&gui));
    on!(gui, globals, on_tabs_reset, |gui| settings::reset_order(&gui));
    on!(gui, globals, on_install_zen, |gui| kobo::install(&gui));
    on!(gui, globals, on_install_nickel_menu, |gui| kobo::install_nickel_menu(&gui));
    on!(gui, globals, on_migrate, |gui| kobo::migrate(&gui));
    on!(gui, globals, on_clean, |gui| kobo::clean(&gui));
    on!(gui, globals, on_open_backups, |gui| kobo::open_backups(&gui));
    on!(gui, globals, on_check_update, |gui| kobo::check_update(&gui));
}

fn connect_setlist(gui: &Rc<Gui>, globals: &AppState<'_>) {
    on!(gui, globals, on_setlist_select, |gui, concert: i32| setlist::select(&gui, concert));
    on!(gui, globals, on_setlist_add_concert, |gui, name: SharedString| setlist::add_concert(&gui, &name));
    on!(gui, globals, on_setlist_rename_concert, |gui, name: SharedString| setlist::rename_concert(&gui, &name));
    on!(gui, globals, on_setlist_remove_concert, |gui| setlist::remove_concert(&gui));
    on!(gui, globals, on_setlist_move_concert, |gui, from: i32, to: i32| setlist::move_concert(&gui, from, to));
    on!(gui, globals, on_setlist_add_section, |gui| setlist::add_section(&gui));
    on!(gui, globals, on_setlist_rename_section, |gui, section: i32, name: SharedString| {
        setlist::rename_section(&gui, section, &name);
    });
    on!(gui, globals, on_setlist_remove_section, |gui, section: i32| setlist::remove_section(&gui, section));
    on!(gui, globals, on_setlist_remove_piece, |gui, row: i32| setlist::remove_piece(&gui, row));
    on!(gui, globals, on_setlist_drag_row, |gui, from: i32, to: i32| setlist::drag(&gui, from, to));
    on!(gui, globals, on_setlist_step_row, |gui, row: i32, delta: i32| setlist::step(&gui, row, delta));
    let weak = Rc::downgrade(gui);
    globals.on_setlist_shown_slot(move |from, slot| {
        weak.upgrade().map_or(slot, |window| setlist::slot(&window, from, slot))
    });
    on!(gui, globals, on_concert_toggle, |gui, concert: i32, section: i32| {
        library::concerts::toggle(&gui, concert, section);
    });
    on!(gui, globals, on_setlist_revert, |gui| setlist::revert(&gui));
    on!(gui, globals, on_setlist_save, |gui| setlist::save(&gui));
}

fn connect(gui: &Rc<Gui>, globals: &AppState<'_>) {
    on!(gui, globals, on_go_to_page, |gui, page: i32| gui.globals().set_page(page));
    on!(gui, globals, on_reload, |gui| gui.reload());
    on!(gui, globals, on_eject, |gui| kobo::eject(&gui));
    on!(gui, globals, on_dialog_accept, |gui| gui.accept());
    on!(gui, globals, on_dialog_dismiss, |gui| gui.dismiss());
    on!(gui, globals, on_background_finished, |gui| gui.background_finished());
    connect_library(gui, globals);
    connect_fields(gui, globals);
    connect_others(gui, globals);
    connect_setlist(gui, globals);
}

/// Kobo 接上或拔掉時重新讀取（執行中不動）
fn watch(gui: &Rc<Gui>) -> Timer {
    let timer = Timer::default();
    let gui = Rc::clone(gui);
    timer.start(TimerMode::Repeated, POLL_INTERVAL, move || {
        let connected = gui.volume().join(".kobo").is_dir();
        let busy = gui.state.borrow().busy || gui.globals().get_dialog() == DialogKind::Busy;
        if !busy && connected != gui.globals().get_connected() {
            gui.reload();
        }
    });
    timer
}

pub fn run() -> Outcome {
    let app = AppWindow::new().map_err(|error| Problem::Fatal(format!("無法開啟視窗：{error}")))?;
    let volume = env::var_os(VOLUME_VARIABLE).map_or_else(|| PathBuf::from(DEFAULT_VOLUME), PathBuf::from);
    let gui = Gui::new(app, volume);
    connect(&gui, &gui.globals());
    gui.reload();
    let _watching = watch(&gui);
    // 寫入中途關掉視窗會中斷寫入：等做完再關
    let closing = Rc::downgrade(&gui);
    gui.app.window().on_close_requested(move || {
        let busy = closing.upgrade().is_some_and(|window| window.state.borrow().busy);
        if busy { CloseRequestResponse::KeepWindowShown } else { CloseRequestResponse::HideWindow }
    });
    gui.app.run().map_err(|error| Problem::Fatal(format!("視窗發生錯誤：{error}")))
}
