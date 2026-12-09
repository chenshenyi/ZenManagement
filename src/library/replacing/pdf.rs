//! 修復已在書庫裡的 PDF（`repair-pdf`／書庫頁「修復掃描」）：每頁拉正、裁白邊、拉開對比、銳利化，
//! 頁數不變，所以閱讀進度、書籤、跳轉標記原樣沿用；筆跡依每頁的轉動與裁切換算到新頁面上的同一個位置。

use std::fs;

use serde_json::Value;

use super::{Replacement, read_json};
use crate::import::pdf::{OptimizedPdf, Placement, repair_pdf_bytes};
use crate::library::{Listed, Session};
use crate::problem::{Outcome, Problem};

const PDF_EXTENSION: &str = ".pdf";

/// 是 PDF（依副檔名，跟 Zen 一樣）
pub fn is_pdf(book: &Listed) -> bool {
    book.file.to_lowercase().ends_with(PDF_EXTENSION)
}

/// 算出修復後的內容（還沒寫回 Kobo）
pub fn repaired(session: &Session, book: &Listed) -> Outcome<(Replacement, OptimizedPdf)> {
    if !is_pdf(book) {
        return Err(Problem::Usage(format!("{} 不是 PDF，不能修復掃描", book.file)));
    }
    let path = session.layout.book(&book.file);
    let bytes = fs::read(&path).map_err(|error| Problem::Fatal(format!("讀不到 {}：{error}", path.display())))?;
    let (output, optimized, placements) = repair_pdf_bytes(bytes, &path)?;
    let ink = read_json(&session.layout.ink(&book.id))?.map(|ink| moved_ink(ink, &placements));
    Ok((Replacement { book: book.clone(), bytes: output, progress: None, ink }, optimized))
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
    fn strokes_on_pages_that_do_not_exist_stay_as_they_are() {
        let ink = json!({"pages": {"5": [{"width": 0.004, "points": [[0.5, 0.5]]}]}});
        assert_eq!(moved_ink(ink.clone(), &[]), ink);
    }
}
