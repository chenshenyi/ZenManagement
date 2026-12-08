//! 螢幕保護圖：Kobo 上 Zen 的 `<資料>/screensaver/`（Zen 休眠時挑一張）。
//! 加入時轉成灰階、Sage 螢幕大小的 PNG（`picture`），在電腦上轉好、空間夠才複製，不覆蓋同名的檔（加「 (2)」）；
//! 移除時先複製到電腦的 `~/zen-removed/<日期>/screensaver/` 並比對，才刪 Kobo 上的檔。

pub mod picture;
#[cfg(test)]
mod tests;

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use crate::device::database::remove_if_exists;
use crate::device::layout::disk_usage;
use crate::device::report::format_size;
use crate::library::removing::{copy_out, free_path, removed_dir};
use crate::paths::{Local, display};
use crate::problem::{Outcome, Problem};
use crate::zen::books::{copy_in, remove_copies};
use crate::zen::layout::{Layout, SCREENSAVER_DIR};

/// 加入時收的副檔名
pub const EXTENSIONS: [&str; 3] = ["png", "jpg", "jpeg"];
/// 複製後至少留這麼多空間
const SPACE_HEADROOM_BYTES: u64 = 16 * 1024 * 1024;

/// Kobo 上的一張圖
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    pub name: String,
    pub path: PathBuf,
    pub size: u64,
}

/// 跟 Zen 一樣的規則：PNG、JPEG，以「.」開頭的略過（macOS 的 `._` 檔）
fn is_picture(name: &str) -> bool {
    let lower = name.to_lowercase();
    !lower.starts_with('.') && EXTENSIONS.iter().any(|extension| lower.ends_with(&format!(".{extension}")))
}

/// Kobo 上的螢幕保護圖，依檔名排序；資料夾不在時是空的
pub fn list(layout: &Layout) -> Vec<Picture> {
    let mut pictures: Vec<Picture> = fs::read_dir(layout.screensaver())
        .map_or_default(|entries| entries.filter_map(Result::ok).collect::<Vec<_>>())
        .into_iter()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            let metadata = entry.metadata().ok().filter(fs::Metadata::is_file)?;
            is_picture(&name).then(|| Picture { name, path: entry.path(), size: metadata.len() })
        })
        .collect();
    pictures.sort_by(|left, right| left.name.cmp(&right.name));
    pictures
}

/// 要加入的一張：來源與放到 Kobo 上的檔名（一律 `.png`）
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Addition {
    pub source: PathBuf,
    pub name: String,
}

/// 檔名已被用掉時加「 (2)」
fn unique(stem: &str, taken: &BTreeSet<String>) -> String {
    let wanted = format!("{stem}.png");
    if !taken.contains(&wanted) {
        return wanted;
    }
    (2..=taken.len() + 2)
        .map(|number| format!("{stem} ({number}).png"))
        .find(|name| !taken.contains(name))
        .unwrap_or(wanted)
}

/// 檢查來源、算出檔名；不讀圖、不寫任何東西
pub fn plan(layout: &Layout, sources: &[PathBuf]) -> Outcome<Vec<Addition>> {
    let mut taken: BTreeSet<String> = list(layout).into_iter().map(|picture| picture.name).collect();
    let mut additions = Vec::new();
    for source in sources {
        let file_name = source.file_name().unwrap_or_default().to_string_lossy().into_owned();
        if !is_picture(&file_name) {
            return Err(Problem::Usage(format!("只能加入 PNG、JPEG：{}", source.display())));
        }
        if !source.is_file() {
            return Err(Problem::Usage(format!("找不到 {}", source.display())));
        }
        let stem = source.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let name = unique(&stem, &taken);
        taken.insert(name.clone());
        additions.push(Addition { source: source.clone(), name });
    }
    Ok(additions)
}

/// 轉好、檢查空間後全部複製；任何一張失敗時刪掉這次複製的，什麼都不留
pub fn add(layout: &Layout, additions: &[Addition]) -> Outcome {
    let work = tempfile::tempdir().map_err(|error| Problem::Fatal(error.to_string()))?;
    let mut converted = Vec::new();
    for (index, addition) in additions.iter().enumerate() {
        let shown = addition.source.display();
        let bytes = fs::read(&addition.source).map_err(|error| Problem::Fatal(format!("讀不到 {shown}：{error}")))?;
        let png = picture::convert(&bytes).map_err(|reason| Problem::Fatal(format!("{shown}：{reason}")))?;
        let file = work.path().join(format!("{index}.png"));
        fs::write(&file, png).map_err(|error| Problem::Fatal(error.to_string()))?;
        converted.push((file, addition));
    }
    let needed: u64 =
        converted.iter().filter_map(|(file, _)| fs::metadata(file).ok()).map(|metadata| metadata.len()).sum();
    let free = disk_usage(&layout.volume)?.free;
    if free < needed + SPACE_HEADROOM_BYTES {
        return Err(Problem::Refused(format!(
            "Kobo 的空間不夠：要 {}，剩 {}；什麼都沒有加入。",
            format_size(needed),
            format_size(free)
        )));
    }
    let mut copied = Vec::new();
    for (file, addition) in &converted {
        let target = layout.screensaver().join(&addition.name);
        if let Err(reason) = copy_in(file, &target) {
            remove_copies(&copied);
            return Err(Problem::Fatal(format!("複製 {} 到 Kobo 失敗：{reason}；什麼都沒有加入。", addition.name)));
        }
        copied.push(target);
    }
    Ok(())
}

/// 依檔名找 Kobo 上的圖；找不到時是錯誤
pub fn find(layout: &Layout, names: &[String]) -> Outcome<Vec<Picture>> {
    let pictures = list(layout);
    names
        .iter()
        .map(|name| {
            pictures
                .iter()
                .find(|picture| picture.name == *name)
                .cloned()
                .ok_or_else(|| Problem::Usage(format!("Kobo 上沒有螢幕保護圖「{name}」")))
        })
        .collect()
}

/// 電腦上放移除的圖的資料夾
pub fn removed_pictures_dir(local: &Local) -> PathBuf {
    removed_dir(local, SCREENSAVER_DIR)
}

/// 移除：全部先複製到電腦並比對，才刪 Kobo 上的檔；回傳刪不掉的
pub fn remove(pictures: &[Picture], directory: &Path) -> Outcome<Vec<String>> {
    let mut copied: Vec<PathBuf> = Vec::new();
    for picture in pictures {
        let target = free_path(directory, &picture.name);
        if let Err(reason) = copy_out(&picture.path, &target) {
            remove_copies(&copied);
            return Err(Problem::Fatal(format!(
                "把 {} 複製到電腦失敗：{reason}；什麼都沒有移除（{}）。",
                picture.name,
                display(directory)
            )));
        }
        copied.push(target);
    }
    Ok(pictures
        .iter()
        .filter_map(|picture| remove_if_exists(&picture.path).err().map(|error| format!("{}：{error}", picture.name)))
        .collect())
}
