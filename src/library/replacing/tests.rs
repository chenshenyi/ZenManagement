//! 換書檔時進度與筆跡的覆蓋、刪除與還原。

use std::fs;
use std::path::{Path, PathBuf};

use super::*;
use crate::zen::support::{MIN_ZEN, install_zen};

struct Kobo {
    _root: tempfile::TempDir,
    volume: PathBuf,
    local: Local,
}

/// 書庫裡有甲、乙兩本，書目已經寫好
fn kobo() -> Kobo {
    let root = tempfile::tempdir().unwrap();
    let volume = root.path().join("volume");
    fs::create_dir_all(volume.join(".kobo")).unwrap();
    install_zen(&volume, MIN_ZEN);
    let local = Local::under(&root.path().join("mac"));
    let layout = Session::open(&volume).unwrap().layout;
    fs::create_dir_all(&layout.books).unwrap();
    fs::write(layout.book("甲.pdf"), "甲的原檔").unwrap();
    fs::write(layout.book("乙.pdf"), "乙的內容").unwrap();
    let session = Session::open(&volume).unwrap();
    session.save(&session.catalog, &local).unwrap();
    Kobo { _root: root, volume, local }
}

fn put_file(path: &Path, content: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

fn text(path: &Path) -> Option<String> {
    fs::read_to_string(path).ok()
}

fn replacement(session: &Session, bytes: &str) -> Replacement {
    let book = session.find("甲.pdf").unwrap();
    Replacement { book, bytes: bytes.as_bytes().to_vec(), progress: None, ink: None }
}

#[test]
fn stale_progress_and_ink_are_replaced_after_a_backup() {
    let kobo = kobo();
    let session = Session::open(&kobo.volume).unwrap();
    let change = replacement(&session, "修過的甲");
    let (old, new) = (change.book.id.clone(), identity::of_bytes(&change.bytes));
    let layout = &session.layout;
    put_file(&layout.progress(&old), "目前的進度");
    put_file(&layout.progress(&new), "上次留下的進度");
    // 目前這本沒有筆跡：上次留下的要拿掉
    put_file(&layout.ink(&new), "上次留下的筆跡");

    let directory = replace(&session, &[change], &kobo.local).unwrap();

    assert_eq!(text(&layout.progress(&new)).as_deref(), Some("目前的進度"));
    assert_eq!(text(&layout.ink(&new)), None);
    let name = |path: PathBuf| path.file_name().unwrap().to_owned();
    let saved = |kind: &str, path: PathBuf| text(&directory.join(kind).join(name(path)));
    assert_eq!(saved("progress", layout.progress(&new)).as_deref(), Some("上次留下的進度"));
    assert_eq!(saved("ink", layout.ink(&new)).as_deref(), Some("上次留下的筆跡"));
}

#[test]
fn a_failed_catalog_write_puts_book_progress_and_ink_back() {
    let kobo = kobo();
    let session = Session::open(&kobo.volume).unwrap();
    let change = replacement(&session, "修過的甲");
    let (old, new) = (change.book.id.clone(), identity::of_bytes(&change.bytes));
    let layout = &session.layout;
    put_file(&layout.progress(&old), "目前的進度");
    put_file(&layout.progress(&new), "上次留下的進度");
    put_file(&layout.ink(&new), "上次留下的筆跡");
    // 讀取之後書目被改過：寫回會被拒絕
    let catalog = layout.catalog();
    let mut changed = fs::read_to_string(&catalog).unwrap();
    changed.push('\n');
    fs::write(&catalog, changed).unwrap();

    assert!(replace(&session, &[change], &kobo.local).is_err());

    assert_eq!(text(&layout.book("甲.pdf")).as_deref(), Some("甲的原檔"));
    assert_eq!(text(&layout.progress(&new)).as_deref(), Some("上次留下的進度"));
    assert_eq!(text(&layout.ink(&new)).as_deref(), Some("上次留下的筆跡"));
}

#[test]
fn progress_of_another_book_with_the_new_content_is_left_alone() {
    let kobo = kobo();
    let session = Session::open(&kobo.volume).unwrap();
    let change = replacement(&session, "乙的內容");
    let (old, new) = (change.book.id.clone(), identity::of_bytes(&change.bytes));
    put_file(&session.layout.progress(&old), "甲的進度");
    put_file(&session.layout.progress(&new), "乙的進度");

    replace(&session, &[change], &kobo.local).unwrap();

    assert_eq!(text(&session.layout.progress(&new)).as_deref(), Some("乙的進度"));
}
