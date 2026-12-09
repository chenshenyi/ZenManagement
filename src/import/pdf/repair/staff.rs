//! 重畫五線譜的線。掃描時微微歪斜、又存成黑白兩色的樂譜，每條線是一段一段錯開一列的階梯；
//! 拉正後變成鋸齒：有的地方兩段重疊（粗）、有的地方接不上（斷），很難讀。
//!
//! 1. 暗像素裡水平連續夠長的（`MIN_RUN`）才算「像線」，每列數有多少；
//! 2. 像線的列連成一條帶子；帶子左右的範圍夠寬（`MIN_COVERAGE`）、而且至少 `MIN_LINES` 條等距排在一起（五線譜），才當成譜線
//!    （單獨的符桿橫樑、文字不會等距成組）；
//! 3. 每條線用最小平方法找中心（拉正後可能還有一點點斜），粗細取各欄的中位數；
//! 4. 逐欄重畫：只有線經過的欄（上下沒有接著音符、符桿）先把帶子擦白；全部欄都在中心畫上固定粗細的黑線；
//!    線中間短的斷口（`MAX_GAP`）補起來。
//!
//! 只動譜線，音符、符桿穿過的地方只補黑不擦白。

use crate::import::pdf::render::Gray;

/// 比這個暗算墨
const DARK: u8 = 128;
/// 水平連續這麼多比例的寬度才算像線
const MIN_RUN: f64 = 0.025;
/// 一列像線的像素至少這麼多比例的寬度，才可能是線的一部分
const MIN_ROW: f64 = 0.04;
/// 一條線左右的範圍至少這麼多比例的寬度
const MIN_COVERAGE: f64 = 0.3;
/// 等距排在一起至少幾條才算譜表
const MIN_LINES: usize = 3;
/// 間距差多少比例內算等距
const SPACING_TOLERANCE: f64 = 0.2;
/// 譜線間距最多是線粗的幾倍
const MAX_SPACING: f64 = 30.0;
/// 整條線的高低差小於這麼多像素時畫成水平
const LEVEL_DRIFT: f64 = 1.5;
/// 線中間補起來的斷口最長幾個像素
const MAX_GAP: usize = 8;

fn to_f64(value: usize) -> f64 {
    f64::from(u32::try_from(value).unwrap_or(u32::MAX))
}

#[expect(
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "先四捨五入並限制範圍"
)]
fn to_index(value: f64, limit: usize) -> usize {
    (value.round().max(0.0) as usize).min(limit)
}

/// 一條線：上下範圍（含）、中心 `center + slope * x`、粗細、左右範圍（含）
#[derive(Debug, Clone, Copy, PartialEq)]
struct Line {
    top: usize,
    bottom: usize,
    center: f64,
    slope: f64,
    thickness: usize,
    left: usize,
    right: usize,
}

struct Page<'a> {
    gray: &'a mut Gray,
    width: usize,
    height: usize,
}

impl Page<'_> {
    fn dark(&self, x: usize, y: usize) -> bool {
        self.gray.pixels.get(y * self.width + x).is_some_and(|pixel| *pixel < DARK)
    }

    fn set(&mut self, x: usize, y: usize, value: u8) {
        if let Some(pixel) = self.gray.pixels.get_mut(y * self.width + x) {
            *pixel = value;
        }
    }

    /// 每個像素是不是在夠長的水平暗線段上
    fn line_mask(&self) -> Vec<bool> {
        let min_run = to_index(to_f64(self.width) * MIN_RUN, self.width).max(8);
        let mut mask = vec![false; self.width * self.height];
        for y in 0..self.height {
            let mut x = 0;
            while x < self.width {
                if !self.dark(x, y) {
                    x += 1;
                    continue;
                }
                let start = x;
                while x < self.width && self.dark(x, y) {
                    x += 1;
                }
                if x - start >= min_run {
                    mask.get_mut(y * self.width + start..y * self.width + x).into_iter().flatten().for_each(|cell| {
                        *cell = true;
                    });
                }
            }
        }
        mask
    }

    /// 某欄從 y 往上下延伸的暗像素範圍
    fn vertical_run(&self, x: usize, y: usize) -> (usize, usize) {
        let (mut top, mut bottom) = (y, y);
        while top > 0 && self.dark(x, top - 1) {
            top -= 1;
        }
        while bottom + 1 < self.height && self.dark(x, bottom + 1) {
            bottom += 1;
        }
        (top, bottom)
    }
}

