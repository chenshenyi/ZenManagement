//! 螢幕保護頁：列出 Kobo 上的圖（含縮圖）、加入、移除；改動經 `actions::screensaver`（跟命令列同一個函式）。

use std::rc::Rc;
use std::sync::Arc;

use rfd::FileDialog;
use slint::Image;

use super::model;
use crate::actions::screensaver::{add as add_pictures, pictures, remove as remove_pictures};
use crate::device::report::format_size;
use crate::gui::shell::Gui;
use crate::gui::ui::PictureRow;
use crate::zen::screensaver::EXTENSIONS;

/// 重新列出 Kobo 上的圖；沒有連線時是空的
pub fn refresh(gui: &Rc<Gui>) {
    let rows: Vec<PictureRow> = pictures(&gui.volume())
        .unwrap_or_default()
        .into_iter()
        .map(|picture| PictureRow {
            name: picture.name.as_str().into(),
            detail: format_size(picture.size).into(),
            image: Image::load_from_path(&picture.path).unwrap_or_default(),
        })
        .collect();
    gui.globals().set_screensavers(model(rows));
}

pub fn add(gui: &Rc<Gui>) {
    let Some(files) = FileDialog::new().add_filter("PNG、JPEG", &EXTENSIONS).pick_files() else {
        return;
    };
    let volume = gui.volume();
    gui.propose("加入螢幕保護圖", "加入", false, Arc::new(move |apply| add_pictures(&volume, &files, apply)));
}

pub fn remove(gui: &Rc<Gui>, name: &str) {
    let volume = gui.volume();
    let names = vec![name.to_owned()];
    gui.propose("移除螢幕保護圖", "移除", true, Arc::new(move |apply| remove_pictures(&volume, &names, apply)));
}
