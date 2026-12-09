//! 修復已在書庫裡的 PDF（`repair-pdf`／書庫頁「修復掃描」）：每頁拉正、裁白邊、拉開對比、銳利化，
//! 頁數不變，所以閱讀進度、書籤、跳轉標記原樣沿用；筆跡依每頁的轉動與裁切換算到新頁面上的同一個位置。
//!
//! 已經修復過的書再修復時不疊加處理（再銳利化一次會出現白邊與殘影）：書檔記著來源的 SHA-256（`/SourceSHA256`），
//! 電腦的書檔備份裡有那個檔時改從它開始修，而且每頁的對應（`/KoboManagementSource` 的 `/Box`）跟目前的檔一樣時，
//! 筆跡原樣沿用；對應不一樣時照舊修目前的檔。

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

use super::{Replacement, backups_root, read_json};
use crate::device::database::digest;
use crate::import::pdf::{OptimizedPdf, Placement, repair_pdf_bytes};
use crate::library::{Listed, Session};
use crate::paths::Local;
use crate::problem::hex;
use crate::problem::{Outcome, Problem};

const PDF_EXTENSION: &str = ".pdf";
const SOURCE_KEY: &[u8] = b"/SourceSHA256 (";
const BOX_KEY: &[u8] = b"/Box [";
const SHA256_HEX: usize = 64;

/// 是 PDF（依副檔名，跟 Zen 一樣）
pub fn is_pdf(book: &Listed) -> bool {
    book.file.to_lowercase().ends_with(PDF_EXTENSION)
}

/// 這個工具寫出的 PDF 記的來源 SHA-256
fn source_sha256(bytes: &[u8]) -> Option<String> {
    let start = bytes.windows(SOURCE_KEY.len()).position(|window| window == SOURCE_KEY)? + SOURCE_KEY.len();
    let hex = bytes.get(start..start + SHA256_HEX)?;
    hex.iter().all(u8::is_ascii_hexdigit).then(|| String::from_utf8_lossy(hex).into_owned())
}

/// 每頁的對應範圍（`/Box [...]` 的原文，依頁序）
fn source_boxes(bytes: &[u8]) -> Vec<&[u8]> {
    let mut boxes = Vec::new();
    let mut rest = bytes;
    while let Some(start) = rest.windows(BOX_KEY.len()).position(|window| window == BOX_KEY) {
        let after = rest.get(start + BOX_KEY.len()..).unwrap_or_default();
        let Some(end) = after.iter().position(|byte| *byte == b']') else { break };
        boxes.push(after.get(..end).unwrap_or_default());
        rest = after.get(end..).unwrap_or_default();
    }
    boxes
}

/// 電腦的書檔備份裡內容的 SHA-256 是 `sha256` 的 PDF
fn find_backup(root: &Path, sha256: &str) -> Option<PathBuf> {
    let mut pending = vec![root.to_path_buf()];
    while let Some(directory) = pending.pop() {
        for entry in fs::read_dir(&directory).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                pending.push(path);
            } else if path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("pdf"))
                && digest(&path).is_ok_and(|found| hex(&found) == sha256)
            {
                return Some(path);
            }
        }
    }
    None
}

/// 修復的結果與用了哪個檔當來源（電腦上的原檔時是它的路徑）
pub struct Repaired {
    pub replacement: Replacement,
    pub optimized: OptimizedPdf,
    pub original: Option<PathBuf>,
}

/// 從電腦上的原檔重新修復：每頁的對應跟目前的檔一樣時才用（筆跡原樣沿用）
fn from_original(current: &[u8], local: &Local) -> Outcome<Option<(PathBuf, Vec<u8>, OptimizedPdf)>> {
    let Some(original) = source_sha256(current).and_then(|sha256| find_backup(&backups_root(local), &sha256)) else {
        return Ok(None);
    };
    let bytes =
        fs::read(&original).map_err(|error| Problem::Fatal(format!("讀不到 {}：{error}", original.display())))?;
    let (output, optimized, _) = repair_pdf_bytes(bytes, &original)?;
    Ok((source_boxes(&output) == source_boxes(current)).then_some((original, output, optimized)))
}

