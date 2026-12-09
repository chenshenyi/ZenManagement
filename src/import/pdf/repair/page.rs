//! 修復一頁：整頁畫大、拉正、找內容裁切、縮到螢幕大小、拉開對比並銳利化。
//! 同時記下這頁怎麼變的（[`Placement`]），已在 Kobo 上的書修復時用來把筆跡搬到新頁面上的同一個位置。

use hayro::RenderCache;
use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::page::Page;
use hayro::kurbo::Rect;

use super::{background, clarify, crop, resize, staff, straighten};
use crate::import::pdf::geometry::round_to;
use crate::import::pdf::output_pixels;
use crate::import::pdf::render::{Gray, content_pixels, page_size, render_region};
use crate::import::pdf::writing::{EncodedImage, OutputPage};

/// 先畫成長邊這麼多像素再處理（比螢幕大，縮小時線條才細）
const LONG_SIDE: f64 = 2880.0;
/// 找內容範圍用的小圖長邊
const SCAN_SIDE: f64 = 480.0;
/// 內容四周留的空白：寬、高較短者的比例
const MARGIN: f64 = 0.02;

fn to_f64(value: usize) -> f64 {
    f64::from(u32::try_from(value).unwrap_or(u32::MAX))
}

/// 原頁面到修復後頁面的對應：原頁面畫成 `pixels` 大，繞中心轉 `degrees` 度，再裁出 `bounds`（像素）
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    pub pixels: (f64, f64),
    pub degrees: f64,
    pub bounds: (f64, f64, f64, f64),
}

impl Placement {
    /// 原頁面上的位置（寬、高的比例，左上角是 0）在修復後頁面上的位置（同樣是比例）
    pub fn map(&self, (x, y): (f64, f64)) -> (f64, f64) {
        let (width, height) = self.pixels;
        let (center_x, center_y) = (width / 2.0, height / 2.0);
        let (dx, dy) = (x.mul_add(width, -center_x), y.mul_add(height, -center_y));
        let (sin, cos) = self.degrees.to_radians().sin_cos();
        let rotated_x = dx.mul_add(cos, -dy * sin) + center_x;
        let rotated_y = dx.mul_add(sin, dy * cos) + center_y;
        let (left, top, right, bottom) = self.bounds;
        ((rotated_x - left) / (right - left), (rotated_y - top) / (bottom - top))
    }

    /// 原頁面寬度的比例（筆畫粗細）換成修復後頁面寬度的比例
    pub fn width(&self, ratio: f64) -> f64 {
        let (left, _, right, _) = self.bounds;
        ratio * self.pixels.0 / (right - left)
    }
}

/// 修復一頁；回傳寫進輸出檔的頁與對應
pub fn repaired_page<'a>(
    index: usize,
    page: &'a Page<'a>,
    cache: &RenderCache<'a>,
    settings: &InterpreterSettings,
) -> (OutputPage, Placement) {
    let (width, height) = page_size(page);
    let scale = LONG_SIDE / width.max(height).max(1.0);
    let size = (round_to(width * scale, u16::MAX).max(1), round_to(height * scale, u16::MAX).max(1));
    let (mut straight, skew) =
        straighten(render_region(page, cache, settings, Rect::new(0.0, 0.0, width, height), size));
    // 掃描時微微歪斜的黑白樂譜，拉正後譜線是一段段錯開的鋸齒：重畫成粗細一致的線
    // 裁切範圍在重畫之前算：頁面的幾何只由拉正與裁切決定，從原檔重新修復時跟上次一樣（筆跡不用再換算）
    let (x0, y0, x1, y1) = content_bounds(&straight);
    // 掃描邊緣的陰影、灰底變白（裁切範圍不變）
    background::flatten(&mut straight);
    staff::restore(&mut straight);
    let cropped = crop(&straight, (x0, y0, x1, y1));
    let pixels = output_pixels(f64::from(cropped.width), f64::from(cropped.height));
    let image = EncodedImage::encode(&clarify(&resize(&cropped, pixels)));
    let (x_scale, y_scale) = (f64::from(size.0) / width.max(1.0), f64::from(size.1) / height.max(1.0));
    // 頁面對應記拉正前、大約的範圍（裁切框直接換回頁面座標）
    let source_box = Rect::new(to_f64(x0) / x_scale, to_f64(y0) / y_scale, to_f64(x1) / x_scale, to_f64(y1) / y_scale);
    let placement = Placement {
        pixels: (f64::from(size.0), f64::from(size.1)),
        degrees: -skew,
        bounds: (to_f64(x0), to_f64(y0), to_f64(x1), to_f64(y1)),
    };
    (OutputPage { source_page: index, source_box, image }, placement)
}

