//! 認章名（`zen:splitter` = `2`）。每行先拿掉頭尾的裝飾（`【】`、`〔〕`、`《》`、`★`、`#`…）與「正文」，剩下的叫「核心」。
//!
//! - 一定算：「第」＋數字＋單位（章節回卷集部篇話幕折則冊）、「卷一」與「上卷」、序章／楔子／後記等詞、
//!   `Chapter 3`／`chapter three`／`Ch.3`／`Part II`／`Prologue`。
//! - 編號式（「一、標題」「1. Title」「（一）」、只有數字的一行）單獨看太容易撞到內文的條列，
//!   整本至少 3 個、大多連號（下一個是上一個加一，或從 1 重新開始），而且至少是上面那種的兩倍時才算；
//!   重新切章節時原本已經有章名的書不加這種。
//! - 像句子的「第N章…」（有「。」、以「，…」結尾）：編號接著前一個同單位的章名時才算（「第164章你小子挺有心機啊。」算，
//!   夾在第163、164章之間的「第十部隊不愧是精銳。」不算）。原本就是章名的行可以到 80 字（舊的切法有時把章名和第一段黏在一起）。
//! - 不算：收合後超過 40 字；有「。」或以「，；、…」結尾（詞與英文的章名另外不能有「，」）；
//!   「第三回合」「第二部分」「第一節課」這種單位後面接成別的詞的。
//!   （結尾是「：」的不擋：「第一章：」常常就是章名。）

use std::collections::BTreeMap;
use std::iter;

use crate::import::text::collapse;

/// 章名最多幾個字（收合後）
const TITLE_CHARS: usize = 40;
/// 原本就是章名、編號也接得上時最多幾個字
const OLD_TITLE_CHARS: usize = 80;
/// 編號式的章名最多幾個字
const NUMBERED_CHARS: usize = 30;
/// 編號式的章名至少要有幾個
const MIN_NUMBERED: usize = 3;
const CHINESE_DIGITS: &str = "〇零一二三四五六七八九";
const NUMERALS: &str = "〇零一二三四五六七八九十百千萬万兩两0123456789０１２３４５６７８９";
const UNITS: &str = "章節节回卷集部篇話话幕折則则冊册";
/// 「第N＋單位」後面接這些字時是內文的一個詞（第三回合、第二部分、第一節課…）
const NOT_TITLES: [&str; 13] =
    ["回合", "回來", "回来", "回去", "回到", "部分", "節課", "节课", "集合", "章程", "冊子", "册子", "篇章"];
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
/// 黏在內文後面的章名不會以這些結尾
const GLUED_ENDINGS: &str = "，、；：,;:";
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
    numbered_parts(core).is_some()
}

/// 「第」＋數字＋單位的單位與編號（「第三回合」這類不算）
fn numbered_parts(core: &str) -> Option<(char, u32)> {
    let rest = core.strip_prefix('第')?.trim_start();
    let digits: String = rest.chars().take_while(|character| is_numeral(*character)).collect();
    let after = rest.get(digits.len()..).unwrap_or_default().trim_start();
    let mut characters = after.chars();
    let unit = characters.next().filter(|unit| UNITS.contains(*unit))?;
    let word: String = [Some(unit), characters.next()].into_iter().flatten().collect();
    if digits.is_empty() || NOT_TITLES.contains(&word.as_str()) {
        return None;
    }
    Some((unit, value(&digits).unwrap_or_default()))
}

