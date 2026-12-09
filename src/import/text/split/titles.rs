//! 認章名（`zen:splitter` = `2`）。每行先拿掉頭尾的裝飾（`【】`、`〔〕`、`《》`、`★`、`#`…）與「正文」，剩下的叫「核心」。
//!
//! - 一定算：「第」＋數字＋單位（章節回卷集部篇話幕折則冊）、「卷一」與「上卷」、序章／楔子／後記等詞、
//!   `Chapter 3`／`chapter three`／`Ch.3`／`Part II`／`Prologue`。
//! - 編號式（「一、標題」「1. Title」「（一）」、只有數字的一行）單獨看太容易撞到內文的條列，
//!   整本至少 3 個、大多連號（下一個是上一個加一，或從 1 重新開始），而且不比上面那種少時才算。
//! - 不算：收合後超過 40 字；核心有「。」「，」或結尾是「；、…」這類句中的標點；
//!   「第三回合」「第二部分」「第一節課」這種單位後面接成別的詞的。
//!   （結尾是「：」的不擋：「第一章：」常常就是章名。）

use std::iter;

use crate::import::text::collapse;

/// 章名最多幾個字（收合後）
const TITLE_CHARS: usize = 40;
/// 編號式的章名最多幾個字
const NUMBERED_CHARS: usize = 30;
/// 編號式的章名至少要有幾個
const MIN_NUMBERED: usize = 3;
const CHINESE_DIGITS: &str = "〇零一二三四五六七八九";
const NUMERALS: &str = "〇零一二三四五六七八九十百千萬万兩两0123456789０１２３４５６７８９";
const UNITS: &str = "章節节回卷集部篇話话幕折則则冊册";
/// 「第N＋單位」後面接這些字時是內文的一個詞（第三回合、第二部分、第一節課…）
const NOT_TITLES: [&str; 12] =
    ["回合", "回來", "回来", "回去", "回到", "部分", "節課", "节课", "集合", "章程", "冊子", "册子"];
const WORDS: [&str; 20] = [
    "序章",
    "序言",
    "序幕",
    "序曲",
    "序",
    "楔子",
    "引子",
    "引言",
    "前言",
    "尾聲",
    "尾声",
    "後記",
    "后记",
    "終章",
    "终章",
    "終幕",
    "番外",
    "外傳",
    "外传",
    "完結感言",
];
/// 詞後面可以接的字（「序：雨」「番外篇」「番外一」）；也可以接數字或什麼都不接
const AFTER_WORD: &str = " ：:、·・—-－.．（(【〔篇";
const DECORATION: &str = "【】〔〕［］[]《》〈〉<>◆◇●○■□★☆※＊*#=＝－—_~～ ";
const PREFIXES: [&str; 2] = ["正文", "VIP章節"];
/// 編號後面的分隔
const NUMBER_SEPARATORS: &str = "、．.";
const SENTENCE_MARKS: &str = "。，";
const ENDING_MARKS: &str = "；;,、…";
const ENGLISH_NUMBERED: [&str; 5] = ["chapter", "ch.", "part", "book", "volume"];
const ENGLISH_WORDS: [&str; 3] = ["prologue", "epilogue", "interlude"];
const NUMBER_WORDS: [&str; 20] = [
    "one",
    "two",
    "three",
    "four",
    "five",
    "six",
    "seven",
    "eight",
    "nine",
    "ten",
    "eleven",
    "twelve",
    "thirteen",
    "fourteen",
    "fifteen",
    "sixteen",
    "seventeen",
    "eighteen",
    "nineteen",
    "twenty",
];
const ROMAN: &str = "ivxlcdm";

fn is_numeral(character: char) -> bool {
    NUMERALS.contains(character)
}

/// 全形空白換成空格、連續空白合成一個、頭尾去掉（跟收合不同：中文字之間的空白留著，才看得出分隔）
fn normalize(line: &str) -> String {
    line.split(|character: char| character.is_whitespace())
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// 拿掉頭尾的裝飾與「正文」
fn core(line: &str) -> &str {
    let mut rest = line.trim_matches(|character| DECORATION.contains(character));
    for prefix in PREFIXES {
        if let Some(stripped) = rest.strip_prefix(prefix) {
            rest = stripped.trim_start_matches(|character| DECORATION.contains(character) || "：:".contains(character));
        }
    }
    rest
}

fn starts_with_ignore_case<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let head = text.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix).then(|| text.get(prefix.len()..).unwrap_or_default())
}