/// 拉正後的內容範圍（像素，右、下不含）：在小圖上找（略過雜點），四周留一點空白；整頁空白時是整頁
fn content_bounds(gray: &Gray) -> (usize, usize, usize, usize) {
    let (width, height) = (usize::from(gray.width), usize::from(gray.height));
    let factor = (f64::from(gray.width.max(gray.height).max(1)) / SCAN_SIDE).max(1.0);
    let small_size = (
        round_to(f64::from(gray.width) / factor, u16::MAX).max(1),
        round_to(f64::from(gray.height) / factor, u16::MAX).max(1),
    );
    let small = resize(gray, small_size);
    let Some((x0, y0, x1, y1)) = content_pixels(&small) else { return (0, 0, width, height) };
    let x_scale = f64::from(gray.width) / f64::from(small.width);
    let y_scale = f64::from(gray.height) / f64::from(small.height);
    let margin = f64::from(gray.width.min(gray.height)) * MARGIN;
    let to = |value: usize, scale: f64, offset: f64, limit: usize| {
        usize::from(round_to(to_f64(value).mul_add(scale, offset), u16::MAX)).min(limit)
    };
    let (left, top) = (to(x0, x_scale, -margin, width), to(y0, y_scale, -margin, height));
    let (right, bottom) = (to(x1, x_scale, margin, width), to(y1, y_scale, margin, height));
    if left < right && top < bottom { (left, top, right, bottom) } else { (0, 0, width, height) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::import::pdf::repair::rotate;

    #[test]
    fn a_placement_follows_a_dark_dot_through_rotation_and_crop() {
        // 白底上一個黑點，轉 3 度後找它的新位置，跟 Placement 算的比
        let (width, height) = (400_u16, 300_u16);
        let mut pixels = vec![255_u8; usize::from(width) * usize::from(height)];
        let (dot_x, dot_y) = (300_usize, 80_usize);
        for y in dot_y - 2..=dot_y + 2 {
            for x in dot_x - 2..=dot_x + 2 {
                pixels[y * usize::from(width) + x] = 0;
            }
        }
        let rotated = rotate(&Gray { width, height, pixels }, 3.0);
        let darkest = rotated.pixels.iter().enumerate().min_by_key(|(_, pixel)| **pixel).unwrap().0;
        let (found_x, found_y) = (to_f64(darkest % usize::from(width)), to_f64(darkest.div_euclid(usize::from(width))));
        let placement = Placement {
            pixels: (f64::from(width), f64::from(height)),
            degrees: 3.0,
            bounds: (50.0, 20.0, 350.0, 270.0),
        };
        let (x, y) = placement.map((to_f64(dot_x) / f64::from(width), to_f64(dot_y) / f64::from(height)));
        assert!((x.mul_add(300.0, 50.0) - found_x).abs() < 2.0, "x {x} vs {found_x}");
        assert!((y.mul_add(250.0, 20.0) - found_y).abs() < 2.0, "y {y} vs {found_y}");
        assert!((placement.width(0.01) - 0.01 * 400.0 / 300.0).abs() < 1e-9);
    }
}
