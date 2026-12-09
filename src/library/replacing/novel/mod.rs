//! 重新產生書庫裡的小說（`rebuild-novel`／書庫頁「重新產生小說」）：讀出 EPUB 的段落，照現在的切章節規則
//! （`zen:splitter` = `SPLITTER`）重新切、寫成 Zen 的文字 EPUB（Zen 的 `docs/epub.md` 第 7 節）。
//!
//! - 只做純文字的書：有圖或有 DRM 的不做；已經是現在版本的 Zen 文字 EPUB 不做（內容不會變）。
//! - 舊版產生時自己加的章名（「開頭」「第 N 部分」）先拿掉，再交給 `resplit`。
//! - 閱讀進度、書籤、跳轉標記：舊位置換成全書第幾個字元（前面各檔的字數加上檔內位置），
//!   對到同一段在新書裡的位置，再換回新書的 `{chapter, offset}`。段落文字不變，所以不會偏；
//!   落在被拿掉的章名裡時移到下一段的開頭。

mod reading;

use std::fs;

use serde_json::Value;

use super::{Replacement, read_json};
use crate::device::layout::book_stem;
use crate::import::text::{Chapter, Line, OPENING, SPLITTER, chapters_to_epub, chars, resplit};
use crate::library::{Listed, Session};
use crate::problem::{Outcome, Problem};
pub use reading::{Block, Source, read};

const EPUB_EXTENSION: &str = ".epub";
const DEFAULT_LANGUAGE: &str = "zh-Hant";
const PART_PREFIX: &str = "第 ";
const PART_SUFFIX: &str = " 部分";

/// 不能或不必重新產生的原因
pub fn skip_reason(source: &Source) -> Option<&'static str> {
    if source.protected {
        Some("有 DRM")
    } else if source.pictures {
        Some("有圖片（重新產生會失去圖片）")
    } else if source.splitter.is_some_and(|splitter| splitter >= SPLITTER) {
        Some("已經是最新的切章節規則")
    } else if source.documents.iter().all(Vec::is_empty) {
        Some("沒有文字")
    } else {
        None
    }
}

/// 是 EPUB（依副檔名）
pub fn is_epub(book: &Listed) -> bool {
    book.file.to_lowercase().ends_with(EPUB_EXTENSION)
}

/// 讀書庫裡的一本 EPUB
pub fn open(session: &Session, book: &Listed) -> Outcome<Source> {
    let path = session.layout.book(&book.file);
    let bytes = fs::read(&path).map_err(|error| Problem::Fatal(format!("讀不到 {}：{error}", path.display())))?;
    read(&bytes).map_err(Problem::Fatal)
}

/// 舊版自己加的章名：Zen 文字 EPUB 的「開頭」與「第 N 部分」
fn generated(source: &Source, block: &Block) -> bool {
    source.splitter.is_some()
        && block.heading
        && (block.text == OPENING
            || block
                .text
                .strip_prefix(PART_PREFIX)
                .and_then(|rest| rest.strip_suffix(PART_SUFFIX))
                .is_some_and(|number| !number.is_empty() && number.chars().all(|character| character.is_ascii_digit())))
}

/// 段落在新舊兩本書裡的開頭（全書第幾個字元）與字數
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Span {
    old: u64,
    new: u64,
    length: u64,
}

/// 新舊位置的對照
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Positions {
    /// 舊書每個 spine 項目的開頭（全書第幾個字元）
    old_starts: Vec<u64>,
    /// 新書每個小檔的開頭
    new_starts: Vec<u64>,
    spans: Vec<Span>,
}

impl Positions {
    /// 舊的 `{chapter, offset}` 換成新的；落在被拿掉的段落（舊章名）裡時是下一段的開頭
    pub fn map(&self, chapter: u64, offset: u64) -> (u64, u64) {
        let start = usize::try_from(chapter).ok().and_then(|index| self.old_starts.get(index)).copied();
        let global = start.unwrap_or_else(|| self.old_starts.last().copied().unwrap_or_default()) + offset;
        let new = self.spans.iter().find(|span| global < span.old + span.length).map_or_else(
            || self.spans.last().map_or(0, |span| span.new + span.length.saturating_sub(1)),
            |span| span.new + global.saturating_sub(span.old),
        );
        let file = self.new_starts.iter().rposition(|file_start| *file_start <= new).unwrap_or_default();
        let file_start = self.new_starts.get(file).copied().unwrap_or_default();
        (u64::try_from(file).unwrap_or_default(), new - file_start)
    }

