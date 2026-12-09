//! 修復掃描的頁面（樂譜、講義）：拉正歪斜、拉開對比、銳利化。全部在灰階點陣上做，不依賴外部工具。
//!
//! - 歪斜角度：把暗像素依「旋轉 θ 後在哪一列」投影成直方圖，五線譜與文字行在拉正時最集中，
//!   取直方圖平方和最大的角度（先每 0.5° 粗找、再每 0.05° 細找，範圍 ±`MAX_SKEW`）。
//! - 對比：最暗的 1% 對到黑、紙色（亮的那一端的 `PAPER_PERCENTILE`）對到白，掃描的灰底與淡掉的線一起變清楚。
//! - 銳利化：unsharp mask（3×3 平均當模糊）。
//! - 紙色：拉平掃描邊緣的陰影與灰底（`background`）。
//! - 五線譜：拉正後重畫成固定粗細的線，斷掉的也補上（`staff`）。

mod background;
pub mod page;
mod staff;

use std::collections::HashMap;

use crate::import::pdf::render::Gray;

/// 最多拉正幾度；超過的多半是故意斜放的頁面，不動
const MAX_SKEW: f64 = 5.0;
/// 比這個角度小就不轉（重新取樣會讓線條變糊一點）
const MIN_SKEW: f64 = 0.05;
/// 估角度用的小圖寬度（像素）
const ESTIMATE_WIDTH: usize = 900;
/// 比這個暗的像素拿來估角度
const INK: u8 = 128;
/// 紙色：亮度排在這個百分位的像素
const PAPER_PERCENTILE: f64 = 0.9;
/// 墨色：亮度排在這個百分位的像素
const INK_PERCENTILE: f64 = 0.01;
/// 銳利化的強度
const SHARPEN: f64 = 0.8;

fn index(gray: &Gray, x: usize, y: usize) -> usize {
    y * usize::from(gray.width) + x
}

fn to_f64(value: usize) -> f64 {
    f64::from(u32::try_from(value).unwrap_or(u32::MAX))
}

#[expect(
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "先四捨五入並限制在 0..=255"
)]
const fn to_byte(value: f64) -> u8 {
    value.round().clamp(0.0, 255.0) as u8
}

#[expect(clippy::as_conversions, clippy::cast_possible_truncation, reason = "直方圖的列號：先限制在 i64 的範圍")]
const fn to_bin(value: f64) -> i64 {
    value.round().clamp(-1e15, 1e15) as i64
}

/// 暗像素的座標（縮小到約 `ESTIMATE_WIDTH` 寬，取樣而不平均：只要位置）
fn ink_points(gray: &Gray) -> Vec<(f64, f64)> {
    let width = usize::from(gray.width);
    let step = width.div_ceil(ESTIMATE_WIDTH).max(1);
    let mut points = Vec::new();
    for y in (0..usize::from(gray.height)).step_by(step) {
        for x in (0..width).step_by(step) {
            if gray.pixels.get(index(gray, x, y)).is_some_and(|pixel| *pixel < INK) {
                points.push((to_f64(x) / to_f64(step), to_f64(y) / to_f64(step)));
            }
        }
    }
    points
}

/// 轉 `degrees` 度後各列的暗像素數的平方和：越集中越大
fn score(points: &[(f64, f64)], degrees: f64) -> f64 {
    let (sin, cos) = degrees.to_radians().sin_cos();
    let mut bins = HashMap::<i64, f64>::new();
    for (x, y) in points {
        *bins.entry(to_bin(y.mul_add(cos, -x * sin))).or_default() += 1.0;
    }
    bins.values().map(|count| count * count).sum()
}

fn best(points: &[(f64, f64)], center: f64, half: f64, step: f64) -> f64 {
    let steps = to_bin(half / step);
    (-steps..=steps)
        .map(|offset| f64::from(i32::try_from(offset).unwrap_or_default()).mul_add(step, center))
        .map(|degrees| (degrees, score(points, degrees)))
        .fold((center, f64::MIN), |found, candidate| if candidate.1 > found.1 { candidate } else { found })
        .0
}

/// 內容順時針歪了幾度（負的是逆時針）；暗像素太少時是 0
pub fn skew(gray: &Gray) -> f64 {
    let points = ink_points(gray);
    if points.len() < 200 {
        return 0.0;
    }
    let coarse = best(&points, 0.0, MAX_SKEW, 0.5);
    best(&points, coarse, 0.5, 0.05)
}

