use super::*;
use crate::problem::EXIT_REFUSED;

fn sample() -> Catalog {
    let field = |name: &str, kind, show| Field { name: name.to_owned(), kind, show, filter: true };
    Catalog {
        version: VERSION,
        fields: vec![
            field("書名", FieldType::Text, Show::Title),
            field("集數", FieldType::Number, Show::Detail),
            field("書櫃", FieldType::Tag, Show::None),
        ],
        books: vec![Entry {
            id: "0123456789abcdef".to_owned(),
            file: "小說/甲.epub".to_owned(),
            added: 5,
            values: BTreeMap::from([
                ("書名".to_owned(), vec![Value::Text("甲".to_owned())]),
                ("集數".to_owned(), vec![Value::Number(2.0)]),
                ("書櫃".to_owned(), vec![Value::Text("小說".to_owned()), Value::Text("長篇".to_owned())]),
            ]),
        }],
    }
}

#[test]
fn writes_the_format_zen_reads() {
    let text = serde_json::to_string(&sample()).unwrap();
    assert!(text.contains(r#""version":2"#), "{text}");
    assert!(text.contains(r#""type":"number""#), "{text}");
    assert!(text.contains(r#""type":"tag""#), "{text}");
    assert!(!text.contains("multiple"), "第 2 版沒有 multiple：{text}");
    assert!(text.contains(r#""show":"title""#), "{text}");
    assert!(text.contains(r#""集數":[2.0]"#), "{text}");
    assert_eq!(serde_json::from_str::<Catalog>(&text).unwrap(), sample());
}

#[test]
fn reads_version_one_as_version_two() {
    let directory = tempfile::tempdir().unwrap();
    let layout = Layout::of(directory.path());
    fs::create_dir_all(layout.catalog().parent().unwrap()).unwrap();
    let v1 = r#"{"version": 1, "fields": [
        {"name": "書名", "type": "text", "show": "title", "filter": false},
        {"name": "集數", "type": "number"},
        {"name": "作者", "type": "text", "multiple": true},
        {"name": "年份", "type": "number", "multiple": true, "show": "detail"}
    ], "books": [{"id": "1", "file": "a.epub", "values": {
        "書名": ["甲"], "集數": [3], "作者": ["乙", "丙"], "年份": [2020, 2.5]
    }}]}"#;
    fs::write(layout.catalog(), v1).unwrap();
    let catalog = Catalog::load(&layout).unwrap().catalog;
    let kinds: Vec<FieldType> = catalog.fields.iter().map(|field| field.kind).collect();
    assert_eq!(kinds, [FieldType::Text, FieldType::Number, FieldType::Tag, FieldType::Tag]);
    assert!(!catalog.fields[0].filter, "filter 原樣");
    assert_eq!(catalog.fields[3].show, Show::Detail, "show 原樣");
    let text = |value: &str| Value::Text(value.to_owned());
    assert_eq!(catalog.books[0].values["年份"], [text("2020"), text("2.5")], "可多個的數字轉成文字");
    assert_eq!(catalog.books[0].values["集數"], [Value::Number(3.0)]);
    assert!(catalog.upgrade_note().unwrap().contains("第 2 版"));
    assert_eq!(sample().upgrade_note(), None);
}

#[test]
fn check_finds_inconsistencies() {
    assert_eq!(sample().check(), Ok(()));
    let with = |field: &str, values: Vec<Value>| {
        let mut changed = sample();
        changed.books[0].values.insert(field.to_owned(), values);
        changed.check()
    };
    let text = |value: &str| Value::Text(value.to_owned());
    assert!(with("集數", vec![text("二")]).is_err(), "數字欄位放文字");
    assert!(with("書櫃", vec![Value::Number(1.0)]).is_err(), "標籤放數字");
    assert!(with("書名", vec![text("a"), text("b")]).is_err(), "單一值放兩個");
    assert!(with("作者", vec![text("a")]).is_err(), "沒定義的欄位");
    let mut duplicated = sample();
    duplicated.fields.push(duplicated.fields[0].clone());
    assert!(duplicated.check().is_err(), "欄位重複");
}

#[test]
fn refuses_to_write_for_an_old_zen() {
    let directory = tempfile::tempdir().unwrap();
    let layout = Layout::of(directory.path());
    let local = Local::under(&directory.path().join("mac"));
    let refused = sample().store(&layout, &local, None).unwrap_err();
    assert_eq!(refused.exit_code(), EXIT_REFUSED, "讀不到版本");
    assert!(refused.message().contains("安裝或更新 Zen"), "{}", refused.message());
    install_zen(directory.path(), "0.1.7 27ddfcf");
    assert!(sample().store(&layout, &local, None).is_err(), "比 0.1.8 舊");
    assert!(!layout.catalog().exists());
    install_zen(directory.path(), "v0.1.10");
    assert_eq!(sample().store(&layout, &local, None).unwrap(), None, "0.1.10 比 0.1.8 新");
    // Zen 的 VERSION 是「版本 commit」
    let fresh = tempfile::tempdir().unwrap();
    install_zen(fresh.path(), "0.1.8 abc1234");
    let stored = sample().store(&Layout::of(fresh.path()), &Local::under(&fresh.path().join("mac")), None);
    assert_eq!(stored.unwrap(), None, "後面帶 commit 也讀得懂");
}

#[test]
fn load_and_store_round_trip() {
    let directory = tempfile::tempdir().unwrap();
    install_zen(directory.path(), MIN_ZEN);
    let layout = Layout::of(directory.path());
    let local = Local::under(&directory.path().join("mac"));
    let empty = Catalog::load(&layout).unwrap();
    assert_eq!(empty.seen, None);
    assert_eq!(sample().store(&layout, &local, None).unwrap(), None);
    let loaded = Catalog::load(&layout).unwrap();
    assert_eq!(loaded.catalog, sample());
    let mut changed = sample();
    changed.books.clear();
    let backup = changed.store(&layout, &local, loaded.seen.as_deref()).unwrap().unwrap();
    assert!(backup.starts_with(local.backups.join(CATALOG_BACKUP_DIR)));
    assert_eq!(Catalog::load(&layout).unwrap().catalog.books, []);
    assert!(sample().store(&layout, &local, loaded.seen.as_deref()).is_err(), "讀取後被改過");
    fs::write(layout.catalog(), r#"{"version": 99}"#).unwrap();
    assert!(Catalog::load(&layout).is_err());
}
