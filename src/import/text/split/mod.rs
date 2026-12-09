//! 切章節（`zen:splitter` = `2`）：每行收合、空行去掉，剩下的每行是一段；章名（`titles`）開新的一章，
//! 每章的段落依序裝進約 8KB 的小檔。

mod titles;

#[cfg(test)]
pub use titles::is_title;

use super::collapse;

/// 切章節的規則版本（`zen:splitter`）
pub const SPLITTER: u32 = 2;
/// 小檔的段落文字（UTF-8，不含標記）盡量裝到這麼多位元組
const FILE_BYTES: usize = 8192;
/// 整本沒有章名時，幾個小檔算一章
const FILES_PER_PART: usize = 10;
/// 第一個章名之前的文字自己一章，章名是這個
pub const OPENING: &str = "開頭";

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

/// 切好的一段：文字、是不是章名、從輸入的第幾行第幾個字開始（重新切章節時換算位置用）
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub text: String,
    pub title: bool,
    pub origin: usize,
    pub offset: usize,
}

/// 照 `titles::find` 的結果把行變成段：黏在內文後面的章名切成兩段
fn lines<S: AsRef<str>>(texts: &[S], marks: &[Option<usize>]) -> Vec<Line> {
    let mut found = Vec::with_capacity(texts.len());
    for (origin, (text, mark)) in texts.iter().zip(marks).enumerate() {
        let text = text.as_ref();
        let line = |piece: &str, title: bool, offset: usize| Line { text: piece.to_owned(), title, origin, offset };
        match mark {
            Some(start) if *start > 0 => {
                let byte = text.char_indices().nth(*start).map_or(text.len(), |(byte, _)| byte);
                let (body, title) = text.split_at(byte);
                if !body.trim_end().is_empty() {
                    found.push(line(body.trim_end(), false, 0));
                }
                found.push(line(title, true, *start));
            }
            mark => found.push(line(text, mark.is_some(), 0)),
        }
    }
    found
}

/// 切 txt：每行收合、空行去掉；章名依整本一起判斷（編號式的章名要看整本）
pub fn split(text: &str) -> Vec<Chapter> {
    // 章名看原本的行（中文字之間的空白還在，「序 雨夜」才認得出來），段落文字再收合
    let raw: Vec<&str> = text.split(['\n', '\r']).filter(|line| !collapse(line).is_empty()).collect();
    let marks = titles::find(&raw, &[]);
    let mut found = lines(&raw, &marks);
    for line in &mut found {
        line.text = collapse(&line.text);
    }
    found.retain(|line| !line.text.is_empty());
    chapters(found)
}

/// 重新切章節：(收合後的一段, 原本是不是章名)。章名照現在的規則重找；原本的章名除非明顯是內文（`is_false_title`），
/// 也留著（收合後中文字之間的空白沒了，「序 雨夜」變成「序雨夜」，現在的規則認不出來）。
/// 另外回傳切好的段（依序；新書裡不是自己加的章名的段就是這些）
pub fn resplit(input: &[(String, bool)]) -> (Vec<Chapter>, Vec<Line>) {
    let texts: Vec<&str> = input.iter().map(|(text, _)| text.as_str()).collect();
    let old: Vec<bool> = input.iter().map(|(_, old)| *old).collect();
    let found = lines(&texts, &titles::find(&texts, &old));
    (chapters(found.clone()), found)
}

/// 依序的段組成章
fn chapters(found: Vec<Line>) -> Vec<Chapter> {
    let mut chapters: Vec<(String, Vec<String>)> = Vec::new();
    let mut titled = false;
    for Line { text: line, title, .. } in found {
        if title {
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