/// 「第」＋數字＋單位
fn numbered(core: &str) -> bool {
    let Some(rest) = core.strip_prefix('第') else { return false };
    let rest = rest.trim_start();
    let digits: String = rest.chars().take_while(|character| is_numeral(*character)).collect();
    let after = rest.get(digits.len()..).unwrap_or_default().trim_start();
    let mut characters = after.chars();
    let Some(unit) = characters.next().filter(|unit| UNITS.contains(*unit)) else { return false };
    let word: String = [Some(unit), characters.next()].into_iter().flatten().collect();
    !digits.is_empty() && !NOT_TITLES.contains(&word.as_str())
}

/// 「卷一」「卷 3」「上卷」「下部」
fn volume(core: &str) -> bool {
    let first_numeral = core.strip_prefix('卷').and_then(|rest| rest.trim_start().chars().next());
    if first_numeral.is_some_and(is_numeral) {
        return true;
    }
    let mut characters = core.chars();
    let (Some(position), Some(unit)) = (characters.next(), characters.next()) else { return false };
    "上中下".contains(position)
        && "卷部篇".contains(unit)
        && characters.next().is_none_or(|next| AFTER_WORD.contains(next) || next == ' ')
}

/// 序章、楔子、後記…
fn word(core: &str) -> bool {
    WORDS.iter().any(|word| {
        core.strip_prefix(word)
            .is_some_and(|rest| rest.chars().next().is_none_or(|next| AFTER_WORD.contains(next) || is_numeral(next)))
    })
}

/// 英文的數字：阿拉伯數字、one～twenty、羅馬數字
fn english_number(token: &str) -> bool {
    let lower = token.to_ascii_lowercase();
    !lower.is_empty()
        && (lower.chars().all(|character| character.is_ascii_digit())
            || NUMBER_WORDS.contains(&lower.as_str())
            || (lower.len() <= 7 && lower.chars().all(|character| ROMAN.contains(character))))
}

/// `Chapter 3`、`chapter three: Home`、`Ch.3`、`Part II`、`Prologue`
fn english(core: &str) -> bool {
    let numbered = ENGLISH_NUMBERED.iter().any(|keyword| {
        starts_with_ignore_case(core, keyword).is_some_and(|rest| {
            let spaced = rest.starts_with(' ');
            let token: String = rest.trim_start().chars().take_while(char::is_ascii_alphanumeric).collect();
            (spaced || keyword.ends_with('.')) && english_number(&token)
        })
    });
    numbered
        || ENGLISH_WORDS.iter().any(|keyword| {
            starts_with_ignore_case(core, keyword)
                .is_some_and(|rest| rest.chars().next().is_none_or(|next| !next.is_ascii_alphanumeric()))
        })
}

/// 句子才有的標點
fn reads_like_a_sentence(core: &str) -> bool {
    core.contains(|character| SENTENCE_MARKS.contains(character))
        || core.chars().next_back().is_some_and(|last| ENDING_MARKS.contains(last))
}

/// 一定算的章名（不看整本）
pub fn is_title(line: &str) -> bool {
    if collapse(line).chars().count() > TITLE_CHARS {
        return false;
    }
    let normalized = normalize(line);
    let core = core(&normalized);
    !core.is_empty() && !reads_like_a_sentence(core) && (numbered(core) || volume(core) || word(core) || english(core))
}

/// 原本當成章名、但明顯是內文的行（重新切章節時拿掉這些舊章名）：太長、像句子、「第三回合」這類
pub fn is_false_title(line: &str) -> bool {
    let normalized = normalize(line);
    let core = core(&normalized);
    let unit_word = core.strip_prefix('第').is_some_and(|rest| {
        let digits: String = rest.chars().take_while(|character| is_numeral(*character)).collect();
        let word: String = rest.get(digits.len()..).unwrap_or_default().chars().take(2).collect();
        !digits.is_empty() && NOT_TITLES.contains(&word.as_str())
    });
    collapse(line).chars().count() > TITLE_CHARS || reads_like_a_sentence(core) || unit_word
}