    /// 進度檔裡的一個位置（`{"type": "text", "chapter": c, "offset": o}`）換成新的；其他型別不動
    fn move_position(&self, position: &mut Value) {
        if position.get("type").and_then(Value::as_str) != Some("text") {
            return;
        }
        let read = |key: &str| position.get(key).and_then(Value::as_u64).unwrap_or_default();
        let (chapter, offset) = self.map(read("chapter"), read("offset"));
        if let Some(object) = position.as_object_mut() {
            object.insert("chapter".to_owned(), Value::from(chapter));
            object.insert("offset".to_owned(), Value::from(offset));
        }
    }

    /// 進度檔（位置、書籤、跳轉標記）換成新書的位置；其他鍵原樣留著
    pub fn move_progress(&self, mut progress: Value) -> Value {
        if let Some(position) = progress.get_mut("position") {
            self.move_position(position);
        }
        for bookmark in progress.get_mut("bookmarks").and_then(Value::as_array_mut).into_iter().flatten() {
            self.move_position(bookmark);
        }
        for jump in progress.get_mut("jumps").and_then(Value::as_array_mut).into_iter().flatten() {
            for key in ["from", "to"] {
                if let Some(position) = jump.get_mut(key) {
                    self.move_position(position);
                }
            }
        }
        progress
    }
}

/// 新書依序的段落（每個小檔：章名在第一個小檔的最前面）
fn new_files(chapters: &[Chapter]) -> Vec<Vec<&str>> {
    chapters
        .iter()
        .flat_map(|chapter| {
            chapter.files.iter().enumerate().map(move |(index, file)| {
                let title = (index == 0).then_some(chapter.title.as_str());
                title.into_iter().chain(file.iter().map(String::as_str)).collect()
            })
        })
        .collect()
}

/// 對照新舊兩本書的段落：切好的段（`found`，記著來自留下來的第幾段第幾個字）依序對到新書文字相同的段落
/// （新書多出來的是新加的章名）
fn positions(source: &Source, kept: &[bool], chapters: &[Chapter], found: &[Line]) -> Positions {
    let mut old_starts = Vec::with_capacity(source.documents.len());
    let mut block_starts = Vec::new();
    let mut total = 0;
    for document in &source.documents {
        old_starts.push(total);
        for block in document {
            block_starts.push(total);
            total += chars(&block.text);
        }
    }
    let kept_starts: Vec<u64> =
        block_starts.iter().zip(kept).filter(|(_, keep)| **keep).map(|(start, _)| *start).collect();
    let mut pieces = found.iter().peekable();
    let mut new_starts = Vec::new();
    let mut spans = Vec::new();
    let mut new_total = 0;
    for file in new_files(chapters) {
        new_starts.push(new_total);
        for text in file {
            let length = chars(text);
            if let Some(piece) = pieces.next_if(|piece| piece.text == text) {
                let start = kept_starts.get(piece.origin).copied().unwrap_or(total);
                let offset = u64::try_from(piece.offset).unwrap_or_default();
                spans.push(Span { old: start + offset, new: new_total, length });
            }
            new_total += length;
        }
    }
    Positions { old_starts, new_starts, spans }
}

/// 重新產生的結果
#[derive(Debug, Clone, PartialEq)]
pub struct Rebuilt {
    pub replacement: Replacement,
    pub old_chapters: usize,
    pub new_chapters: usize,
}

/// 算出重新產生的內容（還沒寫回 Kobo）
pub fn rebuilt(session: &Session, book: &Listed, source: &Source) -> Outcome<Rebuilt> {
    let blocks: Vec<&Block> = source.documents.iter().flatten().collect();
    let kept: Vec<bool> = blocks.iter().map(|block| !generated(source, block)).collect();
    let lines: Vec<(String, bool)> = blocks
        .iter()
        .zip(&kept)
        .filter(|(_, keep)| **keep)
        .map(|(block, _)| (block.text.clone(), block.heading))
        .collect();
    let (chapters, found) = resplit(&lines);
    let title = source.title.clone().unwrap_or_else(|| book_stem(&book.file).to_owned());
    let language = source.language.as_deref().unwrap_or(DEFAULT_LANGUAGE);
    let bytes = chapters_to_epub(&chapters, &title, language)?;
    let map = positions(source, &kept, &chapters, &found);
    let progress = read_json(&session.layout.progress(&book.id))?.map(|progress| map.move_progress(progress));
    let old_chapters = blocks.iter().filter(|block| block.heading).count();
    Ok(Rebuilt {
        replacement: Replacement { book: book.clone(), bytes, progress, ink: None },
        old_chapters,
        new_chapters: chapters.len(),
    })
}

#[cfg(test)]
mod tests;