/// 像線的列連成的帶子：(上, 下)
fn bands(mask: &[bool], width: usize, height: usize) -> Vec<(usize, usize)> {
    let min_row = to_index(to_f64(width) * MIN_ROW, width);
    let counts: Vec<usize> = (0..height)
        .map(|y| mask.get(y * width..(y + 1) * width).map_or(0, |row| row.iter().filter(|cell| **cell).count()))
        .collect();
    let mut found = Vec::new();
    let mut y = 0;
    while y < height {
        if counts.get(y).copied().unwrap_or_default() < min_row {
            y += 1;
            continue;
        }
        let top = y;
        while y < height && counts.get(y).copied().unwrap_or_default() >= min_row {
            y += 1;
        }
        found.push((top, y - 1));
    }
    found
}

/// 帶子裡的線：左右範圍、中心、粗細；範圍不夠寬時是 None
fn measure(page: &Page<'_>, mask: &[bool], (top, bottom): (usize, usize)) -> Option<Line> {
    let width = page.width;
    let columns: Vec<usize> =
        (0..width).filter(|x| (top..=bottom).any(|y| mask.get(y * width + x).copied().unwrap_or_default())).collect();
    let (&left, &right) = (columns.first()?, columns.last()?);
    if to_f64(columns.len()) < to_f64(width) * MIN_COVERAGE {
        return None;
    }
    // 最小平方法：每個像線的像素 (x, y)
    let (mut count, mut sum_x, mut sum_y, mut squares, mut products) = (0.0_f64, 0.0_f64, 0.0_f64, 0.0_f64, 0.0_f64);
    let mut thicknesses = Vec::new();
    for x in &columns {
        let mut column = 0;
        for y in top..=bottom {
            if mask.get(y * width + x).copied().unwrap_or_default() {
                let (column_x, row_y) = (to_f64(*x), to_f64(y));
                count += 1.0;
                sum_x += column_x;
                sum_y += row_y;
                squares = column_x.mul_add(column_x, squares);
                products = column_x.mul_add(row_y, products);
                column += 1;
            }
        }
        thicknesses.push(column);
    }
    thicknesses.sort_unstable();
    let thickness = thicknesses.get(thicknesses.len().div_euclid(2)).copied().unwrap_or(1).max(1);
    let denominator = count.mul_add(squares, -(sum_x * sum_x));
    let mut slope =
        if denominator.abs() < f64::EPSILON { 0.0 } else { count.mul_add(products, -(sum_x * sum_y)) / denominator };
    let mut center = slope.mul_add(-sum_x, sum_y) / count;
    // 整條線的高低差不到 `LEVEL_DRIFT` 個像素：畫成水平（斜一點點的線在像素格上會有一階一階的高低差）
    if (slope * to_f64(right - left)).abs() < LEVEL_DRIFT {
        center = sum_y / count;
        slope = 0.0;
    }
    Some(Line { top, bottom, center, slope, thickness, left, right })
}

/// 只留等距排在一起、至少 `MIN_LINES` 條的線（譜表）
fn staves(lines: &[Line]) -> Vec<Line> {
    let mut kept = Vec::new();
    let mut start = 0;
    while start < lines.len() {
        let mut end = start + 1;
        if let (Some(first), Some(second)) = (lines.get(start), lines.get(start + 1)) {
            let spacing = second.center - first.center;
            if spacing <= MAX_SPACING * to_f64(first.thickness) {
                end += 1;
                while let (Some(last), Some(next)) = (lines.get(end - 1), lines.get(end)) {
                    if ((next.center - last.center) - spacing).abs() > spacing * SPACING_TOLERANCE {
                        break;
                    }
                    end += 1;
                }
            }
        }
        if end - start >= MIN_LINES {
            kept.extend(lines.get(start..end).unwrap_or_default());
            start = end;
        } else {
            start += 1;
        }
    }
    kept
}

