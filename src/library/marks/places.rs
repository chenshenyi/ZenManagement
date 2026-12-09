//! 把 Zen 記的位置寫成看得懂的文字：PDF 是「第 n 頁」；EPUB 是所在章名加上那個位置開頭的一小段字。
//! EPUB 的 `{chapter, offset}` 是 spine 第 `chapter` 份文件裡、各段收合後文字接起來的第 `offset` 個字元
//! （跟「重新產生小說」換算位置用的算法相同）。

use serde_json::Value;

use crate::import::text::chars;
use crate::library::replacing::novel::Source;

/// 片段最多幾個字
const SNIPPET: usize = 14;

/// 描述位置用的書（EPUB 讀不到時只寫第幾份文件、第幾字）
#[derive(Debug, Default)]
pub struct Places {
    pub source: Option<Source>,
}

impl Places {
    #[must_use]
    pub fn describe(&self, position: &Value) -> String {
        let number = |key: &str| position.get(key).and_then(Value::as_u64);
        match position.get("type").and_then(Value::as_str) {
            Some("page") => number("page").map_or_else(unknown, |page| format!("第 {} 頁", page + 1)),
            Some("text") => match (number("chapter"), number("offset")) {
                (Some(chapter), Some(offset)) => self.text(chapter, offset),
                _ => unknown(),
            },
            _ => unknown(),
        }
    }

    fn text(&self, chapter: u64, offset: u64) -> String {
        let plain = || format!("第 {} 份文件第 {} 字", chapter + 1, offset + 1);
        let Some(source) = &self.source else { return plain() };
        let Some(index) = usize::try_from(chapter).ok().filter(|index| *index < source.documents.len()) else {
            return plain();
        };
        let Some((block, skip)) = locate(source, index, offset) else { return plain() };
        let heading = heading_before(source, index, block);
        let text = source.documents.get(index).and_then(|document| document.get(block)).map_or("", |found| &found.text);
        let rest: String = text.chars().skip(skip).collect();
        let mut snippet: String = rest.chars().take(SNIPPET).collect();
        if rest.chars().count() > SNIPPET {
            snippet.push('…');
        }
        match heading {
            Some(title) if title != text => format!("〈{title}〉「{snippet}」"),
            _ => format!("「{snippet}」"),
        }
    }
}

fn unknown() -> String {
    "（看不懂的位置）".to_owned()
}

/// 位置落在第幾段、段內第幾個字；落在段尾的分隔（`chars` 每段多算的 1）時是下一段的開頭，
/// 超過最後一段時是最後一段的開頭
fn locate(source: &Source, document: usize, offset: u64) -> Option<(usize, usize)> {
    let blocks = source.documents.get(document)?;
    let mut start = 0;
    for (index, block) in blocks.iter().enumerate() {
        let length = chars(&block.text);
        if offset < start + length {
            if offset + 1 == start + length && index + 1 < blocks.len() {
                return Some((index + 1, 0));
            }
            return Some((index, usize::try_from(offset - start).ok()?));
        }
        start += length;
    }
    let last = blocks.len().checked_sub(1)?;
    Some((last, 0))
}

/// 這段（含）之前最近的章名，往前面的文件找
fn heading_before(source: &Source, document: usize, block: usize) -> Option<String> {
    let current = source.documents.get(document)?.iter().take(block + 1).rev();
    let earlier = source.documents.iter().take(document).rev().flat_map(|blocks| blocks.iter().rev());
    current.chain(earlier).find(|found| found.heading).map(|found| found.text.clone())
}
