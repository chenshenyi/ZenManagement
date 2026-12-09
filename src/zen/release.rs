//! 下載最新的 Zen 發佈檔：Zen repo 的 GitHub release 附的 `zen-dist.tar.gz`（Zen 的 `mise run release` 產生，檔名固定，
//! 所以 `releases/latest/download/` 的網址一直指向最新版）。用系統的 `curl` 下載、`tar` 解開到暫存目錄；
//! 解開後的內容跟 Zen repo 的 `target/zen-dist` 一樣，交給 `install::plan` 檢查與比對。

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use tempfile::TempDir;

use crate::problem::{Outcome, Problem};

/// 最新 release 的發佈檔
pub const LATEST_URL: &str = "https://github.com/chenshenyi/Zen/releases/latest/download/zen-dist.tar.gz";
/// 測試用：換成別的網址（例如 `file://`）
const URL_VARIABLE: &str = "ZEN_RELEASE_URL";
/// 下載最多等幾秒（發佈檔約 6MB）
const TIMEOUT_SECONDS: &str = "180";

/// 下載並解開的發佈檔；放在暫存目錄，這個值丟掉時一起刪掉
#[derive(Debug)]
pub struct Downloaded {
    _folder: TempDir,
    pub dist: PathBuf,
}

/// 下載的網址：有設 `ZEN_RELEASE_URL` 就用它
#[must_use]
pub fn url() -> String {
    env::var(URL_VARIABLE).ok().filter(|url| !url.trim().is_empty()).unwrap_or_else(|| LATEST_URL.to_owned())
}

/// 下載最新的發佈檔並解開
///
/// # Errors
/// 建不了暫存目錄、下載失敗（沒有網路、找不到 release）或解不開時回傳原因
pub fn download_latest() -> Outcome<Downloaded> {
    download(&url())
}

fn download(url: &str) -> Outcome<Downloaded> {
    let folder = tempfile::tempdir().map_err(|error| Problem::Fatal(format!("建不了暫存目錄：{error}")))?;
    let archive = folder.path().join("zen-dist.tar.gz");
    fetch(url, &archive, &format!("下載不到最新的 Zen（{url}）"))?;
    let dist = folder.path().join("zen-dist");
    fs::create_dir_all(&dist).map_err(|error| Problem::Fatal(format!("建不了 {}：{error}", dist.display())))?;
    run(Command::new("tar").arg("-xzf").arg(&archive).arg("-C").arg(&dist), "解不開下載的 Zen 發佈檔")?;
    Ok(Downloaded { _folder: folder, dist })
}

/// 用系統的 `curl` 把 `url` 下載到 `output`
pub(super) fn fetch(url: &str, output: &Path, failure: &str) -> Outcome {
    run(
        Command::new("curl")
            .args(["--fail", "--silent", "--show-error", "--location", "--max-time", TIMEOUT_SECONDS, "--output"])
            .arg(output)
            .arg(url),
        failure,
    )
}

fn run(command: &mut Command, failure: &str) -> Outcome {
    let output = command.output().map_err(|error| Problem::Fatal(format!("{failure}：{error}")))?;
    if output.status.success() {
        return Ok(());
    }
    let detail = String::from_utf8_lossy(&output.stderr).trim().to_owned();
    Err(Problem::Fatal(if detail.is_empty() { format!("{failure}。") } else { format!("{failure}：{detail}") }))
}

/// 給人看的來源說明
#[must_use]
pub fn describe(dist: &Path) -> String {
    super::install::dist_version(dist)
        .map_or_else(|| "最新的 release".to_owned(), |version| format!("最新的 release（{version}）"))
}

/// 要裝哪個發佈檔
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    /// 下載最新的 release（預設）；下載不到時 `fallback` 為真就改用 app 內建的
    Latest { fallback: bool },
    /// .app 內建的（打包時放進去）
    Bundled,
    /// 指定的資料夾（Zen repo 的 `target/zen-dist`）
    Folder(PathBuf),
}

/// 準備好的發佈檔與它的來源說明；下載的在這個值丟掉時刪掉
#[derive(Debug)]
pub struct ZenDist {
    pub dist: PathBuf,
    pub source: String,
    _downloaded: Option<Downloaded>,
}

const NO_BUNDLED: &str = "這個 app 沒有內建 Zen（用 mise run package 打包的 app 才有）。";

fn bundled() -> Outcome<ZenDist> {
    let dist = super::install::bundled_dist().ok_or_else(|| Problem::Usage(NO_BUNDLED.to_owned()))?;
    let version = super::install::dist_version(&dist).unwrap_or_else(|| "不知道版本".to_owned());
    Ok(ZenDist { dist, source: format!("app 內建的（{version}）"), _downloaded: None })
}

/// 照來源準備發佈檔
///
/// # Errors
/// 下載失敗（且不改用或沒有內建的）、沒有內建的發佈檔時回傳原因
pub fn prepare(source: Source) -> Outcome<ZenDist> {
    match source {
        Source::Folder(dist) => Ok(ZenDist { source: dist.display().to_string(), dist, _downloaded: None }),
        Source::Bundled => bundled(),
        Source::Latest { fallback } => match download_latest() {
            Ok(downloaded) => Ok(ZenDist {
                dist: downloaded.dist.clone(),
                source: describe(&downloaded.dist),
                _downloaded: Some(downloaded),
            }),
            Err(problem) if fallback => match bundled() {
                Ok(zen) => Ok(ZenDist { source: format!("{}；{}", zen.source, problem.message()), ..zen }),
                Err(none) => Err(Problem::Fatal(format!("{}\n{}", problem.message(), none.message()))),
            },
            Err(problem) => Err(problem),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn downloads_and_unpacks_an_archive() {
        let source = tempfile::tempdir().unwrap();
        let built = source.path().join("built");
        fs::create_dir_all(built.join("zen")).unwrap();
        fs::create_dir_all(built.join("nm")).unwrap();
        fs::write(built.join("zen/VERSION"), "9.9.9 abc1234\n").unwrap();
        fs::write(built.join("nm/zen"), "menu_item\n").unwrap();
        let archive = source.path().join("zen-dist.tar.gz");
        let packed = Command::new("tar").arg("-czf").arg(&archive).arg("-C").arg(&built).args(["zen", "nm"]).status();
        assert!(packed.unwrap().success());

        let downloaded = download(&format!("file://{}", archive.display())).unwrap();
        assert_eq!(fs::read_to_string(downloaded.dist.join("zen/VERSION")).unwrap(), "9.9.9 abc1234\n");
        assert_eq!(describe(&downloaded.dist), "最新的 release（9.9.9 abc1234）");
        let folder = downloaded.dist.clone();
        drop(downloaded);
        assert!(!folder.exists(), "丟掉時刪掉暫存目錄");
    }

    #[test]
    fn missing_release_is_an_error() {
        let missing = tempfile::tempdir().unwrap().path().join("none.tar.gz");
        let error = download(&format!("file://{}", missing.display())).unwrap_err();
        assert!(error.message().starts_with("下載不到最新的 Zen"), "{}", error.message());
    }
}