/// 重畫一條線
fn redraw(page: &mut Page<'_>, mask: &[bool], line: &Line) {
    let width = page.width;
    let covered: Vec<bool> = (0..width)
        .map(|x| (line.top..=line.bottom).any(|y| mask.get(y * width + x).copied().unwrap_or_default()))
        .collect();
    let mut x = line.left;
    let mut last_covered = line.left;
    while x <= line.right {
        let here = covered.get(x).copied().unwrap_or_default();
        if here {
            last_covered = x;
        } else {
            // 斷口：後面 MAX_GAP 內有線才補
            let resumes =
                (x..=(x + MAX_GAP).min(line.right)).any(|next| covered.get(next).copied().unwrap_or_default());
            if !resumes || x - last_covered > MAX_GAP {
                x += 1;
                continue;
            }
        }
        // 線的上下緣（小數）：邊上的像素依蓋到的比例畫灰，沿線每一欄一樣黑
        let center = line.slope.mul_add(to_f64(x), line.center);
        let (upper, lower) = (center - to_f64(line.thickness) / 2.0, center + to_f64(line.thickness) / 2.0);
        let first = to_index(upper.floor(), page.height - 1);
        let last = to_index(lower.ceil() - 1.0, page.height - 1);
        // 只有線經過的欄：上下的暗像素不超出帶子一個像素
        let pure = (line.top..=line.bottom).filter(|y| page.dark(x, *y)).all(|y| {
            let (top, bottom) = page.vertical_run(x, y);
            top + 1 >= line.top && bottom <= line.bottom + 1
        });
        if pure {
            for y in line.top.saturating_sub(1)..=(line.bottom + 1).min(page.height - 1) {
                page.set(x, y, u8::MAX);
            }
        }
        for y in first..=last {
            let coverage = (lower.min(to_f64(y) + 1.0) - upper.max(to_f64(y))).clamp(0.0, 1.0);
            let shade = to_index((1.0 - coverage) * 255.0, 255);
            let current = page.gray.pixels.get(y * width + x).copied().unwrap_or(u8::MAX);
            page.set(x, y, current.min(u8::try_from(shade).unwrap_or(u8::MAX)));
        }
        x += 1;
    }
}

/// 重畫譜線；回傳重畫了幾條
pub fn restore(gray: &mut Gray) -> usize {
    let (width, height) = (usize::from(gray.width), usize::from(gray.height));
    let mut page = Page { gray, width, height };
    let mask = page.line_mask();
    let lines: Vec<Line> =
        bands(&mask, width, height).into_iter().filter_map(|band| measure(&page, &mask, band)).collect();
    let staff_lines = staves(&lines);
    for line in &staff_lines {
        redraw(&mut page, &mask, line);
    }
    staff_lines.len()
}

#[cfg(test)]
mod tests {
    use core::ops::Range;

    use super::*;

    const WIDTH: usize = 600;
    const HEIGHT: usize = 200;

    fn paint(pixels: &mut [u8], x: usize, rows: Range<usize>) {
        for y in rows {
            pixels[y * WIDTH + x] = 0;
        }
    }

    /// 每欄在 `rows` 裡的墨量（0 白、255 全黑）
    fn ink(gray: &Gray, x: usize, rows: Range<usize>) -> u32 {
        rows.map(|y| u32::from(255 - gray.pixels[y * WIDTH + x])).sum()
    }

    #[test]
    fn a_sawtooth_staff_becomes_even_lines_and_notes_stay() {
        // 五條線，每 50 像素錯開一列、粗細 2／3 交錯（歪斜的黑白掃描拉正後的樣子）
        let mut pixels = vec![u8::MAX; WIDTH * HEIGHT];
        let tops = [50, 62, 74, 86, 98];
        for x in 20_usize..580 {
            let step = x.div_euclid(50) % 2;
            for top in tops {
                paint(&mut pixels, x, top + step..top + 2 + step * 2);
            }
        }
        // 一根符桿穿過譜表，另一條單獨的橫線（不是譜表）
        paint(&mut pixels, 300, 40..115);
        paint(&mut pixels, 301, 40..115);
        for x in 100..500 {
            paint(&mut pixels, x, 150..152);
        }
        let mut gray = Gray { width: u16::try_from(WIDTH).unwrap(), height: u16::try_from(HEIGHT).unwrap(), pixels };
        let lone_before = gray.pixels[150 * WIDTH..152 * WIDTH].to_vec();

        assert_eq!(restore(&mut gray), 5);

        for top in tops {
            let amounts: Vec<u32> =
                (25..575).filter(|x| !(299..=302).contains(x)).map(|x| ink(&gray, x, top - 2..top + 6)).collect();
            let (low, high) = (amounts.iter().min().unwrap(), amounts.iter().max().unwrap());
            assert!(high - low <= 2, "line at {top}: ink per column {low}..{high}");
        }
        // 符桿在譜表外的部分沒被擦
        assert_eq!(gray.pixels[42 * WIDTH + 300], 0);
        assert_eq!(gray.pixels[110 * WIDTH + 301], 0);
        assert_eq!(&gray.pixels[150 * WIDTH..152 * WIDTH], lone_before.as_slice());
    }

    #[test]
    fn a_page_without_staves_is_left_alone() {
        let mut pixels = vec![u8::MAX; WIDTH * HEIGHT];
        for x in 50..550 {
            paint(&mut pixels, x, 60..62);
            paint(&mut pixels, x, 120..122);
        }
        let mut gray = Gray { width: u16::try_from(WIDTH).unwrap(), height: u16::try_from(HEIGHT).unwrap(), pixels };
        let before = gray.pixels.clone();
        assert_eq!(restore(&mut gray), 0);
        assert_eq!(gray.pixels, before);
    }
}
