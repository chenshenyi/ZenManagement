//! txt 轉 Zen 文字 EPUB：收合、章名、切小檔、寫出來讀得回來，檢查擋得下壞掉的檔。

use super::epub::{Book, build};
use super::split::is_title;
use super::*;

fn titles(chapters: &[Chapter]) -> Vec<&str> {
    chapters.iter().map(|chapter| chapter.title.as_str()).collect()
}

fn book() -> Book {
    Book {
        title: "測試書".to_owned(),
        language: "zh-Hant".to_owned(),
        identifier: "urn:uuid:00000000-0000-4000-8000-000000000000".to_owned(),
        modified: "2026-12-08T00:00:00Z".to_owned(),
    }
}

#[test]
fn collapse_matches_zen() {
    assert_eq!(collapse("  中文\t 字  "), "中文字", "中日韓字之間的空白拿掉");
    assert_eq!(collapse("Hello   world\u{1}!"), "Hello world!", "空白合成一個、控制字元去掉");
    assert_eq!(
        collapse("\u{3000}\u{3000}他說：「好 the 書」\u{3000}"),
        "他說：「好 the 書」",
        "段首段尾的全形空白去掉"
    );
    assert_eq!(collapse("中 \u{3000} 文"), "中\u{3000}文", "中間的全形空白保留");
    assert_eq!(collapse(" \t "), "");
}

#[test]
fn titles_follow_splitter_2() {
    for title in
        ["第一章 開始", "第12回", "第１２章", "第兩百零三話 再見", "序", "楔子：雨", "番外一", "Chapter 3 Home"]
    {
        assert!(is_title(title), "{title}");
    }
    for line in ["第一個人走了", "章節", "Chapters 3", &format!("第一章{}", "長".repeat(40))] {
        assert!(!is_title(line), "{line}");
    }
}

#[test]
fn chapters_opening_and_title_only_chapters() {
    let text = "前面的話\r\n\r\n第一卷\n第一章 開始\n  第一段  \n第二段\n\n第二章\n最後";
    let chapters = split(text);
    assert_eq!(titles(&chapters), ["開頭", "第一卷", "第一章開始", "第二章"], "中文字之間的空白拿掉");
    assert_eq!(chapters[0].files, [vec!["前面的話".to_owned()]]);
    assert_eq!(chapters[1].files, [Vec::<String>::new()], "後面緊接著章名：只有標題");
    assert_eq!(chapters[2].files, [vec!["第一段".to_owned(), "第二段".to_owned()]]);
}

#[test]
fn files_hold_about_8kb_and_untitled_books_are_parts_of_10_files() {
    let paragraph = "字".repeat(1000);
    let text = vec![paragraph.as_str(); 60].join("\n");
    let chapters = split(&text);
    // 每段 3000 位元組：一個小檔裝兩段，60 段是 30 個小檔，每 10 個一部分
    assert_eq!(titles(&chapters), ["第 1 部分", "第 2 部分", "第 3 部分"]);
    assert!(chapters.iter().all(|chapter| chapter.files.len() == 10 && chapter.files[0].len() == 2));
    let long = "長".repeat(5000);
    let titled = split(&format!("第一章\n短\n{long}\n短"));
    assert_eq!(titled[0].files.iter().map(Vec::len).collect::<Vec<_>>(), [1, 1, 1], "超過的一段自己一個檔");
}

#[test]
fn built_book_passes_the_checks_and_counts_characters_like_zen() {
    let chapters = split("第一章 A&B\n<他> 說\n第二章\n好");
    let bytes = build(&chapters, &book()).unwrap();
    assert_eq!(verify(&bytes), Ok(()));
    let entries = zip::read(&bytes).unwrap();
    let names: Vec<&str> = entries.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(
        names,
        [
            "mimetype",
            "META-INF/container.xml",
            "OEBPS/content.opf",
            "OEBPS/nav.xhtml",
            "OEBPS/text/c0001-01.xhtml",
            "OEBPS/text/c0002-01.xhtml"
        ]
    );
    let opf = String::from_utf8(entries[2].1.clone()).unwrap();
    // 「第一章 A&B」7 字＋1、「<他> 說」5 字＋1；「第二章」3＋1、「好」1＋1
    assert!(opf.contains("<meta refines=\"#c0001-01\" property=\"zen:chars\">14</meta>"), "{opf}");
    assert!(opf.contains("<meta property=\"zen:chars\">20</meta>"), "{opf}");
    let first = String::from_utf8(entries[4].1.clone()).unwrap();
    assert!(first.contains("<h1>第一章 A&amp;B</h1>\n<p>&lt;他&gt; 說</p>"), "{first}");
}

#[test]
fn checks_catch_broken_books() {
    let chapters = split("第一章\n內容");
    let bytes = build(&chapters, &book()).unwrap();
    let tamper = |from: &str, to: &str| {
        let mut entries = zip::read(&bytes).unwrap();
        for (_, content) in &mut entries {
            let text = String::from_utf8(content.clone()).unwrap();
            *content = text.replace(from, to).into_bytes();
        }
        verify(&zip::write(&entries).unwrap())
    };
    assert!(tamper("zen:chars\">7</meta>", "zen:chars\">8</meta>").is_err(), "字數不符");
    assert!(tamper("<p>內容</p>", "<p>內 容</p>").is_err(), "沒收合好");
    assert!(tamper("<p>內容</p>", "<div>內容</div>").is_err(), "其他元素");
    assert!(tamper("c0001-01.xhtml\">", "c0009-01.xhtml\">").is_err(), "目錄指到不存在的檔");
    let mut corrupted = bytes.clone();
    let at = corrupted.windows(6).rposition(|window| window == "內容".as_bytes()).unwrap();
    corrupted[at] = b'x';
    assert!(verify(&corrupted).is_err(), "CRC 不符");
}
