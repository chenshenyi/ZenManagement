//! 螢幕保護圖的轉檔：讀 PNG、JPEG，轉成灰階（透明的部分貼在白底上），等比例縮到放得進 Sage 的螢幕（1440×1920），
//! 寫成 8 位元灰階 PNG。比螢幕小的不放大（Zen 畫的時候自己放大）；Zen 休眠時直接解碼，不用再縮。

use std::io::Cursor;

use png::{BitDepth, ColorType, Decoder, Encoder, Transformations};
use zune_jpeg::JpegDecoder;
use zune_jpeg::zune_core::bytestream::ZCursor;
use zune_jpeg::zune_core::colorspace::ColorSpace;
use zune_jpeg::zune_core::options::DecoderOptions;

/// Sage 的螢幕（直式）
pub const SCREEN: (usize, usize) = (1440, 1920);
/// 解碼的上限（像素邊長），擋掉損壞或過大的圖
const MAX_SIDE: usize = 16384;
const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";

/// 灰階圖：每個像素一個位元組，一列接一列
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gray {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
}

/// 亮度（ITU-R BT.601 的整數近似）
fn luma(red: u8, green: u8, blue: u8) -> u8 {
    let sum = u32::from(red) * 77 + u32::from(green) * 150 + u32::from(blue) * 29;
    u8::try_from(sum >> 8).unwrap_or(u8::MAX)
}

/// 貼在白底上
fn over_white(gray: u8, alpha: u8) -> u8 {
    let (gray, alpha) = (u32::from(gray), u32::from(alpha));
    u8::try_from((gray * alpha + 255 * (255 - alpha) + 127).div_euclid(255)).unwrap_or(u8::MAX)
}

fn sized(width: usize, height: usize, pixels: Vec<u8>) -> Result<Gray, String> {
    if width == 0 || height == 0 || width > MAX_SIDE || height > MAX_SIDE || pixels.len() != width * height {
        return Err(format!("圖的大小不對（{width}×{height}）"));
    }
    Ok(Gray { width, height, pixels })
}

fn decode_png(bytes: &[u8]) -> Result<Gray, String> {
    let mut decoder = Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(Transformations::EXPAND | Transformations::STRIP_16);
    let mut reader = decoder.read_info().map_err(|error| format!("PNG 讀不了：{error}"))?;
    let size = reader.output_buffer_size().ok_or("PNG 太大")?;
    let mut buffer = vec![0; size];
    let info = reader.next_frame(&mut buffer).map_err(|error| format!("PNG 讀不了：{error}"))?;
    let data = buffer.get(..info.buffer_size()).ok_or("PNG 不完整")?;
    let pixels: Vec<u8> = match info.color_type {
        ColorType::Grayscale => data.to_vec(),
        ColorType::GrayscaleAlpha => {
            data.as_chunks::<2>().0.iter().map(|[gray, alpha]| over_white(*gray, *alpha)).collect()
        }
        ColorType::Rgb => data.as_chunks::<3>().0.iter().map(|[red, green, blue]| luma(*red, *green, *blue)).collect(),
        ColorType::Rgba => data
            .as_chunks::<4>()
            .0
            .iter()
            .map(|[red, green, blue, alpha]| over_white(luma(*red, *green, *blue), *alpha))
            .collect(),
        ColorType::Indexed => return Err("不支援這種 PNG（調色盤）".to_owned()),
    };
    let width = usize::try_from(info.width).map_err(|error| error.to_string())?;
    let height = usize::try_from(info.height).map_err(|error| error.to_string())?;
    sized(width, height, pixels)
}

fn decode_jpeg(bytes: &[u8]) -> Result<Gray, String> {
    let options = DecoderOptions::default()
        .jpeg_set_out_colorspace(ColorSpace::Luma)
        .set_max_width(MAX_SIDE)
        .set_max_height(MAX_SIDE);
    let mut decoder = JpegDecoder::new_with_options(ZCursor::new(bytes), options);
    let pixels = decoder.decode().map_err(|error| format!("JPEG 讀不了：{error}"))?;
    let (width, height) = decoder.dimensions().ok_or("JPEG 讀不了大小")?;
    sized(width, height, pixels)
}

/// 讀 PNG 或 JPEG（看檔頭，不看副檔名）
pub fn decode(bytes: &[u8]) -> Result<Gray, String> {
    if bytes.starts_with(PNG_SIGNATURE) {
        decode_png(bytes)
    } else if bytes.starts_with(&[0xFF, 0xD8]) {
        decode_jpeg(bytes)
    } else {
        Err("不是 PNG 或 JPEG".to_owned())
    }
}

/// 等比例放得進 `screen` 的大小；本來就放得進時不變
pub fn fitted((width, height): (usize, usize), (screen_width, screen_height): (usize, usize)) -> (usize, usize) {
    if width <= screen_width && height <= screen_height {
        return (width, height);
    }
    if width * screen_height >= height * screen_width {
        (screen_width, (height * screen_width).div_ceil(width).clamp(1, screen_height))
    } else {
        ((width * screen_height).div_ceil(height).clamp(1, screen_width), screen_height)
    }
}

/// 縮小：每個新像素是它蓋到的原圖像素的平均
pub fn shrink(image: &Gray, (width, height): (usize, usize)) -> Gray {
    if (width, height) == (image.width, image.height) {
        return image.clone();
    }
    let span = |index: usize, target: usize, source: usize| {
        let start = (index * source).div_euclid(target);
        (start, ((index + 1) * source).div_euclid(target).max(start + 1))
    };
    let mut pixels = Vec::with_capacity(width * height);
    for y in 0..height {
        let (top, bottom) = span(y, height, image.height);
        for x in 0..width {
            let (left, right) = span(x, width, image.width);
            let sum: usize = (top..bottom)
                .filter_map(|row| image.pixels.get(row * image.width + left..row * image.width + right))
                .flatten()
                .map(|pixel| usize::from(*pixel))
                .sum();
            let count = (bottom - top) * (right - left);
            pixels.push(u8::try_from((sum + count.div_euclid(2)).div_euclid(count)).unwrap_or(u8::MAX));
        }
    }
    Gray { width, height, pixels }
}

/// 寫成 8 位元灰階 PNG
pub fn encode(image: &Gray) -> Result<Vec<u8>, String> {
    let mut output = Vec::new();
    let width = u32::try_from(image.width).map_err(|error| error.to_string())?;
    let height = u32::try_from(image.height).map_err(|error| error.to_string())?;
    let mut encoder = Encoder::new(&mut output, width, height);
    encoder.set_color(ColorType::Grayscale);
    encoder.set_depth(BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(|error| error.to_string())?;
    writer.write_image_data(&image.pixels).map_err(|error| error.to_string())?;
    writer.finish().map_err(|error| error.to_string())?;
    Ok(output)
}

/// 整個轉檔：讀進來、縮到放得進螢幕、寫成灰階 PNG
pub fn convert(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let image = decode(bytes)?;
    encode(&shrink(&image, fitted((image.width, image.height), SCREEN)))
}
