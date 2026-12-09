//! 拉平紙色：掃描邊緣的陰影、灰底、整片黑的掃描框變白，墨跡不變。
//!
//! 每個位置的紙色：`BLOCK` 像素方塊裡最亮的值，附近（`RADIUS` 格）先取最亮、再取最暗（閉運算）、再平滑；每個像素除以它的紙色。
//! 筆畫、符頭、橫樑都比這個範圍小，附近一定有白紙，相對暗度不變；陰影、大片黑色的附近沒有更亮的紙，就變成白色。

use super::{index, to_byte, to_f64};
use crate::import::pdf::render::Gray;

/// 方塊邊長（像素）
const BLOCK: usize = 8;
/// 找最亮的範圍（方塊數，左右上下各這麼多）
const RADIUS: usize = 3;

/// 每格怎麼合併前後的格子
#[derive(Clone, Copy)]
enum Combine {
    Max,
    Min,
    Mean,
}

/// 一維：每格取前後 `radius` 格內的最大、最小值或平均
fn pass(
    values: &[f64],
    (width, height): (usize, usize),
    radius: usize,
    horizontal: bool,
    combine: Combine,
) -> Vec<f64> {
    let mut out = vec![0.0; values.len()];
    for y in 0..height {
        for x in 0..width {
            let (start, end, at): (usize, usize, Box<dyn Fn(usize) -> usize>) = if horizontal {
                (x.saturating_sub(radius), (x + radius).min(width - 1), Box::new(move |other| y * width + other))
            } else {
                (y.saturating_sub(radius), (y + radius).min(height - 1), Box::new(move |other| other * width + x))
            };
            let window = (start..=end).filter_map(|other| values.get(at(other)).copied());
            let value = match combine {
                Combine::Max => window.fold(0.0, f64::max),
                Combine::Min => window.fold(f64::INFINITY, f64::min),
                Combine::Mean => window.sum::<f64>() / to_f64(end + 1 - start),
            };
            if let Some(cell) = out.get_mut(y * width + x) {
                *cell = value;
            }
        }
    }
    out
}

/// 每個方塊的紙色
fn paper(gray: &Gray) -> (Vec<f64>, usize, usize) {
    let (width, height) = (usize::from(gray.width), usize::from(gray.height));
    let (columns, rows) = (width.div_ceil(BLOCK), height.div_ceil(BLOCK));
    let mut blocks = vec![0.0; columns * rows];
    for y in 0..height {
        for x in 0..width {
            let value = f64::from(gray.pixels.get(index(gray, x, y)).copied().unwrap_or(u8::MAX));
            if let Some(cell) = blocks.get_mut(y.div_euclid(BLOCK) * columns + x.div_euclid(BLOCK)) {
                *cell = f64::max(*cell, value);
            }
        }
    }
    let size = (columns, rows);
    // 先取附近最亮（蓋掉墨跡），再取附近最暗（收回到原本的紙色，陰影的漸層才跟得上），最後平滑
    let both = |values: &[f64], combine| pass(&pass(values, size, RADIUS, true, combine), size, RADIUS, false, combine);
    let closed = both(&both(&blocks, Combine::Max), Combine::Min);
    (both(&closed, Combine::Mean), columns, rows)
}

/// 拉平紙色（大小不變）
pub fn flatten(gray: &mut Gray) {
    let (width, height) = (usize::from(gray.width), usize::from(gray.height));
    let (blocks, columns, rows) = paper(gray);
    let block = to_f64(BLOCK);
    let at = |column: usize, row: usize| {
        blocks.get(row.min(rows - 1) * columns + column.min(columns - 1)).copied().unwrap_or(255.0)
    };
    for y in 0..height {
        // 方塊中心之間雙線性內插
        let row_position = ((to_f64(y) + 0.5) / block - 0.5).max(0.0);
        let row = super::to_bin(row_position.floor()).unsigned_abs();
        let row = usize::try_from(row).unwrap_or(usize::MAX);
        let row_fraction = row_position - row_position.floor();
        for x in 0..width {
            let column_position = ((to_f64(x) + 0.5) / block - 0.5).max(0.0);
            let column = usize::try_from(super::to_bin(column_position.floor()).unsigned_abs()).unwrap_or(usize::MAX);
            let column_fraction = column_position - column_position.floor();
            let top = (at(column + 1, row) - at(column, row)).mul_add(column_fraction, at(column, row));
            let bottom = (at(column + 1, row + 1) - at(column, row + 1)).mul_add(column_fraction, at(column, row + 1));
            let background = (bottom - top).mul_add(row_fraction, top).max(1.0);
            let position = y * width + x;
            if let Some(pixel) = gray.pixels.get_mut(position) {
                *pixel = to_byte(f64::from(*pixel) * 255.0 / background);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shadows_turn_white_and_ink_stays_dark() {
        // 下半頁是越來越暗的陰影（到 120），上下各有一條黑線
        let (width, height) = (300_usize, 300_usize);
        let mut pixels = vec![250_u8; width * height];
        for y in 150..height {
            let shade = u8::try_from(250 - ((y - 150) * 130).div_euclid(150)).unwrap();
            pixels[y * width..(y + 1) * width].fill(shade);
        }
        for x in 50..250 {
            pixels[60 * width + x] = 20;
            pixels[260 * width + x] = 10;
        }
        let mut gray = Gray { width: u16::try_from(width).unwrap(), height: u16::try_from(height).unwrap(), pixels };
        flatten(&mut gray);
        assert!(gray.pixels[200 * width + 150] >= 240, "shadow {}", gray.pixels[200 * width + 150]);
        assert!(gray.pixels[290 * width + 20] >= 220, "shadow {}", gray.pixels[290 * width + 20]);
        assert!(gray.pixels[60 * width + 150] <= 40);
        assert!(gray.pixels[260 * width + 150] <= 40);
    }
}
