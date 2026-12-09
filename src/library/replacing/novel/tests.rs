//! 重新產生小說：拿掉舊版加的章名、照新規則找章名、位置對到同一段。

use serde_json::json;

use super::*;

fn block(text: &str, heading: bool) -> Block {
    Block { text: text.to_owned(), heading }
}

/// 舊規則（splitter 1）整本沒找到章名的書：自己加了「第 1 部分」
fn old_book() -> Source {
    Source {
        splitter: Some(1),
        documents: vec![
            vec![
                block("第 1 部分", true),
                block("【第一章】出發", false),
                block("內文一", false),
                block("第三回合他又輸了", false),
            ],
            vec![block("【第二章】抵達", false), block("內文二", false)],
        ],
        ..Source::default()
    }
}

fn rebuild(source: &Source) -> (Vec<Chapter>, Positions) {
    let blocks: Vec<&Block> = source.documents.iter().flatten().collect();
    let kept: Vec<bool> = blocks.iter().map(|block| !generated(source, block)).collect();
    let lines: Vec<(String, bool)> = blocks
        .iter()
        .zip(&kept)
        .filter(|(_, keep)| **keep)
        .map(|(block, _)| (block.text.clone(), block.heading))
        .collect();
    let (chapters, found) = resplit(&lines);
    let map = positions(source, &kept, &chapters, &found);
    (chapters, map)
}

#[test]
fn generated_titles_go_and_missed_titles_are_found() {
    let (chapters, _) = rebuild(&old_book());
    let titles: Vec<&str> = chapters.iter().map(|chapter| chapter.title.as_str()).collect();
    assert_eq!(titles, ["【第一章】出發", "【第二章】抵達"]);
    assert_eq!(chapters[0].files, [vec!["內文一".to_owned(), "第三回合他又輸了".to_owned()]]);
}

#[test]
fn old_titles_stay_unless_they_were_body_text() {
    let source = Source {
        splitter: Some(1),
        documents: vec![vec![
            block("序雨夜", true),
            block("內文", false),
            block("第三回合他又輸了", true),
            block("後面", false),
        ]],
        ..Source::default()
    };
    let (chapters, _) = rebuild(&source);
    let titles: Vec<&str> = chapters.iter().map(|chapter| chapter.title.as_str()).collect();
    assert_eq!(titles, ["序雨夜"], "收合後認不出的舊章名留著，明顯是內文的拿掉");
}

#[test]
fn positions_land_on_the_same_paragraph() {
    let (_, map) = rebuild(&old_book());
    // 舊書第 2 個檔：「【第二章】抵達」8 字、「內文二」從 8 開始
    assert_eq!(map.map(1, 10), (1, 10), "內文二的第 2 個字");
    assert_eq!(map.map(0, 3), (0, 0), "落在拿掉的「第 1 部分」裡：下一段的開頭");
    assert_eq!(map.map(0, 7 + 8 + 1), (0, 9), "內文一的第 1 個字（新書少了 7 個字的舊章名）");
    let progress = json!({
        "position": {"type": "text", "chapter": 1, "offset": 10},
        "fraction": 0.9,
        "bookmarks": [{"type": "text", "chapter": 0, "offset": 3}, {"type": "page", "page": 2}],
        "jumps": [{"from": {"type": "text", "chapter": 1, "offset": 0}, "to": {"type": "text", "chapter": 0, "offset": 16}, "name": "回"}],
    });
    let moved = map.move_progress(progress);
    assert_eq!(moved["position"], json!({"type": "text", "chapter": 1, "offset": 10}));
    assert_eq!(moved["bookmarks"][0], json!({"type": "text", "chapter": 0, "offset": 0}));
    assert_eq!(moved["bookmarks"][1], json!({"type": "page", "page": 2}));
    assert_eq!(moved["jumps"][0]["to"], json!({"type": "text", "chapter": 0, "offset": 9}));
    assert_eq!(moved["jumps"][0]["name"], "回");
    assert_eq!(moved["fraction"], 0.9);
}

#[test]
fn glued_titles_split_and_positions_follow() {
    let source = Source {
        splitter: None,
        documents: vec![vec![
            block("第1章開始", true),
            block("內文", false),
            block("才能共第2章人類代購", false),
            block("後面", false),
        ]],
        ..Source::default()
    };
    let (chapters, map) = rebuild(&source);
    let titles: Vec<&str> = chapters.iter().map(|chapter| chapter.title.as_str()).collect();
    assert_eq!(titles, ["第1章開始", "第2章人類代購"]);
    assert_eq!(chapters[0].files, [vec!["內文".to_owned(), "才能共".to_owned()]]);
    // 舊：第1章開始(6) 內文(3) 才能共第2章人類代購(11) 後面；新：檔 0 = 第1章開始 內文 才能共(4)，檔 1 = 第2章人類代購(8) 後面
    assert_eq!(map.map(0, 9 + 1), (0, 10), "「能」還在第一個檔");
    assert_eq!(map.map(0, 9 + 4), (1, 1), "「2」在新的一章");
    assert_eq!(map.map(0, 20 + 1), (1, 9), "「面」");
}

#[test]
fn books_that_should_not_be_rebuilt() {
    assert_eq!(skip_reason(&old_book()), None);
    assert!(skip_reason(&Source { pictures: true, ..old_book() }).is_some());
    assert!(skip_reason(&Source { protected: true, ..old_book() }).is_some());
    assert!(skip_reason(&Source { splitter: Some(SPLITTER), ..old_book() }).is_some());
    assert_eq!(skip_reason(&Source { splitter: None, ..old_book() }), None, "別的工具做的純文字 EPUB 也可以");
}

#[test]
fn a_rebuilt_book_reads_back() {
    let (chapters, _) = rebuild(&old_book());
    let bytes = chapters_to_epub(&chapters, "測試", "zh-Hant").unwrap();
    let source = read(&bytes).unwrap();
    assert_eq!(source.splitter, Some(SPLITTER));
    assert_eq!(source.title.as_deref(), Some("測試"));
    let texts: Vec<&str> = source.documents.iter().flatten().map(|block| block.text.as_str()).collect();
    assert_eq!(texts, ["【第一章】出發", "內文一", "第三回合他又輸了", "【第二章】抵達", "內文二"]);
}