/// 算出修復後的內容（還沒寫回 Kobo）
pub fn repaired(session: &Session, book: &Listed, local: &Local) -> Outcome<Repaired> {
    if !is_pdf(book) {
        return Err(Problem::Usage(format!("{} 不是 PDF，不能修復掃描", book.file)));
    }
    let path = session.layout.book(&book.file);
    let bytes = fs::read(&path).map_err(|error| Problem::Fatal(format!("讀不到 {}：{error}", path.display())))?;
    if let Some((original, output, optimized)) = from_original(&bytes, local)? {
        let replacement = Replacement { book: book.clone(), bytes: output, progress: None, ink: None };
        return Ok(Repaired { replacement, optimized, original: Some(original) });
    }
    let (output, optimized, placements) = repair_pdf_bytes(bytes, &path)?;
    let ink = read_json(&session.layout.ink(&book.id))?.map(|ink| moved_ink(ink, &placements));
    let replacement = Replacement { book: book.clone(), bytes: output, progress: None, ink };
    Ok(Repaired { replacement, optimized, original: None })
}

/// 筆跡（`{"pages": {"0": [{"width": w, "points": [[x, y], …]}]}}`）換算到修復後的頁面；其他鍵原樣留著
pub fn moved_ink(mut ink: Value, placements: &[Placement]) -> Value {
    let Some(pages) = ink.get_mut("pages").and_then(Value::as_object_mut) else { return ink };
    for (page, strokes) in pages {
        let Some(placement) = page.parse::<usize>().ok().and_then(|index| placements.get(index)) else { continue };
        for stroke in strokes.as_array_mut().into_iter().flatten() {
            if let Some(width) = stroke.get_mut("width")
                && let Some(ratio) = width.as_f64()
            {
                *width = Value::from(placement.width(ratio));
            }
            for point in stroke.get_mut("points").and_then(Value::as_array_mut).into_iter().flatten() {
                if let Some([x, y]) = point.as_array().map(Vec::as_slice)
                    && let (Some(x), Some(y)) = (x.as_f64(), y.as_f64())
                {
                    let (x, y) = placement.map((x, y));
                    *point = Value::from(vec![x, y]);
                }
            }
        }
    }
    ink
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn ink_moves_with_the_crop_and_keeps_unknown_keys() {
        // 沒有轉動，裁掉左邊與上面各 100 像素（頁面 1000×2000，裁成 800×1600）
        let placement = Placement { pixels: (1000.0, 2000.0), degrees: 0.0, bounds: (100.0, 100.0, 900.0, 1700.0) };
        let ink =
            json!({"pages": {"0": [{"width": 0.004, "points": [[0.5, 0.5], [0.1, 0.05]], "color": 1}]}, "version": 1});
        let moved = moved_ink(ink, &[placement]);
        let stroke = &moved["pages"]["0"][0];
        assert!((stroke["width"].as_f64().unwrap() - 0.005).abs() < 1e-9);
        assert!((stroke["points"][0][0].as_f64().unwrap() - 0.5).abs() < 1e-9);
        assert!((stroke["points"][0][1].as_f64().unwrap() - 0.5625).abs() < 1e-9);
        assert!(stroke["points"][1][0].as_f64().unwrap().abs() < 1e-9);
        assert_eq!(stroke["color"], 1);
        assert_eq!(moved["version"], 1);
    }

    #[test]
    fn the_source_hash_and_page_boxes_are_read_from_a_repaired_pdf() {
        let sha = "ab".repeat(32);
        let bytes = format!(
            "%PDF-1.7\n1 0 obj << /SourceSHA256 ({sha}) >>\n2 0 obj << /Box [0 0.1 1 0.9] >>\n3 0 obj << /Box [0.05 0 0.95 1] >>"
        );
        assert_eq!(source_sha256(bytes.as_bytes()), Some(sha));
        assert_eq!(source_boxes(bytes.as_bytes()), vec![b"0 0.1 1 0.9".as_slice(), b"0.05 0 0.95 1".as_slice()]);
        assert_eq!(source_sha256(b"/SourceSHA256 (not-a-hash)"), None);
    }

    #[test]
    fn the_original_is_found_by_its_hash_in_any_dated_folder() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("2026-01-02");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("other.pdf"), b"other").unwrap();
        fs::write(folder.join("score.pdf"), b"original").unwrap();
        let sha = hex(&digest(&folder.join("score.pdf")).unwrap());
        assert_eq!(find_backup(root.path(), &sha), Some(folder.join("score.pdf")));
        assert_eq!(find_backup(root.path(), &"0".repeat(64)), None);
    }

    #[test]
    fn strokes_on_pages_that_do_not_exist_stay_as_they_are() {
        let ink = json!({"pages": {"5": [{"width": 0.004, "points": [[0.5, 0.5]]}]}});
        assert_eq!(moved_ink(ink.clone(), &[]), ink);
    }
}
