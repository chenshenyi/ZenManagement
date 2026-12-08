//! 安裝或更新 Kobo 上的 Zen：把 Zen 的發佈檔（Zen repo 的 `mise run build` 產生的 `zen-dist/`，打包時放進 .app 的 Resources）
//! 複製到 `.adds/zen/` 與 `NickelMenu` 的選單項目 `.adds/nm/zen`。只新增或覆蓋 Zen 的程式檔，不刪 Kobo 上任何東西；
//! 設定、書庫、進度與筆跡在 XDG 的資料夾，不受影響。每個檔走暫存檔 rename、寫後比對；`VERSION` 最後寫，
//! 中途失敗時 Kobo 上的版本號不會宣稱已經更新。

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use crate::device::database::{digest, replace_with};
use crate::device::layout::disk_usage;
use crate::device::report::format_size;
use crate::problem::{Outcome, Problem};
use crate::zen::layout::{NICKEL_MENU_RELATIVE, PROGRAM_RELATIVE};

/// 發佈檔裡的程式資料夾與選單項目
const DIST_PROGRAM: &str = "zen";
const DIST_MENU: &str = "nm/zen";
const MENU_RELATIVE: &str = ".adds/nm/zen";
const VERSION_FILE: &str = "VERSION";
/// `.kobo/version` 第 6 欄（機型）的結尾：Kobo Sage
const SAGE_MODEL: &str = "383";
const VERSION_RELATIVE: &str = ".kobo/version";
const MODEL_COLUMN: usize = 5;
/// 複製之外再留的空間
const SPACE_HEADROOM_BYTES: u64 = 4 * 1024 * 1024;
/// .app 裡的位置（`Contents/MacOS/<執行檔>` 旁邊的 `../Resources/zen-dist`）
const BUNDLED_DIST: [&str; 3] = ["..", "Resources", "zen-dist"];

/// .app 帶的發佈檔；從 cargo 直接跑時沒有
pub fn bundled_dist() -> Option<PathBuf> {
    let executable = env::current_exe().ok()?;
    let dist = BUNDLED_DIST.iter().fold(executable.parent()?.to_path_buf(), |path, part| path.join(part));
    dist.join(DIST_PROGRAM).is_dir().then_some(dist)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    New,
    Changed,
    Same,
}

/// 一個要裝的檔
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub source: PathBuf,
    /// 相對於 Kobo 磁碟
    pub target: String,
    pub size: u64,
    pub status: Status,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub items: Vec<Item>,
    /// Kobo 上的 `.adds/zen/VERSION`（沒裝過或舊版沒有時是 None）
    pub installed: Option<String>,
    pub version: Option<String>,
}

impl Plan {
    pub fn changes(&self) -> impl Iterator<Item = &Item> {
        self.items.iter().filter(|item| item.status != Status::Same)
    }

    pub fn is_current(&self) -> bool {
        self.changes().next().is_none()
    }
}

fn read_version(path: &Path) -> Option<String> {
    fs::read_to_string(path).ok().map(|text| text.trim().to_owned()).filter(|text| !text.is_empty())
}

/// Kobo 上裝的 Zen 的版本（沒裝或舊版沒有 VERSION 時是 None）
pub fn installed_version(volume: &Path) -> Option<String> {
    read_version(&volume.join(PROGRAM_RELATIVE).join(VERSION_FILE))
}

/// 發佈檔的版本
pub fn dist_version(dist: &Path) -> Option<String> {
    read_version(&dist.join(DIST_PROGRAM).join(VERSION_FILE))
}

/// 只裝在 Kobo Sage、裝了 `NickelMenu` 的 Kobo
fn check_device(volume: &Path) -> Outcome {
    let shown = volume.display();
    if !volume.join(".kobo").is_dir() {
        return Err(Problem::Fatal(format!("找不到 Kobo（{shown}），請確認已用 USB 連線並掛載。")));
    }
    let model = fs::read_to_string(volume.join(VERSION_RELATIVE))
        .ok()
        .and_then(|text| text.trim().split(',').nth(MODEL_COLUMN).map(str::to_owned))
        .unwrap_or_default();
    if !model.ends_with(SAGE_MODEL) {
        return Err(Problem::Refused(format!("這台 Kobo 的型號是「{model}」，Zen 只支援 Kobo Sage（{SAGE_MODEL}）。")));
    }
    if !volume.join(NICKEL_MENU_RELATIVE).is_dir() {
        return Err(Problem::Refused("Kobo 上沒有 NickelMenu（.adds/nm），請先安裝；Zen 從它的選單啟動。".to_owned()));
    }
    Ok(())
}

