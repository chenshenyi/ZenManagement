//! 書籤與跳轉標記：位置寫成章名與片段、刪除與改名只動這兩個陣列、寫回有備份。

use std::fs;

use serde_json::json;

use super::*;
use crate::library::replacing::novel::{Block, Source};

fn block(text: &str, heading: bool) -> Block {
    Block { text: text.to_owned(), heading }
}

fn book() -> Places {
    Places {
        source: Some(Source {
            documents: vec![
                vec![block("第一章　出發", true), block("天還沒亮他就推開了門走進雨裡去", false)],
                vec![block("內文二", false)],
            ],
            ..Source::default()
        }),
    }
}

fn progress() -> Value {
    json!({
        "position": {"type": "text", "chapter": 0, "offset": 3},
        "fraction": 0.41,
        "opened": 1_800_000_000,
        "bookmarks": [
            {"type": "text", "chapter": 0, "offset": 8},
            {"type": "page", "page": 2},
            {"type": "text", "chapter": 1, "offset": 1}
        ],
        "jumps": [{"from": {"type": "page", "page": 4}, "to": {"type": "page", "page": 0}, "name": "反覆"}]
    })
}

#[test]
fn places_name_the_chapter_and_quote_the_text() {
    let places = book();
    let at = |value: Value| places.describe(&value);
    assert_eq!(at(json!({"type": "page", "page": 0})), "第 1 頁");
    // 章名 6 個字加分隔：第 7 個字元是第二段的開頭
    assert_eq!(
        at(json!({"type": "text", "chapter": 0, "offset": 8})),
        "〈第一章　出發〉「還沒亮他就推開了門走進雨裡去」"
    );
    assert_eq!(
        at(json!({"type": "text", "chapter": 0, "offset": 7})),
        "〈第一章　出發〉「天還沒亮他就推開了門走進雨裡…」"
    );
    assert_eq!(
        at(json!({"type": "text", "chapter": 0, "offset": 6})),
        "〈第一章　出發〉「天還沒亮他就推開了門走進雨裡…」",
        "段尾分隔"
    );
    assert_eq!(at(json!({"type": "text", "chapter": 1, "offset": 1})), "〈第一章　出發〉「文二」", "章名在前一份文件");
    assert_eq!(at(json!({"type": "text", "chapter": 0, "offset": 0})), "「第一章　出發」", "就在章名上");
    assert_eq!(at(json!({"type": "text", "chapter": 9, "offset": 0})), "第 10 份文件第 1 字");
    assert_eq!(Places::default().describe(&json!({"type": "text", "chapter": 0, "offset": 4})), "第 1 份文件第 5 字");
    assert_eq!(at(json!({"type": "scroll"})), "（看不懂的位置）");
}

#[test]
fn references_parse() {
    assert_eq!(MarkRef::parse(" J2 "), Ok(MarkRef { kind: Kind::Jump, number: 2 }));
    assert_eq!(MarkRef::parse("b1").map(|at| at.to_string()), Ok("b1".to_owned()));
    assert!(MarkRef::parse("b0").is_err());
    assert!(MarkRef::parse("x1").is_err());
    assert!(MarkRef::parse("b").is_err());
}

#[test]
fn deleting_and_renaming_touch_only_the_marks_and_keep_a_backup() {
    let root = tempfile::tempdir().unwrap();
    let layout = Layout::of(&root.path().join("volume"));
    let path = layout.progress("abc");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, serde_json::to_vec(&progress()).unwrap()).unwrap();
    let mut marks = Marks::load(&layout, "abc").unwrap();
    assert!(marks.has_text_positions());
    let lines: Vec<String> = marks.list(&book()).iter().map(Mark::line).collect();
    assert_eq!(lines[1], "b2　書籤　第 3 頁");
    assert_eq!(lines[3], "j1　跳轉「反覆」　第 5 頁 → 第 1 頁");

    let bookmark = |number| MarkRef { kind: Kind::Bookmark, number };
    let jump = MarkRef { kind: Kind::Jump, number: 1 };
    assert!(marks.delete(&[bookmark(4)]).is_err(), "沒有第 4 個");
    assert!(marks.rename(bookmark(1), "名").is_err(), "書籤沒有名稱");
    assert!(marks.rename(jump, "  ").is_err());
    marks.delete(&[bookmark(3), bookmark(1), bookmark(3)]).unwrap();
    marks.rename(jump, " 回到開頭 ").unwrap();

    let local = Local::under(root.path());
    let backup = marks.store(&layout, "abc", &local).unwrap().unwrap();
    assert!(backup.starts_with(root.path().join("backups/progress/abc")), "{}", backup.display());
    let saved: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let mut expected = progress();
    expected["bookmarks"] = json!([{"type": "page", "page": 2}]);
    expected["jumps"][0]["name"] = json!("回到開頭");
    assert_eq!(saved, expected, "其他鍵原樣");

    fs::write(&path, b"{}").unwrap();
    assert!(marks.store(&layout, "abc", &local).is_err(), "讀取後被改過就不寫");
}

#[test]
fn a_book_never_opened_has_no_marks() {
    let root = tempfile::tempdir().unwrap();
    let layout = Layout::of(root.path());
    let marks = Marks::load(&layout, "never").unwrap();
    assert_eq!(marks.list(&Places::default()), Vec::new());
    assert!(!marks.has_text_positions());
}
