//! txt 轉成 Zen 的文字 EPUB（Zen 的 `docs/epub.md`，`zen:profile` = `text 1`）：
//! 收合每行、找章名（`zen:splitter` = `1`）、每章切成約 8KB 的小檔，寫成不壓縮的 EPUB，寫好後讀回來檢查。
//! 純 Rust，不用外部工具（以前用 `kaf-cli`）；簡轉繁仍由 `OpenCC` 在這之前做。

mod check;
mod epub;
#[cfg(test)]
mod tests;
mod zip;

use std::fs;
use std::path::Path;

pub use check::verify;

use crate::problem::{Outcome, Problem};

/// 切章節的規則版本（`zen:splitter`）
pub const SPLITTER: u32 = 1;
/// 小檔的段落文字（UTF-8，不含標記）盡量裝到這麼多位元組
const FILE_BYTES: usize = 8192;
/// 章名最多幾個字（收合後）
const TITLE_CHARS: usize = 40;
/// 整本沒有章名時，幾個小檔算一章
const FILES_PER_PART: usize = 10;
/// 第一個章名之前的文字自己一章，章名是這個
const OPENING: &str = "開頭";
const NUMERALS: &str = "〇零一二三四五六七八九十百千萬兩0123456789０１２３４５６７８９";
const NUMBERED_UNITS: &str = "章節回卷集部篇話";
const TITLE_WORDS: [&str; 10] = ["序章", "序言", "序", "楔子", "引子", "前言", "尾聲", "後記", "終章", "番外"];

/// 跟 Zen 的 `document::epub::content` 同一套的中日韓字元範圍（中間的空白要拿掉）
pub fn is_cjk(character: char) -> bool {
    matches!(u32::from(character), 0x2E80..=0x9FFF | 0xF900..=0xFAFF | 0xFF00..=0xFFEF | 0x2_0000..=0x3_FFFF)
}

/// 收合一行：ASCII 空白（與行分隔符）合成一個空格、中日韓字之間的拿掉、其他控制字元去掉，頭尾的空格與全形空白去掉。
/// 結果跟 Zen 收合後的一樣，字數才對得上
pub fn collapse(raw: &str) -> String {
    let mut output = String::with_capacity(raw.len());
    let mut pending_space = false;
    for character in raw.chars() {
        if character.is_ascii_whitespace() || matches!(character, '\u{2028}' | '\u{2029}') {
            pending_space = true;
        } else if !character.is_control() {
            let previous = output.chars().next_back();
            if pending_space && previous.is_some_and(|previous| !(is_cjk(previous) && is_cjk(character))) {
                output.push(' ');
            }
            pending_space = false;
            output.push(character);
        }
    }
    output.trim_matches([' ', '\u{3000}']).to_owned()
}

/// 章名：「第」＋數字＋章節回卷集部篇話、序章等開頭的詞、`Chapter 1`；收合後不超過 40 字
pub fn is_title(line: &str) -> bool {
    if line.chars().count() > TITLE_CHARS {
        return false;
    }
    let numbered = line.strip_prefix('第').is_some_and(|rest| {
        let digits = rest.chars().take_while(|character| NUMERALS.contains(*character)).count();
        digits > 0 && rest.chars().nth(digits).is_some_and(|unit| NUMBERED_UNITS.contains(unit))
    });
    let english = ["Chapter ", "CHAPTER "].iter().any(|word| {
        line.strip_prefix(word).is_some_and(|rest| rest.starts_with(|character: char| character.is_ascii_digit()))
    });
    numbered || english || TITLE_WORDS.iter().any(|word| line.starts_with(word))
}

/// 一章：章名與切好的小檔（每個小檔是幾段文字；第一個小檔另外以章名開頭）
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chapter {
    pub title: String,
    pub files: Vec<Vec<String>>,
}

/// 段落依序裝進小檔：盡量裝到 8192 位元組，只在段落之間切；單一段落超過時自己一個檔
fn pack(paragraphs: Vec<String>) -> Vec<Vec<String>> {
    let mut files: Vec<Vec<String>> = Vec::new();
    let mut bytes = 0;
    for paragraph in paragraphs {
        match files.last_mut() {
            Some(file) if bytes + paragraph.len() <= FILE_BYTES => {
                bytes += paragraph.len();
                file.push(paragraph);
            }
            _ => {
                bytes = paragraph.len();
                files.push(vec![paragraph]);
            }
        }
    }
    files
}

/// 切章節（`zen:splitter` = `1`）：每行收合、空行去掉，剩下的每行是一段；章名開新的一章
pub fn split(text: &str) -> Vec<Chapter> {
    let lines = text.split(['\n', '\r']).map(collapse).filter(|line| !line.is_empty());
    let mut chapters: Vec<(String, Vec<String>)> = Vec::new();
    let mut titled = false;
    for line in lines {
        if is_title(&line) {
            titled = true;
            chapters.push((line, Vec::new()));
        } else if let Some((_, paragraphs)) = chapters.last_mut() {
            paragraphs.push(line);
        } else {
            chapters.push((OPENING.to_owned(), vec![line]));
        }
    }
    if !titled {
        // 整本沒有章名：每 10 個小檔算一章
        let paragraphs = chapters.into_iter().flat_map(|(_, paragraphs)| paragraphs).collect();
        return pack(paragraphs)
            .chunks(FILES_PER_PART)
            .enumerate()
            .map(|(index, files)| Chapter { title: format!("第 {} 部分", index + 1), files: files.to_vec() })
            .collect();
    }
    chapters
        .into_iter()
        .map(|(title, paragraphs)| {
            let files = pack(paragraphs);
            // 只有章名的一章（後面緊接著另一個章名）也有一個小檔
            Chapter { title, files: if files.is_empty() { vec![Vec::new()] } else { files } }
        })
        .collect()
}

/// 把 UTF-8 的 txt 轉成 Zen 的文字 EPUB，寫到 `output`，寫好後讀回來檢查
pub fn txt_to_epub(text: &str, title: &str, language: &str, output: &Path) -> Outcome {
    let chapters = split(text);
    if chapters.is_empty() {
        return Err(Problem::Usage(format!("「{title}」沒有任何文字")));
    }
    let bytes = epub::build(&chapters, &epub::Book::new(title, language))?;
    verify(&bytes).map_err(|reason| Problem::Fatal(format!("轉出來的 EPUB 檢查不通過：{reason}")))?;
    fs::write(output, bytes).map_err(|error| Problem::Fatal(format!("寫不了 {}：{error}", output.display())))
}