fn files_under(directory: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut pending = vec![directory.to_path_buf()];
    while let Some(current) = pending.pop() {
        let Ok(entries) = fs::read_dir(&current) else { continue };
        for entry in entries.flatten() {
            let path = entry.path();
            if entry.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            if path.is_dir() {
                pending.push(path);
            } else {
                found.push(path);
            }
        }
    }
    found.sort();
    found
}

fn status_of(source: &Path, target: &Path) -> Outcome<Status> {
    if !target.exists() {
        return Ok(Status::New);
    }
    let read =
        |path: &Path| digest(path).map_err(|error| Problem::Fatal(format!("讀不了 {}：{error}", path.display())));
    Ok(if read(source)? == read(target)? { Status::Same } else { Status::Changed })
}

/// 比較發佈檔與 Kobo 上的檔；`VERSION` 排最後
pub fn plan(volume: &Path, dist: &Path) -> Outcome<Plan> {
    check_device(volume)?;
    let program = dist.join(DIST_PROGRAM);
    let menu = dist.join(DIST_MENU);
    if !program.join(VERSION_FILE).is_file() || !menu.is_file() {
        return Err(Problem::Fatal(format!(
            "{} 不是 Zen 的發佈檔（要有 zen/VERSION 與 nm/zen；在 Zen repo 跑 mise run build 產生 target/zen-dist）。",
            dist.display()
        )));
    }
    let mut sources: Vec<(PathBuf, String)> = files_under(&program)
        .into_iter()
        .filter_map(|source| {
            let relative = source
                .strip_prefix(&program)
                .ok()?
                .components()
                .map(|part| part.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("/");
            Some((source, format!("{PROGRAM_RELATIVE}/{relative}")))
        })
        .collect();
    sources.push((menu, MENU_RELATIVE.to_owned()));
    let mut items = Vec::new();
    for (source, target) in sources {
        let size = fs::metadata(&source)
            .map_err(|error| Problem::Fatal(format!("讀不了 {}：{error}", source.display())))?
            .len();
        let status = status_of(&source, &volume.join(&target))?;
        items.push(Item { source, target, size, status });
    }
    items.sort_by_key(|item| item.target.ends_with(&format!("/{VERSION_FILE}")));
    Ok(Plan { items, installed: installed_version(volume), version: dist_version(dist) })
}

/// 預覽與完成都用的說明
pub fn lines(plan: &Plan) -> Vec<String> {
    let unknown = "（不知道）".to_owned();
    let mut lines = vec![format!(
        "Kobo 上的 Zen：{} → 要裝的：{}",
        plan.installed.clone().unwrap_or_else(|| "（沒有）".to_owned()),
        plan.version.clone().unwrap_or(unknown)
    )];
    if plan.is_current() {
        lines.push("Kobo 上的 Zen 已經是這一版，所有檔案都相同。".to_owned());
        return lines;
    }
    for item in plan.changes() {
        let verb = if item.status == Status::New { "新增" } else { "更新" };
        lines.push(format!("  {verb} {}（{}）", item.target, format_size(item.size)));
    }
    let same = plan.items.len() - plan.changes().count();
    if same > 0 {
        lines.push(format!("  {same} 個檔相同，不複製"));
    }
    lines
}

/// 照計畫複製；回傳裝了幾個檔
pub fn apply(volume: &Path, plan: &Plan) -> Outcome<usize> {
    let needed: u64 = plan.changes().map(|item| item.size).sum();
    let free = disk_usage(volume)?.free;
    if free < needed + SPACE_HEADROOM_BYTES {
        return Err(Problem::Refused(format!(
            "Kobo 的空間不夠：要 {}，剩 {}；什麼都沒有複製。",
            format_size(needed),
            format_size(free)
        )));
    }
    let mut installed = 0;
    for item in plan.changes() {
        let target = volume.join(&item.target);
        let result = target
            .parent()
            .map_or(Ok(()), |parent| fs::create_dir_all(parent).map_err(|error| error.to_string()))
            .and_then(|()| replace_with(&item.source, &target, || Ok(())))
            .and_then(|()| match (digest(&item.source), digest(&target)) {
                (Ok(expected), Ok(written)) if expected == written => Ok(()),
                _ => Err("複製後的內容不同".to_owned()),
            });
        if let Err(reason) = result {
            return Err(Problem::Fatal(format!(
                "安裝 {} 失敗：{reason}\n已複製 {installed} 個檔；Kobo 上的 VERSION 還是舊的，修好後重新安裝即可。",
                item.target
            )));
        }
        installed += 1;
    }
    Ok(installed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kobo(root: &Path, model: &str) -> PathBuf {
        let volume = root.join("kobo");
        fs::create_dir_all(volume.join(".kobo")).unwrap();
        fs::create_dir_all(volume.join(".adds/nm")).unwrap();
        fs::write(
            volume.join(VERSION_RELATIVE),
            format!("N0,4.9,4.38,4.38,4.38,00000000-0000-0000-0000-000000000{model}"),
        )
        .unwrap();
        volume
    }

    fn dist(root: &Path, version: &str, binary: &str) -> PathBuf {
        let dist = root.join(format!("dist-{version}"));
        fs::create_dir_all(dist.join("zen/fonts")).unwrap();
        fs::create_dir_all(dist.join("nm")).unwrap();
        fs::write(dist.join("zen/zen"), binary).unwrap();
        fs::write(dist.join("zen/fonts/字型.ttf"), "font").unwrap();
        fs::write(dist.join("zen/VERSION"), format!("{version}\n")).unwrap();
        fs::write(dist.join("nm/zen"), "menu_item").unwrap();
        dist
    }

    #[test]
    fn installs_then_updates_only_what_changed() {
        let root = tempfile::tempdir().unwrap();
        let volume = kobo(root.path(), "383");
        fs::create_dir_all(volume.join(".local/share/zen/progress")).unwrap();
        fs::write(volume.join(".local/share/zen/progress/a.json"), "進度").unwrap();
        let first = plan(&volume, &dist(root.path(), "0.1.0 aaa", "v1")).unwrap();
        assert_eq!(first.installed, None);
        assert_eq!(first.items.last().unwrap().target, ".adds/zen/VERSION", "VERSION 最後");
        assert_eq!(apply(&volume, &first).unwrap(), 4);
        assert_eq!(fs::read_to_string(volume.join(".adds/nm/zen")).unwrap(), "menu_item");

        let second = plan(&volume, &dist(root.path(), "0.1.0 bbb", "v2")).unwrap();
        assert_eq!(second.installed.as_deref(), Some("0.1.0 aaa"));
        let changed: Vec<&str> = second.changes().map(|item| item.target.as_str()).collect();
        assert_eq!(changed, [".adds/zen/zen", ".adds/zen/VERSION"]);
        apply(&volume, &second).unwrap();
        assert!(plan(&volume, &dist(root.path(), "0.1.0 bbb", "v2")).unwrap().is_current());
        assert_eq!(fs::read_to_string(volume.join(".local/share/zen/progress/a.json")).unwrap(), "進度", "資料不動");
    }

    #[test]
    fn refuses_other_models_and_missing_nickel_menu() {
        let root = tempfile::tempdir().unwrap();
        let dist = dist(root.path(), "0.1.0", "v1");
        let other = kobo(root.path(), "382");
        assert!(plan(&other, &dist).is_err_and(|problem| problem.message().contains("Kobo Sage")));
        fs::write(other.join(VERSION_RELATIVE), "N0,4.9,4.38,4.38,4.38,00000000-0000-0000-0000-000000000383").unwrap();
        fs::remove_dir(other.join(".adds/nm")).unwrap();
        assert!(plan(&other, &dist).is_err_and(|problem| problem.message().contains("NickelMenu")));
    }
}
