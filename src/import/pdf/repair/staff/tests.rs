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

#[test]
fn dotted_lines_of_a_staff_are_drawn_whole() {
    // 第 3、5 條只剩斷斷續續的點（6 像素黑、6 像素白），其他三條完整
    let mut pixels = vec![u8::MAX; WIDTH * HEIGHT];
    let tops = [50, 62, 74, 86, 98];
    for x in 20_usize..580 {
        for (line, top) in tops.into_iter().enumerate() {
            if line % 2 == 0 && line > 0 && x.div_euclid(6) % 2 == 1 {
                continue;
            }
            paint(&mut pixels, x, top..top + 2);
        }
    }
    let mut gray = Gray { width: u16::try_from(WIDTH).unwrap(), height: u16::try_from(HEIGHT).unwrap(), pixels };

    assert_eq!(restore(&mut gray), 5);

    for top in tops {
        let thinnest = (25..575).map(|x| ink(&gray, x, top - 2..top + 4)).min().unwrap();
        assert!(thinnest >= 400, "line at {top} has a gap (ink {thinnest})");
    }
}
