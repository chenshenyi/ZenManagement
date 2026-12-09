//! 下載最新的 Zen 發佈檔：Zen repo 的 GitHub release 附的 `zen-dist.tar.gz`（Zen 的 `mise run release` 產生，檔名固定，
//! 所以 `releases/latest/download/` 的網址一直指向最新版）。用系統的 `curl` 下載，跟發佈附的 `zen-dist.tar.gz.sha256`
//! （shasum 格式）比對 SHA-256，相符才用 `tar` 解開到暫存目錄；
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
    let checksum = folder.path().join("zen-dist.tar.gz.sha256");
    let archive = folder.path().join("zen-dist.tar.gz");
    let unreachable = format!("下載不到最新的 Zen（{url}）");
    let expected = fetch(&format!("{url}.sha256"), &checksum, &unreachable)
        .and_then(|()| fs::read_to_string(&checksum).map_err(|error| Problem::Fatal(format!("{MISMATCH}：{error}"))))
        .and_then(|text| parse_checksum(&text).ok_or_else(|| Problem::Fatal(format!("{MISMATCH}：格式不對。"))))?;
    fetch(url, &archive, &unreachable)?;
    if !has_sha256(&archive, &expected) {
        return Err(Problem::Fatal(format!("{MISMATCH}。")));
    }
    let dist = folder.path().join("zen-dist");
    fs::create_dir_all(&dist).map_err(|error| Problem::Fatal(format!("建不了 {}：{error}", dist.display())))?;
    run(Command::new("tar").arg("-xzf").arg(&archive).arg("-C").arg(&dist), "解不開下載的 Zen 發佈檔")?;
    Ok(Downloaded { _folder: folder, dist })
}

/// 拿到的雜湊格式不對或不符時的訊息（下載不到 `.sha256` 跟下載不到壓縮檔一樣說「下載不到」，沒網路時不讓人以為被竄改）
const MISMATCH: &str = "下載的 Zen 跟發佈附的 SHA-256 不符，沒有安裝";

/// shasum 格式（「<64 位十六進位>  檔名」）的第一個欄位；不是 64 位十六進位時是 `None`
fn parse_checksum(text: &str) -> Option<String> {
    let first = text.split_whitespace().next()?;
    (first.len() == 64 && first.bytes().all(|byte| byte.is_ascii_hexdigit())).then(|| first.to_ascii_lowercase())
}

/// `path` 的 SHA-256 是不是 `expected`（小寫十六進位）
fn has_sha256(path: &Path, expected: &str) -> bool {
    super::nickelmenu::hex(path).is_some_and(|found| found == expected)
}

/// 用系統的 `curl` 把 `url` 下載到 `output`
pub fn fetch(url: &str, output: &Path, failure: &str) -> Outcome {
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
    /// 下載最新的 release（預設；視窗一律用這個）
    Latest,
    /// 指定的資料夾（Zen repo 的 `target/zen-dist`，開發時測本機建置用）
    Folder(PathBuf),
}

/// 準備好的發佈檔與它的來源說明；下載的在這個值丟掉時刪掉
#[derive(Debug)]
pub struct ZenDist {
    pub dist: PathBuf,
    pub source: String,
    _downloaded: Option<Downloaded>,
}

/// 照來源準備發佈檔
///
/// # Errors
/// 下載失敗時回傳原因
pub fn prepare(source: Source) -> Outcome<ZenDist> {
    match source {
        Source::Folder(dist) => Ok(ZenDist { source: dist.display().to_string(), dist, _downloaded: None }),
        Source::Latest => {
            let downloaded = download_latest()?;
            Ok(ZenDist {
                dist: downloaded.dist.clone(),
                source: describe(&downloaded.dist),
                _downloaded: Some(downloaded),
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 合成的發佈檔與它的 `.sha256`（跟 Zen 的 `packaging/release.sh` 同格式）；回傳 `file://` 網址
    fn release(source: &Path) -> (PathBuf, String) {
        let built = source.join("built");
        fs::create_dir_all(built.join("zen")).unwrap();
        fs::create_dir_all(built.join("nm")).unwrap();
        fs::write(built.join("zen/VERSION"), "9.9.9 abc1234\n").unwrap();
        fs::write(built.join("nm/zen"), "menu_item\n").unwrap();
        let archive = source.join("zen-dist.tar.gz");
        let packed = Command::new("tar").arg("-czf").arg(&archive).arg("-C").arg(&built).args(["zen", "nm"]).status();
        assert!(packed.unwrap().success());
        let sha256 = super::super::nickelmenu::hex(&archive).unwrap();
        fs::write(source.join("zen-dist.tar.gz.sha256"), format!("{sha256}  zen-dist.tar.gz\n")).unwrap();
        (archive.clone(), format!("file://{}", archive.display()))
    }

    #[test]
    fn downloads_and_unpacks_an_archive() {
        let source = tempfile::tempdir().unwrap();
        let (_archive, url) = release(source.path());

        let downloaded = download(&url).unwrap();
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

    #[test]
    fn missing_archive_with_checksum_is_an_error() {
        let source = tempfile::tempdir().unwrap();
        let (archive, url) = release(source.path());
        fs::remove_file(archive).unwrap();
        let error = download(&url).unwrap_err();
        assert!(error.message().starts_with("下載不到最新的 Zen"), "{}", error.message());
    }

    #[test]
    fn refuses_a_mismatched_archive() {
        let source = tempfile::tempdir().unwrap();
        let (_archive, url) = release(source.path());
        fs::write(source.path().join("zen-dist.tar.gz.sha256"), format!("{}  zen-dist.tar.gz\n", "0".repeat(64)))
            .unwrap();
        let error = download(&url).unwrap_err();
        assert!(matches!(error, Problem::Fatal(_)));
        assert_eq!(error.message(), format!("{MISMATCH}。"));
    }

    #[test]
    fn refuses_a_missing_or_malformed_checksum() {
        let source = tempfile::tempdir().unwrap();
        let (_archive, url) = release(source.path());
        let checksum = source.path().join("zen-dist.tar.gz.sha256");
        fs::write(&checksum, "not-a-hash  zen-dist.tar.gz\n").unwrap();
        let malformed = download(&url).unwrap_err();
        assert!(malformed.message().contains("格式不對"), "{}", malformed.message());
        fs::remove_file(&checksum).unwrap();
        let missing = download(&url).unwrap_err();
        assert!(missing.message().starts_with("下載不到最新的 Zen"), "{}", missing.message());
    }

    #[test]
    fn parses_shasum_lines() {
        let upper = "AB".repeat(32);
        assert_eq!(parse_checksum(&format!("{upper}  zen-dist.tar.gz\n")), Some("ab".repeat(32)));
        assert_eq!(parse_checksum(&format!("{}  zen-dist.tar.gz", "0".repeat(63))), None);
        assert_eq!(parse_checksum(&format!("{}  zen-dist.tar.gz", "g".repeat(64))), None);
        assert_eq!(parse_checksum(""), None);
    }
}
