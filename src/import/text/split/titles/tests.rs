//! 認章名的規則：一定算的、不算的、編號式、黏在內文後面的、重新切章節時的舊章名。

use super::*;

fn find_new<S: AsRef<str>>(lines: &[S]) -> Vec<bool> {
    flags(&find(lines, &[]))
}

fn flags(marks: &[Option<usize>]) -> Vec<bool> {
    marks.iter().map(|mark| *mark == Some(0)).collect()
}

#[test]
fn titles_glued_after_text() {
    let lines = ["第1章特殊入學", "內文", "唯有合作，才能共第2章人類代購", "內文", "他讀到第9章就睡了", "後來第3章，"];
    assert_eq!(find(&lines, &[]), [Some(0), None, Some(8), None, None, None], "編號接不上、句子中間的不算");
}

#[test]
fn sentence_like_titles_count_when_the_number_follows() {
    let lines = [
        "第163章前面",
        "內文",
        "第十部隊不愧是精銳。",
        "第164章你小子挺有心機啊。",
        "第二章內容，那些晦澀難懂的字段，全都被就詳解標注。",
        "第165章秋天......到了。",
    ];
    assert_eq!(find_new(&lines), [true, false, false, true, false, true]);
    let merged = format!("第188章三靈化神訣（中杯求訂）{}", "先去找張小文的朋友。".repeat(3));
    let old = ["第187章前面", "內文", merged.as_str(), "內文"];
    assert_eq!(flags(&find(&old, &[true, false, true, false])), [true, false, true, false], "黏在一起的舊章名");
    assert_eq!(flags(&find(&old, &[])), [true, false, false, false], "從 txt 切時太長");
    assert_eq!(find_new(&["第一篇章講的是守夜人。"]), [false], "篇章是一個詞");
    let afterword = ["第一章", "內文", "後記", "1.", "內文", "2.", "內文", "3.", "內文"];
    let old_titles = [true, false, true, false, false, false, false, false, false];
    assert_eq!(
        find(&afterword, &old_titles).iter().filter(|mark| mark.is_some()).count(),
        2,
        "原本有章名：不加編號式的"
    );
}

#[test]
fn strong_titles() {
    for title in [
        "第一章 開始",
        "第12回",
        "第１２章",
        "第兩百零三話 再見",
        "第 3 章 雨",
        "序",
        "楔子：雨",
        "番外一",
        "番外篇 夏天",
        "Chapter 3 Home",
        "chapter 12",
        "Chapter One",
        "CHAPTER XII",
        "Ch.7",
        "Part II: Winter",
        "Prologue",
        "【第一章】初見",
        "〔第二章〕",
        "★第三章 星★",
        "正文 第一章 開始",
        "正文：第五章",
        "### 第四章",
        "卷一 青山",
        "卷3",
        "上卷",
        "下部 歸來",
        "第一卷 天下 第一章 少年",
        "第一幕",
        "第八折 送別",
        "第一章 為什麼？",
        "第二章 「再見」",
        "第4章生死有命，富貴在人",
        "第6章女人只會影響拔刀的速度，除了富婆！",
    ] {
        assert!(is_title(title), "{title}");
    }
}

#[test]
fn not_titles() {
    for line in [
        "第一個人走了",
        "章節",
        "Chapters 3",
        "Chapter of the night",
        "第三回合他又輸了",
        "第二部分的內容",
        "第一節課是數學",
        "第一章就寫錯了。",
        "第一次見面，他笑了",
        "序列號是多少",
        "番外的世界很大。",
        "後記得帶傘",
        "「第一章就寫錯了」",
        "上卷起袖子",
        "prologues are boring",
        &format!("第一章{}", "長".repeat(40)),
    ] {
        assert!(!is_title(line), "{line}");
    }
}

#[test]
fn old_titles_that_were_body_text() {
    for line in ["第三回合他又輸了", "第一節課是數學。", "他說完了。", "然後，", &"長".repeat(41)]
    {
        assert!(is_false_title(line), "{line}");
    }
    for line in ["序雨夜", "第一章開始", "番外篇", "尾聲", "第4章生死有命，富貴在人"] {
        assert!(!is_false_title(line), "{line}");
    }
}

#[test]
fn numbers_read_like_people_write_them() {
    for (text, number) in [
        ("一", 1),
        ("十", 10),
        ("十二", 12),
        ("二十", 20),
        ("一百零三", 103),
        ("兩百", 200),
        ("一〇二", 102),
        ("１２", 12),
        ("007", 7),
        ("一萬零一", 10_001),
    ] {
        assert_eq!(value(text), Some(number), "{text}");
    }
}

#[test]
fn numbered_lines() {
    assert_eq!(numbered_value("一、出發"), Some(1));
    assert_eq!(numbered_value("12. The road"), Some(12));
    assert_eq!(numbered_value("（三）"), Some(3));
    assert_eq!(numbered_value("(4) 雨"), Some(4));
    assert_eq!(numbered_value("001"), Some(1));
    assert_eq!(numbered_value("1.5 公斤"), None);
    assert_eq!(numbered_value("一、他說了很多話，然後走了"), None);
    assert_eq!(numbered_value("三個人"), None);
}

#[test]
fn numbered_titles_count_only_in_a_sequence() {
    let book = ["一、出發", "內文", "二、路上", "內文", "三、抵達", "內文"];
    assert_eq!(find_new(&book), [true, false, true, false, true, false]);
    let list = ["第一章 開始", "一、不准說謊", "二、不准偷懶", "三、不准遲到", "第二章", "第三章", "第四章", "第五章"];
    assert_eq!(find_new(&list)[1..4], [false, false, false], "比真的章名少：是內文的條列");
    let mut lists = vec!["第一章", "【一、獲得詞條】", "【二、獲得屬性點】", "【三、獲得經驗】"];
    lists.extend(["第二章", "【一、獲得詞條】", "【二、獲得屬性點】", "【三、獲得經驗】", "第三章", "第四章"]);
    assert_eq!(find_new(&lists).iter().filter(|mark| **mark).count(), 4, "章裡反覆出現的條列不是章名");
    let scattered = ["5", "內文", "17", "內文", "3"];
    assert_eq!(find_new(&scattered), [false; 5], "不連號：是內文裡的數字");
    let volumes = ["第一卷", "一、甲", "二、乙", "三、丙", "第二卷", "一、丁", "二、戊", "三、己"];
    assert_eq!(find_new(&volumes), [true; 8], "每卷從一重新開始");
}