/// 雙線性取樣；超出邊界是白色
fn sample(gray: &Gray, x: f64, y: f64) -> f64 {
    let width = to_f64(usize::from(gray.width));
    let height = to_f64(usize::from(gray.height));
    if x < 0.0 || y < 0.0 || x > width - 1.0 || y > height - 1.0 {
        return 255.0;
    }
    let pixel = |column: f64, row: f64| {
        let (left, top) = (to_bin(column.min(width - 1.0)), to_bin(row.min(height - 1.0)));
        let at = usize::try_from(top).unwrap_or_default() * usize::from(gray.width)
            + usize::try_from(left).unwrap_or_default();
        f64::from(gray.pixels.get(at).copied().unwrap_or(u8::MAX))
    };
    let (x0, y0) = (x.floor(), y.floor());
    let (dx, dy) = (x - x0, y - y0);
    let top = pixel(x0, y0).mul_add(1.0 - dx, pixel(x0 + 1.0, y0) * dx);
    let bottom = pixel(x0, y0 + 1.0).mul_add(1.0 - dx, pixel(x0 + 1.0, y0 + 1.0) * dx);
    top.mul_add(1.0 - dy, bottom * dy)
}

/// 繞中心轉 `degrees` 度（順時針為正），大小不變，轉出來空的地方是白色
pub fn rotate(gray: &Gray, degrees: f64) -> Gray {
    let (sin, cos) = degrees.to_radians().sin_cos();
    let center_x = to_f64(usize::from(gray.width)) / 2.0;
    let center_y = to_f64(usize::from(gray.height)) / 2.0;
    let mut pixels = Vec::with_capacity(gray.pixels.len());
    for y in 0..usize::from(gray.height) {
        for x in 0..usize::from(gray.width) {
            // 輸出的點反轉回原圖的位置
            let (dx, dy) = (to_f64(x) - center_x, to_f64(y) - center_y);
            let source_x = dx.mul_add(cos, dy * sin) + center_x;
            let source_y = dy.mul_add(cos, -dx * sin) + center_y;
            pixels.push(to_byte(sample(gray, source_x, source_y)));
        }
    }
    Gray { width: gray.width, height: gray.height, pixels }
}

/// 拉正：估出來的角度夠大才轉
pub fn straighten(gray: Gray) -> (Gray, f64) {
    let degrees = skew(&gray);
    if degrees.abs() < MIN_SKEW {
        return (gray, 0.0);
    }
    (rotate(&gray, -degrees), degrees)
}

fn percentile(gray: &Gray, ratio: f64) -> u8 {
    let mut histogram = [0_usize; 256];
    for pixel in &gray.pixels {
        if let Some(count) = histogram.get_mut(usize::from(*pixel)) {
            *count += 1;
        }
    }
    let target = to_f64(gray.pixels.len()) * ratio;
    let mut seen = 0.0;
    for (level, count) in histogram.iter().enumerate() {
        seen += to_f64(*count);
        if seen >= target {
            return u8::try_from(level).unwrap_or(u8::MAX);
        }
    }
    u8::MAX
}

/// 拉開對比再銳利化
pub fn clarify(gray: &Gray) -> Gray {
    let ink = f64::from(percentile(gray, INK_PERCENTILE));
    let paper = f64::from(percentile(gray, PAPER_PERCENTILE)).max(ink + 32.0);
    let stretched: Vec<f64> =
        gray.pixels.iter().map(|pixel| ((f64::from(*pixel) - ink) / (paper - ink) * 255.0).clamp(0.0, 255.0)).collect();
    let width = usize::from(gray.width);
    let height = usize::from(gray.height);
    let at = |x: usize, y: usize| stretched.get(y * width + x).copied().unwrap_or(255.0);
    let mut pixels = Vec::with_capacity(stretched.len());
    for y in 0..height {
        for x in 0..width {
            let mut sum = 0.0;
            for (nx, ny) in [(x.saturating_sub(1), y), (x, y), ((x + 1).min(width - 1), y)]
                .into_iter()
                .flat_map(|(nx, ny)| [(nx, ny.saturating_sub(1)), (nx, ny), (nx, (ny + 1).min(height - 1))])
            {
                sum += at(nx, ny);
            }
            let value = at(x, y);
            pixels.push(to_byte(SHARPEN.mul_add(value - sum / 9.0, value)));
        }
    }
    Gray { width: gray.width, height: gray.height, pixels }
}

