//! 對假 Kobo（tests/kobo-fixture 的資料庫加上合成的書檔）跑整個搬移。

use crate::zen::support::{MIN_ZEN, install_zen};
use std::fs;
use std::path::Path;

use rusqlite::Connection;

use super::*;
use crate::device::sqlite::{query_rows, read_copy, text_at};
use crate::zen::catalog::{Entry, Value};

const SCHEMA: &str = include_str!("../../tests/kobo-fixture/schema.sql");
const DATA: &str = include_str!("../../tests/kobo-fixture/data.sql");
/// 資料庫裡有、磁碟上也建立的書檔（Books/系列/Zebra.epub 故意不建）
const FILES: [&str; 10] = [
    "Books/小說/星河旅人.kepub.epub",
    "Books/小說/霧港來信.epub",
    "Books/散文/山居筆記.pdf",
    "Books/測試手冊.pdf",
    ".kobo/google_drive/雲端講義.pdf",
    "Books/小說/同名之書.epub",
    "Books/散文/同名之書.epub",
    "Books/系列/第10冊.epub",
    "Books/系列/第2冊.epub",
    "Books/系列/apple.epub",
];

fn kobo(volume: &Path) {
    install_zen(volume, MIN_ZEN);
    let database = volume.join(".kobo/KoboReader.sqlite");
    fs::create_dir_all(database.parent().unwrap()).unwrap();
    let connection = Connection::open(&database).unwrap();
    connection.execute_batch(SCHEMA).unwrap();
    connection.execute_batch(DATA).unwrap();
    connection.close().unwrap();
    for relative in FILES {
        let path = volume.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, format!("合成的書檔：{relative}")).unwrap();
    }
}

fn texts(entry: &Entry, field: &str) -> Vec<String> {
    entry.values.get(field).map_or_else(Vec::new, |values| values.iter().map(Value::to_string).collect())
}

#[test]
fn moves_books_fields_and_shelves_then_reruns_cleanly() {
    let root = tempfile::tempdir().unwrap();
    let volume = root.path().join("volume");
    kobo(&volume);
    let local = Local::under(&root.path().join("mac"));

    let (plan, seen) = preview(&volume).unwrap();
    assert_eq!(plan.copies.len(), 10);
    assert_eq!(plan.new_fields, ["書名", "作者", "書櫃", "系列", "集數"], "有書有系列才加系列與集數");
    assert_eq!(plan.shelves, ["小說", "旅行", "系列"]);
    assert_eq!(plan.skipped, [("Books/系列/Zebra.epub".to_owned(), "Kobo 上找不到這個檔".to_owned())]);
    let done = apply(&volume, &plan, seen.as_deref(), &local, true).unwrap();
    assert_eq!(done.copied, 10);
    assert_eq!(done.catalog_backup, None, "原本沒有書目");
    let (shelves, memberships, _) = done.shelves.unwrap();
    assert_eq!((shelves, memberships), (3, 9));

    let layout = Layout::of(&volume);
    let catalog = Catalog::load(&layout).unwrap().catalog;
    let entry = |file: &str| catalog.books.iter().find(|entry| entry.file == file).unwrap();
    let star = entry("星河旅人.kepub.epub");
    assert_eq!(texts(star, "書名"), ["星河旅人"]);
    assert_eq!(texts(star, "作者"), ["林小雨"]);
    assert_eq!(texts(star, "書櫃"), ["小說"]);
    assert_eq!(texts(entry("雲端講義.pdf"), "書櫃"), ["旅行"], "Google Drive 的書放最上層");
    assert_eq!(texts(entry("山居筆記.pdf"), "書櫃"), Vec::<String>::new(), "已刪的書櫃不搬");
    assert_eq!(texts(entry("測試手冊.pdf"), "書名"), ["Manual Draft"]);
    assert_eq!(texts(entry("測試手冊.pdf"), "作者"), ["Draft Author"]);
    let tenth = entry("第10冊.epub");
    assert_eq!(
        (texts(tenth, "系列"), tenth.values.get("集數").cloned()),
        (vec!["星際".to_owned()], Some(vec![Value::Number(10.0)]))
    );
    assert!(!entry("apple.epub").values.contains_key("集數"), "沒有系列的書不寫集數");
    assert_ne!(entry("同名之書.epub").id, entry("同名之書 (2).epub").id, "同名的放在同一層，加 (2)");
    for relative in FILES {
        assert!(volume.join(relative).exists(), "原檔不動：{relative}");
    }
    assert_eq!(fs::read_to_string(layout.book("霧港來信.epub")).unwrap(), "合成的書檔：Books/小說/霧港來信.epub");

    let database = volume.join(".kobo/KoboReader.sqlite");
    let live = read_copy(&database, |connection| {
        query_rows(
            connection,
            "select Name from Shelf where _IsDeleted = 'false' union all \
             select ShelfName from ShelfContent where _IsDeleted = 'false'",
            |row| text_at(row, 0),
        )
    })
    .unwrap();
    assert!(live.is_empty(), "書櫃與書櫃內容都標記刪除：{live:?}");

    let (again, seen_again) = preview(&volume).unwrap();
    assert!(!again.has_books());
    assert_eq!(again.shelves, Vec::<String>::new());
    assert_eq!(again.skipped.iter().filter(|(_, reason)| reason == "已經在 Zen 書庫").count(), 10);
    let second = apply(&volume, &again, seen_again.as_deref(), &local, true).unwrap();
    assert_eq!(second, Done::default(), "重跑什麼都不做");
}

#[test]
fn manually_copied_books_are_adopted_not_copied_again() {
    let root = tempfile::tempdir().unwrap();
    let volume = root.path().join("volume");
    kobo(&volume);
    let layout = Layout::of(&volume);
    fs::create_dir_all(&layout.books).unwrap();
    fs::copy(volume.join("Books/測試手冊.pdf"), layout.books.join("手冊.pdf")).unwrap();
    let (plan, _) = preview(&volume).unwrap();
    assert_eq!(plan.adopted, ["手冊.pdf"]);
    assert_eq!(plan.copies.len(), 9);
    assert!(plan.catalog.books.iter().any(|entry| entry.file == "手冊.pdf"));
}

#[test]
fn keeps_shelves_when_asked() {
    let root = tempfile::tempdir().unwrap();
    let volume = root.path().join("volume");
    kobo(&volume);
    let local = Local::under(&root.path().join("mac"));
    let (plan, seen) = preview(&volume).unwrap();
    let done = apply(&volume, &plan, seen.as_deref(), &local, false).unwrap();
    assert_eq!(done.shelves, None);
    assert!(!local.backups.join("db").exists(), "沒動 Kobo 的資料庫");
}
