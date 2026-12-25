//! 匯入 EPUB、PDF、txt 到假的 Zen 書庫。

use crate::zen::support::{MIN_ZEN, install_zen};
use std::{fs, slice};

use super::*;
use crate::zen::catalog::{Field, FieldType, Show, Value};

#[test]
fn imports_with_values_and_skips_known_books() {
    let root = tempfile::tempdir().unwrap();
    let volume = root.path().join("volume");
    fs::create_dir_all(volume.join(".kobo")).unwrap();
    install_zen(&volume, MIN_ZEN);
    let local = Local::under(&root.path().join("mac"));
    let session = Session::open(&volume).unwrap();
    let mut catalog = session.catalog.clone();
    catalog.fields.push(Field { name: "書櫃".to_owned(), kind: FieldType::Tag, show: Show::None, filter: true });
    session.save(&catalog, &local).unwrap();

    let inbox = root.path().join("inbox");
    fs::create_dir_all(&inbox).unwrap();
    fs::write(inbox.join("甲.epub"), "甲").unwrap();
    fs::write(inbox.join("乙.PDF"), "乙").unwrap();
    let sources = vec![inbox.join("甲.epub"), inbox.join("乙.PDF")];
    let options = Options {
        encoding: TextEncoding::Auto,
        traditional: true,
        optimize_pdf: false,
        repair_pdf: false,
        values: vec![("書櫃".to_owned(), "小說".to_owned())],
    };
    let reopened = Session::open(&volume).unwrap();
    let items = plan(&reopened, &sources, &options).unwrap();
    assert_eq!(items.iter().map(|item| item.target.as_str()).collect::<Vec<_>>(), ["甲.epub", "乙.PDF"]);
    assert_eq!(apply(&reopened, &items, &options, &local).unwrap(), Vec::<String>::new());

    let after = Session::open(&volume).unwrap();
    let book = after.find("甲").unwrap();
    assert_eq!(book.values["書櫃"], [Value::Text("小說".to_owned())]);
    assert_eq!(fs::read_to_string(after.layout.book("乙.PDF")).unwrap(), "乙");

    // 同一本再匯入：放的位置會加 (2)，但內容一樣，略過
    let again = plan(&after, &sources[..1], &options).unwrap();
    assert_eq!(again[0].target, "甲 (2).epub");
    assert_eq!(apply(&after, &again, &options, &local).unwrap().len(), 1);

    let unknown = Options { values: vec![("沒有".to_owned(), "x".to_owned())], ..options };
    assert!(plan(&after, &sources, &unknown).is_err(), "沒有的欄位在預覽就擋下");
    assert!(plan(&after, &[inbox.join("丙.cbz")], &options).is_err());
}

#[test]
fn imports_simplified_txt_as_traditional_epub() {
    let root = tempfile::tempdir().unwrap();
    let volume = root.path().join("volume");
    fs::create_dir_all(volume.join(".kobo")).unwrap();
    install_zen(&volume, MIN_ZEN);
    let local = Local::under(&root.path().join("mac"));
    let inbox = root.path().join("inbox");
    fs::create_dir_all(&inbox).unwrap();
    let (gb18030, _, _) = encoding_rs::GB18030.encode("第一章 开始\n这是我们的软件，他说时间不多了。\n");
    fs::write(inbox.join("软件.txt"), gb18030).unwrap();
    let options = Options {
        encoding: TextEncoding::Auto,
        traditional: true,
        optimize_pdf: false,
        repair_pdf: false,
        values: Vec::new(),
    };

    let session = Session::open(&volume).unwrap();
    let items = plan(&session, &[inbox.join("软件.txt")], &options).unwrap();
    assert_eq!(items[0].target, "軟體.epub", "檔名也轉成繁體");
    apply(&session, &items, &options, &local).unwrap();

    let epub = fs::read(Session::open(&volume).unwrap().layout.book("軟體.epub")).unwrap();
    let contains = |text: &str| epub.windows(text.len()).any(|window| window == text.as_bytes());
    assert!(contains("這是我們的軟體"), "內文轉成台灣用字");
    assert!(!contains("这是"), "不留簡體");
}

#[test]
fn a_book_whose_file_is_gone_can_be_imported_again() {
    let root = tempfile::tempdir().unwrap();
    let volume = root.path().join("volume");
    fs::create_dir_all(volume.join(".kobo")).unwrap();
    install_zen(&volume, MIN_ZEN);
    let local = Local::under(&root.path().join("mac"));
    let session = Session::open(&volume).unwrap();
    let mut catalog = session.catalog.clone();
    catalog.fields.push(Field { name: "書櫃".to_owned(), kind: FieldType::Tag, show: Show::None, filter: true });
    catalog.fields.push(Field { name: "作者".to_owned(), kind: FieldType::Text, show: Show::Detail, filter: false });
    session.save(&catalog, &local).unwrap();
    let source = root.path().join("甲.epub");
    fs::write(&source, "甲").unwrap();
    let value = |field: &str, text: &str| (field.to_owned(), text.to_owned());
    let mut options = Options {
        encoding: TextEncoding::Auto,
        traditional: false,
        optimize_pdf: false,
        repair_pdf: false,
        values: vec![value("書櫃", "小說"), value("作者", "舊作者")],
    };
    let import = |chosen: &Options| {
        let opened = Session::open(&volume).unwrap();
        let items = plan(&opened, slice::from_ref(&source), chosen).unwrap();
        apply(&opened, &items, chosen, &local).unwrap()
    };
    assert_eq!(import(&options), Vec::<String>::new());
    fs::remove_file(Session::open(&volume).unwrap().layout.book("甲.epub")).unwrap();

    options.values = vec![value("作者", "新作者")];
    assert_eq!(import(&options), Vec::<String>::new(), "書檔不見了就能匯回來");

    let after = Session::open(&volume).unwrap();
    assert_eq!(after.catalog.books.len(), 1, "沿用原本那一筆");
    let book = after.find("甲").unwrap();
    assert_eq!(book.values["書櫃"], [Value::Text("小說".to_owned())], "原本的值還在");
    assert_eq!(book.values["作者"], [Value::Text("新作者".to_owned())], "單一值的欄位換掉");
    assert_eq!(import(&options).len(), 1, "書檔還在的照舊略過");
}
