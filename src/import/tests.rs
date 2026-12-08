//! 匯入 EPUB、PDF 到假的 Zen 書庫（txt 需要外部工具，另外由 converters 的測試涵蓋）。

use std::fs;

use super::*;
use crate::zen::catalog::{Field, FieldType, Show, Value};

#[test]
fn imports_with_values_into_a_folder_and_skips_known_books() {
    let root = tempfile::tempdir().unwrap();
    let volume = root.path().join("volume");
    fs::create_dir_all(volume.join(".kobo")).unwrap();
    let local = Local::under(&root.path().join("mac"));
    let session = Session::open(&volume).unwrap();
    let mut catalog = session.catalog.clone();
    catalog.fields.push(Field { name: "書櫃".to_owned(), kind: FieldType::Text, multiple: true, show: Show::None });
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
        folder: "小說/長篇".to_owned(),
        values: vec![("書櫃".to_owned(), "小說".to_owned())],
    };
    let reopened = Session::open(&volume).unwrap();
    let items = plan(&reopened, &sources, &options).unwrap();
    assert_eq!(
        items.iter().map(|item| item.target.as_str()).collect::<Vec<_>>(),
        ["小說/長篇/甲.epub", "小說/長篇/乙.PDF"]
    );
    assert_eq!(apply(&reopened, &items, &options, &local).unwrap(), Vec::<String>::new());

    let after = Session::open(&volume).unwrap();
    let book = after.find("甲").unwrap();
    assert_eq!(book.values["書櫃"], [Value::Text("小說".to_owned())]);
    assert_eq!(fs::read_to_string(after.layout.book("小說/長篇/乙.PDF")).unwrap(), "乙");

    // 同一本再匯入：放的位置會加 (2)，但內容一樣，略過
    let again = plan(&after, &sources[..1], &options).unwrap();
    assert_eq!(again[0].target, "小說/長篇/甲 (2).epub");
    assert_eq!(apply(&after, &again, &options, &local).unwrap().len(), 1);

    let unknown = Options { values: vec![("沒有".to_owned(), "x".to_owned())], ..options.clone() };
    assert!(plan(&after, &sources, &unknown).is_err(), "沒有的欄位在預覽就擋下");
    assert!(plan(&after, &[inbox.join("丙.cbz")], &options).is_err());
}
