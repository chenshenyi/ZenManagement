//! 重畫五線譜的線。掃描時微微歪斜、又存成黑白兩色的樂譜，每條線是一段一段錯開一列的階梯；
//! 拉正後變成鋸齒：有的地方兩段重疊（粗）、有的地方接不上（斷），很難讀。掃描很差的頁面，有的線甚至只剩點點。
//!
//! 1. 暗像素裡水平連續夠長的（`MIN_RUN`）才算「像線」，每列數有多少；
//! 2. 像線的列連成一條帶子；帶子左右的範圍夠寬（`MIN_COVERAGE`）才量：最小平方法找中心（拉正後可能還有一點點斜），
//!    粗細取各欄的中位數；
//! 3. 至少 `MIN_LINES` 條等距排在一起（中間缺一條、間距變兩倍也算）才當成譜表（`groups`），單獨的橫線、文字不會等距成組；
//!    缺的線依間距補上，上下不到五條時、間距外一格有斷斷續續的線也補上；
//! 4. 譜表的每條線在整個譜表的左右範圍逐欄重畫：只有線經過的欄（上下沒有接著音符、符桿）先把線附近擦白，
//!    再在中心畫上固定粗細的黑線（邊緣反鋸齒）。
//!
//! 只動譜線，音符、符桿穿過的地方只補黑不擦白。

mod groups;

use groups::Staff;
#[cfg(test)]
mod tests;

use crate::import::pdf::render::Gray;

/// 比這個暗算墨
const DARK: u8 = 128;
/// 水平連續這麼多比例的寬度才算像線
const MIN_RUN: f64 = 0.025;
/// 一列像線的像素至少這麼多比例的寬度，才可能是線的一部分
const MIN_ROW: f64 = 0.04;
/// 一條線左右的範圍至少這麼多比例的寬度
const MIN_COVERAGE: f64 = 0.3;
/// 整條線的高低差小於這麼多像素時畫成水平
const LEVEL_DRIFT: f64 = 1.5;
/// 重畫前擦白的範圍比線的上下緣多幾個像素
const CLEAR_MARGIN: f64 = 1.0;
/// 直向連續暗像素比線粗多不超過這麼多才算細的橫向筆畫
const THIN_EXTRA: usize = 2;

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

/// 一條線：中心 `center + slope * x`、粗細、左右範圍（含）
#[derive(Debug, Clone, Copy, PartialEq)]
struct Line {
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

    /// 每個暗像素所在的直向連續暗像素是不是不超過 `max_run`（細的橫向筆畫、譜線；不是符桿、符頭）
    fn thin_mask(&self, max_run: usize) -> Vec<bool> {
        let mut mask = vec![false; self.width * self.height];
        for x in 0..self.width {
            let mut y = 0;
            while y < self.height {
                if !self.dark(x, y) {
                    y += 1;
                    continue;
                }
                let start = y;
                while y < self.height && self.dark(x, y) {
                    y += 1;
                }
                if y - start <= max_run {
                    for row in start..y {
                        if let Some(cell) = mask.get_mut(row * self.width + x) {
                            *cell = true;
                        }
                    }
                }
            }
        }
        mask
    }

