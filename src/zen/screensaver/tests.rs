//! 螢幕保護圖：轉檔（灰階、縮進螢幕）、加入不覆蓋同名、移除先搬回電腦。

use std::fs;

use png::{BitDepth, ColorType, Encoder};

use super::picture::{SCREEN, convert, decode, fitted, shrink};
use super::*;

fn png(width: u32, height: u32, color: ColorType, data: &[u8]) -> Vec<u8> {
    let mut output = Vec::new();
    let mut encoder = Encoder::new(&mut output, width, height);
    encoder.set_color(color);
    encoder.set_depth(BitDepth::Eight);
    encoder.write_header().unwrap().write_image_data(data).unwrap();
    output
}

#[test]
fn pictures_shrink_to_fit_the_screen_but_never_grow() {
    assert_eq!(fitted((1440, 1920), SCREEN), (1440, 1920));
    assert_eq!(fitted((300, 200), SCREEN), (300, 200), "小的不放大");
    assert_eq!(fitted((2880, 1440), SCREEN), (1440, 720), "橫的以寬為準");
    assert_eq!(fitted((1000, 4000), SCREEN), (480, 1920), "細長的以高為準");
    let image = picture::Gray { width: 4, height: 2, pixels: vec![0, 255, 100, 100, 0, 255, 100, 100] };
    assert_eq!(shrink(&image, (2, 1)).pixels, [128, 100], "每格取平均");
}

#[test]
fn colors_become_gray_on_white_and_are_written_as_gray_png() {
    // 紅、透明
    let source = png(2, 1, ColorType::Rgba, &[255, 0, 0, 255, 0, 0, 0, 0]);
    let converted = decode(&convert(&source).unwrap()).unwrap();
    assert_eq!((converted.width, converted.height, converted.pixels), (2, 1, vec![76, 255]));
    assert!(decode(b"GIF89a").is_err());
}

#[test]
fn adding_converts_and_never_overwrites_then_removing_moves_to_the_computer() {
    let root = tempfile::tempdir().unwrap();
    let volume = root.path().join("volume");
    let layout = Layout::of(&volume);
    fs::create_dir_all(layout.screensaver()).unwrap();
    fs::write(layout.screensaver().join("貓.png"), b"old").unwrap();
    fs::write(layout.screensaver().join("._貓.png"), b"finder").unwrap();
    let inbox = root.path().join("inbox");
    fs::create_dir_all(&inbox).unwrap();
    fs::write(inbox.join("貓.jpg"), b"x").unwrap();
    fs::write(inbox.join("海.PNG"), png(3000, 100, ColorType::Grayscale, &vec![50; 300_000])).unwrap();
    fs::write(inbox.join("說明.txt"), b"").unwrap();

    assert!(plan(&layout, &[inbox.join("說明.txt")]).is_err(), "只收 PNG、JPEG");
    let sources = [inbox.join("貓.jpg"), inbox.join("海.PNG")];
    let additions = plan(&layout, &sources).unwrap();
    let names: Vec<&str> = additions.iter().map(|addition| addition.name.as_str()).collect();
    assert_eq!(names, ["貓 (2).png", "海.png"], "同名的加 (2)，一律存成 PNG");
    assert!(add(&layout, &additions).is_err(), "壞掉的 JPEG：整批不加");
    assert_eq!(list(&layout).len(), 1, "什麼都沒留下");

    add(&layout, &additions[1..]).unwrap();
    let added = decode(&fs::read(layout.screensaver().join("海.png")).unwrap()).unwrap();
    assert_eq!((added.width, added.height), (1440, 48), "縮進螢幕");
    let listed: Vec<String> = list(&layout).into_iter().map(|picture| picture.name).collect();
    assert_eq!(listed, ["海.png", "貓.png"], "依檔名排序、略過 ._ 檔");

    let local = Local::under(&root.path().join("mac"));
    let directory = removed_pictures_dir(&local);
    let chosen = find(&layout, &["貓.png".to_owned()]).unwrap();
    assert!(find(&layout, &["沒有.png".to_owned()]).is_err());
    assert_eq!(remove(&chosen, &directory).unwrap(), Vec::<String>::new());
    assert_eq!(fs::read(directory.join("貓.png")).unwrap(), b"old");
    assert_eq!(list(&layout).len(), 1);
}
