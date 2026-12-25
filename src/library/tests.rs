//! 書庫操作對假的 Zen 書庫（暫存目錄）跑一次：找書、改值、移除。

use crate::zen::support::{MIN_ZEN, install_zen};
use std::fs;

use super::removing::remove;
use super::values::{Mode, set};
use super::*;
use crate::zen::catalog::{Field, FieldType};

fn volume() -> (tempfile::TempDir, PathBuf) {
    let root = tempfile::tempdir().unwrap();
    let volume = root.path().join("volume");
    fs::create_dir_all(volume.join(".kobo")).unwrap();
    let layout = Layout::of(&volume);
    fs::create_dir_all(layout.books.join("小說")).unwrap();
    fs::write(layout.books.join("小說/第2冊.epub"), "二").unwrap();
    fs::write(layout.books.join("小說/第10冊.epub"), "十").unwrap();
    fs::write(layout.books.join("講義.pdf"), "講義").unwrap();
    install_zen(&volume, MIN_ZEN);
    (root, volume)
}

#[test]
fn lists_finds_edits_and_removes() {
    let (root, volume) = volume();
    let local = Local::under(&root.path().join("mac"));
    let session = Session::open(&volume).unwrap();
    let titles: Vec<String> = session.books().into_iter().map(|book| book.title).collect();
    assert_eq!(titles, ["第2冊", "第10冊", "講義"], "沒有書目時用檔名、自然排序");
    assert!(session.find("冊").is_err_and(|problem| problem.message().contains("符合 2 本")));
    let book = session.find("講義").unwrap();
    assert!(!book.cataloged);

    let mut catalog = session.catalog.clone();
    let field = Field { name: "書名".to_owned(), kind: FieldType::Text, show: Show::Title, filter: true };
    fields::add(&mut catalog, field).unwrap();
    let index = Session::entry_index(&mut catalog, &book);
    set(&mut catalog, index, "書名", Mode::Replace, &["期中講義".to_owned()]).unwrap();
    session.save(&catalog, &local).unwrap();

    let saved = Session::open(&volume).unwrap();
    assert!(saved.find("期中").unwrap().cataloged);
    // Kobo 上被改名：依識別碼對回來
    fs::rename(saved.layout.book("講義.pdf"), saved.layout.book("改名.pdf")).unwrap();
    let renamed = Session::open(&volume).unwrap();
    let moved = renamed.find("期中").unwrap();
    assert_eq!(moved.file, "改名.pdf");

    let removed = root.path().join("removed");
    let second = renamed.find("小說/第2冊.epub").unwrap();
    let failed = remove(&renamed, &[moved, second], &local, &removed).unwrap();
    assert_eq!(failed, Vec::<String>::new());
    assert_eq!(fs::read_to_string(removed.join("改名.pdf")).unwrap(), "講義");
    assert!(removed.join("小說/第2冊.epub").exists());
    let after = Session::open(&volume).unwrap();
    assert_eq!(after.books().len(), 1);
    assert_eq!(after.catalog.books, []);
    assert!(after.layout.books.join("小說").exists(), "還有書的資料夾留著");
}