/// 數字的值：阿拉伯數字（半形、全形）、中文數字（「一百零三」「十二」「一〇二」）
pub fn value(numerals: &str) -> Option<u32> {
    let digit = |character: char| {
        character
            .to_digit(10)
            .or_else(|| u32::try_from(('０'..='９').position(|full| full == character)?).ok())
            .or_else(|| {
                let index = CHINESE_DIGITS.chars().position(|chinese| chinese == character)?;
                u32::try_from(index.saturating_sub(1)).ok()
            })
            .or_else(|| "兩两".contains(character).then_some(2))
    };
    if !numerals.contains(['十', '百', '千', '萬', '万']) {
        return numerals
            .chars()
            .try_fold(0_u32, |total, character| total.checked_mul(10)?.checked_add(digit(character)?));
    }
    let (mut total, mut section, mut current) = (0_u32, 0_u32, 0_u32);
    for character in numerals.chars() {
        let scale = match character {
            '十' => 10,
            '百' => 100,
            '千' => 1000,
            '萬' | '万' => {
                total = total.checked_add(section.checked_add(current)?.checked_mul(10_000)?)?;
                (section, current) = (0, 0);
                continue;
            }
            other => {
                current = digit(other)?;
                continue;
            }
        };
        section = section.checked_add(current.max(1).checked_mul(scale)?)?;
        current = 0;
    }
    total.checked_add(section)?.checked_add(current)
}

/// 編號式的章名（「一、標題」「1. Title」「（一）」「001」）的編號
pub fn numbered_value(line: &str) -> Option<u32> {
    let normalized = normalize(line);
    let core = core(&normalized);
    if core.chars().count() > NUMBERED_CHARS || reads_like_a_sentence(core) {
        return None;
    }
    let unwrapped = ["（", "("]
        .iter()
        .zip(["）", ")"])
        .find_map(|(open, close)| core.strip_prefix(open).and_then(|rest| rest.split_once(close)))
        .map(|(inside, _)| inside);
    if let Some(inside) = unwrapped {
        return inside.chars().all(is_numeral).then(|| value(inside)).flatten();
    }
    let digits: String = core.chars().take_while(|character| is_numeral(*character)).collect();
    if digits.is_empty() || digits.chars().count() > 5 {
        return None;
    }
    let rest = core.get(digits.len()..).unwrap_or_default();
    let mut characters = rest.chars();
    match characters.next() {
        None => value(&digits),
        // 「1.5」不是編號
        Some(separator)
            if NUMBER_SEPARATORS.contains(separator)
                && characters.next().is_none_or(|next| !next.is_ascii_digit())
                && digits.chars().count() <= 4 =>
        {
            value(&digits)
        }
        Some(_) => None,
    }
}

/// 整本的每一行是不是章名
pub fn find<S: AsRef<str>>(lines: &[S]) -> Vec<bool> {
    let mut marks: Vec<bool> = lines.iter().map(|line| is_title(line.as_ref())).collect();
    let strong = marks.iter().filter(|mark| **mark).count();
    let numbered: Vec<(usize, u32)> = lines
        .iter()
        .enumerate()
        .filter(|(index, _)| !marks.get(*index).copied().unwrap_or_default())
        .filter_map(|(index, line)| numbered_value(line.as_ref()).map(|number| (index, number)))
        .collect();
    let in_order = numbered
        .iter()
        .zip(iter_previous(&numbered))
        .filter(|((_, number), previous)| *number == 1 || previous.is_some_and(|previous| *number == previous + 1))
        .count();
    if numbered.len() >= MIN_NUMBERED && in_order * 3 >= numbered.len() * 2 && numbered.len() >= strong {
        for (index, _) in numbered {
            if let Some(mark) = marks.get_mut(index) {
                *mark = true;
            }
        }
    }
    marks
}

/// 每個編號的前一個編號（第一個沒有）
fn iter_previous(numbered: &[(usize, u32)]) -> impl Iterator<Item = Option<u32>> + '_ {
    iter::once(None).chain(numbered.iter().map(|(_, number)| Some(*number)))
}

#[cfg(test)]
mod tests {
    use super::*;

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
        for line in ["第三回合他又輸了", "第一節課是數學。", "他說，好", &"長".repeat(41)] {
            assert!(is_false_title(line), "{line}");
        }
        for line in ["序雨夜", "第一章開始", "番外篇", "尾聲"] {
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
        assert_eq!(find(&book), [true, false, true, false, true, false]);
        let list =
            ["第一章 開始", "一、不准說謊", "二、不准偷懶", "三、不准遲到", "第二章", "第三章", "第四章", "第五章"];
        assert_eq!(find(&list)[1..4], [false, false, false], "比真的章名少：是內文的條列");
        let scattered = ["5", "內文", "17", "內文", "3"];
        assert_eq!(find(&scattered), [false; 5], "不連號：是內文裡的數字");
        let volumes = ["第一卷", "一、甲", "二、乙", "三、丙", "第二卷", "一、丁", "二、戊", "三、己"];
        assert_eq!(find(&volumes), [true; 8], "每卷從一重新開始");
    }
}
