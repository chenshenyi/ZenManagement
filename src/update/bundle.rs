//! 目前的 .app 與換成新版：解開下載的 zip（`ditto -x -k`）到 .app 旁邊的暫存資料夾（同一個磁碟，rename 才不會跨磁碟），
//! 確認是「Zen 管理.app」且版本跟預期一致，舊的先改名留著、換上新的成功後才刪；換不上就把舊的換回。

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use tempfile::TempDir;

use crate::problem::{Outcome, Problem};

/// release 的 zip 裡的 .app
pub const APP_NAME: &str = "Zen 管理.app";
/// .app 裡的執行檔
const EXECUTABLE: &str = "zen-management";
/// 換新版時舊的 .app 暫時改成的名稱（接在原本的名稱後面）
const OLD_SUFFIX: &str = ".old";

/// 執行檔所在的 .app（`…/X.app/Contents/MacOS/zen-management`）；不在 .app 裡（`cargo run`）時是 `None`
#[must_use]
pub fn bundle_of(executable: &Path) -> Option<PathBuf> {
    let macos = executable.parent()?;
    let contents = macos.parent()?;
    let app = contents.parent()?;
    let is_bundle = macos.file_name()? == "MacOS"
        && contents.file_name()? == "Contents"
        && app.extension().is_some_and(|extension| extension == "app");
    is_bundle.then(|| app.to_path_buf())
}

/// 目前執行中的 .app
#[must_use]
pub fn current() -> Option<PathBuf> {
    let executable = env::current_exe().ok()?.canonicalize().ok()?;
    bundle_of(&executable)
}

/// .app 的版本（`Info.plist` 的 `CFBundleShortVersionString`）
#[must_use]
pub fn version(app: &Path) -> Option<String> {
    let output = Command::new("plutil")
        .args(["-extract", "CFBundleShortVersionString", "raw", "-o", "-"])
        .arg(app.join("Contents/Info.plist"))
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    (output.status.success() && !text.is_empty()).then_some(text)
}

/// 解開的新版；放在 .app 旁邊的暫存資料夾，這個值丟掉時一起刪掉
#[derive(Debug)]
pub struct Unpacked {
    _folder: TempDir,
    pub app: PathBuf,
}

/// 把 `archive` 解到 `beside` 旁邊（同一個資料夾）的暫存資料夾，確認是 `Zen 管理.app`、版本是 `expected`
///
/// # Errors
/// 建不了暫存資料夾、解不開、裡面不是預期的 .app 或版本不符時回傳原因（`Fatal`，目前的 .app 沒有變更）
pub fn unpack(archive: &Path, beside: &Path, expected: &str) -> Outcome<Unpacked> {
    let parent = beside.parent().ok_or_else(|| Problem::Fatal(format!("{} 沒有上層資料夾", beside.display())))?;
    let folder = tempfile::Builder::new()
        .prefix(".zen-management-update-")
        .tempdir_in(parent)
        .map_err(|error| Problem::Fatal(format!("在 {} 建不了暫存資料夾：{error}", parent.display())))?;
    let output = Command::new("ditto")
        .args(["-x", "-k"])
        .arg(archive)
        .arg(folder.path())
        .output()
        .map_err(|error| Problem::Fatal(format!("解不開下載的新版：{error}")))?;
    if !output.status.success() {
        let detail = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        return Err(Problem::Fatal(format!("解不開下載的新版：{detail}")));
    }
    let app = folder.path().join(APP_NAME);
    if !app.join("Contents/MacOS").join(EXECUTABLE).is_file() {
        return Err(Problem::Fatal(format!("下載的 zip 裡沒有 {APP_NAME}，不更新。")));
    }
    match version(&app) {
        Some(found) if found == expected => Ok(Unpacked { _folder: folder, app }),
        found => Err(Problem::Fatal(format!(
            "下載的 {APP_NAME} 版本是 {}，不是預期的 {expected}，不更新。",
            found.as_deref().unwrap_or("（讀不到）")
        ))),
    }
}

/// 用 `new` 換掉 `current`：舊的先改名，換上新的成功後才刪；換不上時把舊的換回
///
/// # Errors
/// 舊的改不了名（`Fatal`，沒有變更）、換不上新的但已換回（`Restored`）、換回也失敗（`RestoreFailed`）
pub fn replace(current: &Path, new: &Path) -> Outcome<Vec<String>> {
    let mut old_name = current.file_name().unwrap_or_default().to_os_string();
    old_name.push(OLD_SUFFIX);
    let old = current.with_file_name(old_name);
    if old.exists() {
        fs::remove_dir_all(&old)
            .map_err(|error| Problem::Fatal(format!("刪不掉上次留下的 {}：{error}", old.display())))?;
    }
    fs::rename(current, &old)
        .map_err(|error| Problem::Fatal(format!("{} 改不了名（沒有變更）：{error}", current.display())))?;
    if let Err(error) = fs::rename(new, current) {
        return Err(match fs::rename(&old, current) {
            Ok(()) => Problem::Restored(format!("換不上新版（{error}），已換回原本的 {}。", current.display())),
            Err(restore) => Problem::RestoreFailed(format!(
                "換不上新版（{error}），換回也失敗（{restore}）：原本的 app 在 {}，請改回 {}。",
                old.display(),
                current.display()
            )),
        });
    }
    let mut lines = vec![format!("已換上新版：{}", current.display())];
    if let Err(error) = fs::remove_dir_all(&old) {
        lines.push(format!("舊版刪不掉（{error}），可以自己刪：{}", old.display()));
    }
    Ok(lines)
}

/// 開新版的 .app（另開一個執行個體；目前的 app 接著自己結束）
///
/// # Errors
/// `open` 執行失敗時回傳原因
pub fn relaunch(app: &Path) -> Outcome {
    let status = Command::new("open")
        .arg("-n")
        .arg(app)
        .status()
        .map_err(|error| Problem::Fatal(format!("打不開 {}：{error}", app.display())))?;
    if status.success() { Ok(()) } else { Err(Problem::Fatal(format!("打不開 {}。", app.display()))) }
}