/// 縮放（縮小時取區域平均，放大時雙線性）
pub fn resize(gray: &Gray, (width, height): (u16, u16)) -> Gray {
    let x_scale = to_f64(usize::from(gray.width)) / f64::from(width.max(1));
    let y_scale = to_f64(usize::from(gray.height)) / f64::from(height.max(1));
    let mut pixels = Vec::with_capacity(usize::from(width) * usize::from(height));
    for y in 0..usize::from(height) {
        for x in 0..usize::from(width) {
            let (left, top) = (to_f64(x) * x_scale, to_f64(y) * y_scale);
            if x_scale <= 1.0 && y_scale <= 1.0 {
                pixels.push(to_byte(sample(gray, left, top)));
                continue;
            }
            let (x0, y0) = (to_bin(left.floor()), to_bin(top.floor()));
            let (x1, y1) = (to_bin((left + x_scale).ceil()).max(x0 + 1), to_bin((top + y_scale).ceil()).max(y0 + 1));
            let (mut sum, mut count) = (0.0, 0.0);
            for sy in y0..y1.min(i64::from(gray.height)) {
                for sx in x0..x1.min(i64::from(gray.width)) {
                    let at = usize::try_from(sy * i64::from(gray.width) + sx).unwrap_or_default();
                    sum += f64::from(gray.pixels.get(at).copied().unwrap_or(u8::MAX));
                    count += 1.0;
                }
            }
            pixels.push(to_byte(if count > 0.0 { sum / count } else { 255.0 }));
        }
    }
    Gray { width, height, pixels }
}

/// 裁出 (x0, y0, x1, y1) 的範圍（像素，右、下不含）
pub fn crop(gray: &Gray, (x0, y0, x1, y1): (usize, usize, usize, usize)) -> Gray {
    let width = usize::from(gray.width);
    let mut pixels = Vec::with_capacity((x1 - x0) * (y1 - y0));
    for row in gray.pixels.chunks(width.max(1)).skip(y0).take(y1 - y0) {
        pixels.extend_from_slice(row.get(x0..x1).unwrap_or_default());
    }
    Gray {
        width: u16::try_from(x1 - x0).unwrap_or(u16::MAX),
        height: u16::try_from(y1 - y0).unwrap_or(u16::MAX),
        pixels,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 白底上畫幾組「五線譜」：每組 5 條相距 12 像素的線，整張轉 `degrees` 度
    fn staves(degrees: f64) -> Gray {
        let (width, height) = (1200_u16, 1600_u16);
        let mut pixels = vec![255_u8; usize::from(width) * usize::from(height)];
        for group in 0..6 {
            for line in 0..5 {
                let y = 200 + group * 220 + line * 12;
                for x in 100..1100 {
                    for thick in 0..2 {
                        pixels[(y + thick) * usize::from(width) + x] = 0;
                    }
                }
            }
        }
        rotate(&Gray { width, height, pixels }, degrees)
    }

    #[test]
    fn skew_is_found_and_straightened() {
        for degrees in [-2.3, 0.0, 1.2, 3.7] {
            let found = skew(&staves(degrees));
            assert!((found - degrees).abs() <= 0.1, "轉了 {degrees}°，找到 {found}°");
        }
        let (straight, degrees) = straighten(staves(2.0));
        assert!((degrees - 2.0).abs() <= 0.1);
        assert!(skew(&straight).abs() <= 0.1, "拉正後是平的");
    }

    #[test]
    fn contrast_is_stretched_and_edges_sharpened() {
        // 灰底（200）上的淡線（120）：拉開後底是白、線更黑
        let mut pixels = vec![200_u8; 50 * 50];
        for x in 0..50 {
            pixels[25 * 50 + x] = 120;
        }
        let clear = clarify(&Gray { width: 50, height: 50, pixels });
        assert_eq!(clear.pixels[5 * 50 + 5], 255, "紙變白");
        assert!(clear.pixels[25 * 50 + 25] < 30, "線變黑：{}", clear.pixels[25 * 50 + 25]);
    }

    #[test]
    fn resize_and_crop_keep_the_picture() {
        let page = staves(0.0);
        let small = resize(&page, (600, 800));
        assert_eq!((small.width, small.height), (600, 800));
        assert!(small.pixels[100 * 600 + 300] < 128, "第一條線還在（原本在第 200 列）");
        let part = crop(&page, (100, 200, 1100, 260));
        assert_eq!((part.width, part.height), (1000, 60));
        assert_eq!(part.pixels[0], 0);
    }
}