    /// 每個暗像素所在的水平連續暗像素有多長（亮的是 0）
    fn horizontal_runs(&self) -> Vec<usize> {
        let mut runs = vec![0; self.width * self.height];
        for y in 0..self.height {
            let mut x = 0;
            while x < self.width {
                let start = x;
                while x < self.width && self.dark(x, y) {
                    x += 1;
                }
                if let Some(cells) = runs.get_mut(y * self.width + start..y * self.width + x) {
                    cells.fill(x - start);
                }
                x += usize::from(x == start);
            }
        }
        runs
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

/// 相連（八方向）的暗像素塊：每塊的上下範圍與寬度
struct Blobs {
    labels: Vec<u32>,
    extents: Vec<(usize, usize, usize)>,
}

impl Blobs {
    fn new(page: &Page<'_>) -> Self {
        let (width, height) = (page.width, page.height);
        let mut labels = vec![u32::MAX; width * height];
        let mut extents = Vec::new();
        let mut stack = Vec::new();
        for start in 0..width * height {
            if labels.get(start).is_none_or(|label| *label != u32::MAX)
                || !page.dark(start % width, start.div_euclid(width))
            {
                continue;
            }
            let label = u32::try_from(extents.len()).unwrap_or(u32::MAX - 1);
            let (mut top, mut bottom, mut left, mut right) = (usize::MAX, 0, usize::MAX, 0);
            stack.push(start);
            if let Some(cell) = labels.get_mut(start) {
                *cell = label;
            }
            while let Some(index) = stack.pop() {
                let (x, y) = (index % width, index.div_euclid(width));
                top = top.min(y);
                bottom = bottom.max(y);
                left = left.min(x);
                right = right.max(x);
                for near_y in y.saturating_sub(1)..=(y + 1).min(height - 1) {
                    for near_x in x.saturating_sub(1)..=(x + 1).min(width - 1) {
                        let near = near_y * width + near_x;
                        if page.dark(near_x, near_y) && labels.get(near).is_some_and(|cell| *cell == u32::MAX) {
                            if let Some(cell) = labels.get_mut(near) {
                                *cell = label;
                            }
                            stack.push(near);
                        }
                    }
                }
            }
            extents.push((top, bottom, right + 1 - left));
        }
        Self { labels, extents }
    }

    /// 這個像素所在的塊的上下範圍與寬度（亮的是 None）
    fn extent(&self, index: usize) -> Option<(usize, usize, usize)> {
        let label = usize::try_from(*self.labels.get(index)?).ok()?;
        self.extents.get(label).copied()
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
    Some(Line { center, slope, thickness, left, right })
}

/// 在譜表的左右範圍逐欄重畫一條線
fn redraw(page: &mut Page<'_>, (runs, blobs): (&[usize], &Blobs), staff: &Staff, line: usize) {
    let half = to_f64(staff.thickness) / 2.0;
    let min_run = to_index(staff.spacing(), usize::MAX);
    for x in staff.left..=staff.right.min(page.width - 1) {
        // 線的上下緣（小數）：邊上的像素依蓋到的比例畫灰，沿線每一欄一樣黑
        let center = staff.center(line, x);
        let (upper, lower) = (center - half, center + half);
        let first = to_index(upper.floor(), page.height - 1);
        let last = to_index(lower.ceil() - 1.0, page.height - 1);
        // 擦白的範圍：中心上下多 `CLEAR_MARGIN` 個像素（階梯錯開的部分）。只有線經過的欄才擦：
        // 範圍裡每段直向的暗像素都在範圍內、而且不比線粗多兩個像素（階梯重疊處）；
        // 橫樑、連結線貼著譜線時疊起來比較高，不擦
        let top = to_index(upper.floor() - CLEAR_MARGIN, page.height - 1);
        let bottom = to_index(lower.ceil() + CLEAR_MARGIN - 1.0, page.height - 1);
        let pure = (top..=bottom).filter(|y| page.dark(x, *y)).all(|y| {
            let (run_top, run_bottom) = page.vertical_run(x, y);
            run_top >= top && run_bottom <= bottom && run_bottom - run_top <= staff.thickness + 1
        });
        // 擦白：只有線經過的欄，水平連續至少一格間距的暗像素（譜線錯開的階梯；譜號、升降記號的細筆畫不擦），
        // 以及整塊都在擦白範圍裡、比一格間距短的碎點（斷斷續續的線；掃描斷開的連結線比較長，不擦）
        for y in top..=bottom {
            let index = y * page.width + x;
            let long = pure && runs.get(index).is_some_and(|run| *run >= min_run);
            let speck = blobs.extent(index).is_some_and(|(blob_top, blob_bottom, blob_width)| {
                blob_top >= top && blob_bottom <= bottom && blob_width < min_run
            });
            if long || speck {
                page.set(x, y, u8::MAX);
            }
        }
        for y in first..=last {
            let coverage = (lower.min(to_f64(y) + 1.0) - upper.max(to_f64(y))).clamp(0.0, 1.0);
            let shade = u8::try_from(to_index((1.0 - coverage) * 255.0, 255)).unwrap_or(u8::MAX);
            let current = page.gray.pixels.get(y * page.width + x).copied().unwrap_or(u8::MAX);
            page.set(x, y, current.min(shade));
        }
    }
}

/// 重畫譜線；回傳重畫了幾條
pub fn restore(gray: &mut Gray) -> usize {
    let (width, height) = (usize::from(gray.width), usize::from(gray.height));
    let mut page = Page { gray, width, height };
    let mask = page.line_mask();
    let lines: Vec<Line> =
        bands(&mask, width, height).into_iter().filter_map(|band| measure(&page, &mask, band)).collect();
    let mut thicknesses: Vec<usize> = lines.iter().map(|line| line.thickness).collect();
    thicknesses.sort_unstable();
    let thickness = thicknesses.get(thicknesses.len().div_euclid(2)).copied().unwrap_or(1);
    let thin = page.thin_mask(thickness + THIN_EXTRA);
    let staves = groups::staves(&page, &lines, &thin);
    let runs = page.horizontal_runs();
    let blobs = Blobs::new(&page);
    for staff in &staves {
        for line in &staff.lines {
            redraw(&mut page, (&runs, &blobs), staff, *line);
        }
    }
    staves.iter().map(|staff| staff.lines.len()).sum()
}