/// 像句子的「第N章…」（「第164章你小子挺有心機啊。」）：編號接著前一個同單位的章名時才算章名；
/// 內文的「第十部隊…」「第二章內容，…」編號接不上。原本就是章名的行可以長到 `OLD_TITLE_CHARS`
/// （舊的切法有時把章名和第一段黏在一起）
fn sequenced(line: &str, old: bool) -> Option<(char, u32)> {
    let limit = if old { OLD_TITLE_CHARS } else { TITLE_CHARS };
    if collapse(line).chars().count() > limit {
        return None;
    }
    numbered_parts(core(&normalize(line)))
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

/// 句子的結尾：有「。」或以「，；、…」結尾（網路小說的章名常有「，」：「第4章生死有命，富貴在人」）
fn ends_a_sentence(core: &str) -> bool {
    core.contains('。') || core.chars().next_back().is_some_and(|last| ENDING_MARKS.contains(last) || last == '，')
}

/// 一定算的章名（不看整本）
pub fn is_title(line: &str) -> bool {
    if collapse(line).chars().count() > TITLE_CHARS {
        return false;
    }
    let normalized = normalize(line);
    let core = core(&normalized);
    !core.is_empty()
        && (((numbered(core) || volume(core)) && !ends_a_sentence(core))
            || ((word(core) || english(core)) && !reads_like_a_sentence(core)))
}

/// 原本當成章名、但明顯是內文的行（重新切章節時拿掉這些舊章名）：太長、句子的結尾、「第三回合」這類
pub fn is_false_title(line: &str) -> bool {
    let normalized = normalize(line);
    let core = core(&normalized);
    let unit_word = core.strip_prefix('第').is_some_and(|rest| {
        let digits: String = rest.chars().take_while(|character| is_numeral(*character)).collect();
        let word: String = rest.get(digits.len()..).unwrap_or_default().chars().take(2).collect();
        !digits.is_empty() && NOT_TITLES.contains(&word.as_str())
    });
    collapse(line).chars().count() > TITLE_CHARS || ends_a_sentence(core) || unit_word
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
/// 一行裡章名從第幾個字開始：`None` 是內文，`Some(0)` 是整行，`Some(k)` 是黏在內文後面的章名
/// （txt 少了換行：「…才能共第2章人類代購」）。`old` 是每一行原本是不是章名（重新切章節時；從 txt 切時是空的）
pub fn find<S: AsRef<str>>(lines: &[S], old: &[bool]) -> Vec<Option<usize>> {
    let mut last: BTreeMap<char, u32> = BTreeMap::new();
    let mut marks = Vec::with_capacity(lines.len());
    for (index, line) in lines.iter().enumerate() {
        let line = line.as_ref();
        let was_title = old.get(index).copied().unwrap_or_default();
        let parts = sequenced(line, was_title);
        let follows =
            parts.is_some_and(|(unit, number)| last.get(&unit).map_or(number <= 1, |previous| number == previous + 1));
        let title = is_title(line) || follows || (was_title && parts.is_none() && !is_false_title(line));
        if title {
            if let Some((unit, number)) = parts {
                last.insert(unit, number);
            }
            marks.push(Some(0));
        } else if let Some((start, unit, number)) = glued(line, &last) {
            last.insert(unit, number);
            marks.push(Some(start));
        } else {
            marks.push(None);
        }
    }
    let strong = marks.iter().filter(|mark| mark.is_some()).count();
    // 原本就有章名的書（重新切章節）不加編號式的章名：那些多半是書裡的條列（作者後記裡的「1.」「2.」）
    if old.contains(&true) {
        return marks;
    }
    let numbered: Vec<(usize, u32)> = lines
        .iter()
        .enumerate()
        .filter(|(index, _)| marks.get(*index).is_some_and(Option::is_none))
        .filter_map(|(index, line)| numbered_value(line.as_ref()).map(|number| (index, number)))
        .collect();
    let in_order = numbered
        .iter()
        .zip(iter_previous(&numbered))
        .filter(|((_, number), previous)| *number == 1 || previous.is_some_and(|previous| *number == previous + 1))
        .count();
    if numbered.len() >= MIN_NUMBERED && in_order * 3 >= numbered.len() * 2 && numbered.len() >= strong * 2 {
        for (index, _) in numbered {
            if let Some(mark) = marks.get_mut(index) {
                *mark = Some(0);
            }
        }
    }
    marks
}

/// 黏在內文後面的「第N章…」：編號接著前一個同單位的章名、後面不超過 40 字、不是以「，、；：」結尾（那是句子的中間）。
/// 回傳章名從第幾個字開始、單位與編號
fn glued(line: &str, last: &BTreeMap<char, u32>) -> Option<(usize, char, u32)> {
    line.char_indices().enumerate().skip(1).filter(|(_, (_, character))| *character == '第').find_map(
        |(position, (byte, _))| {
            let rest = line.get(byte..)?;
            let (unit, number) = sequenced(rest, false)?;
            let follows = last.get(&unit).is_some_and(|previous| number == previous + 1);
            let ends = rest.chars().next_back().is_some_and(|last_character| GLUED_ENDINGS.contains(last_character));
            (follows && !ends).then_some((position, unit, number))
        },
    )
}

/// 每個編號的前一個編號（第一個沒有）
fn iter_previous(numbered: &[(usize, u32)]) -> impl Iterator<Item = Option<u32>> + '_ {
    iter::once(None).chain(numbered.iter().map(|(_, number)| Some(*number)))
}

#[cfg(test)]
mod tests;
