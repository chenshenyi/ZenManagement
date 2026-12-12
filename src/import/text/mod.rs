//! txt 轉成 Zen 的文字 EPUB（Zen 的 `docs/epub.md`，`zen:profile` = `text 1`）：
//! 收合每行、找章名（`zen:splitter`，見 `split`）、每章切成約 8KB 的小檔，寫成不壓縮的 EPUB，寫好後讀回來檢查。
//! 純 Rust，不用外部工具；簡轉繁由 `converters::Traditional` 在這之前做。

mod check;
mod epub;
mod split;
#[cfg(test)]
mod tests;
mod zip;

use std::fs;
use std::path::Path;

pub use check::verify;
pub use epub::chars;
pub use split::{Chapter, Line, OPENING, SPLITTER, resplit, split};
pub use zip::read_any as unzip;

use crate::problem::{Outcome, Problem};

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

/// 切好的章寫成 Zen 的文字 EPUB，寫好後讀回來檢查
pub fn chapters_to_epub(chapters: &[Chapter], title: &str, language: &str) -> Outcome<Vec<u8>> {
    let bytes = epub::build(chapters, &epub::Book::new(title, language))?;
    verify(&bytes).map_err(|reason| Problem::Fatal(format!("轉出來的 EPUB 檢查不通過：{reason}")))?;
    Ok(bytes)
}

/// 把 UTF-8 的 txt 轉成 Zen 的文字 EPUB，寫到 `output`，寫好後讀回來檢查
pub fn txt_to_epub(text: &str, title: &str, language: &str, output: &Path) -> Outcome {
    let chapters = split(text);
    if chapters.is_empty() {
        return Err(Problem::Usage(format!("「{title}」沒有任何文字")));
    }
    let bytes = chapters_to_epub(&chapters, title, language)?;
    fs::write(output, bytes).map_err(|error| Problem::Fatal(format!("寫不了 {}：{error}", output.display())))
}
