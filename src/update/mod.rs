//! 這個 app 的自我更新：從本 repo 的 GitHub release 取得新版。
//!
//! 最新版本看 `releases/latest` 的轉址（`Location: …/tag/vX.Y.Z`），不用 GitHub API（沒有速率限制的問題）；
//! 再下載那個版本的 `Zen-Management-macos-arm64.zip` 與 `.zip.sha256`（`packaging/release.sh` 上傳，檔名固定），
//! 比對雜湊後交給 `bundle` 解開、取代目前的 .app。

pub mod bundle;

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::device::database::digest;
use crate::problem::{Outcome, Problem, hex};
use crate::zen::release::fetch;

/// 這個 repo 的 release
const RELEASES_URL: &str = "https://github.com/chenshenyi/ZenManagement/releases";
/// 測試用：換成別的位置（例如 `file://`；底下要有 `latest` 指向 `tag/vX.Y.Z`、`download/vX.Y.Z/<檔名>`）
const URL_VARIABLE: &str = "ZEN_MANAGEMENT_RELEASE_URL";
/// release 附的 zip 與雜湊檔
pub const ARCHIVE_NAME: &str = "Zen-Management-macos-arm64.zip";
const DIGEST_SUFFIX: &str = ".sha256";
/// 查最新版本最多等幾秒
const CHECK_TIMEOUT_SECONDS: &str = "30";

/// 這個執行檔的版本
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

/// 最新的 release
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Latest {
    /// 不含 v 的版本（`1.2.3`）
    pub version: String,
    /// release 的位置（`RELEASES_URL` 或覆寫的）
    pub releases: String,
}

impl Latest {
    /// 這個版本的 release 附檔
    #[must_use]
    pub fn download_url(&self, name: &str) -> String {
        format!("{}/download/v{}/{name}", self.releases, self.version)
    }

    /// 比 `current` 新
    #[must_use]
    pub fn is_newer_than(&self, current: &str) -> bool {
        is_newer(&self.version, current)
    }
}

fn releases_url() -> String {
    env::var(URL_VARIABLE)
        .ok()
        .map(|url| url.trim().trim_end_matches('/').to_owned())
        .filter(|url| !url.is_empty())
        .unwrap_or_else(|| RELEASES_URL.to_owned())
}

/// 查最新的 release 版本
///
/// # Errors
/// 連不上、沒有 release 或轉址裡讀不出版本時回傳原因
pub fn check() -> Outcome<Latest> {
    check_at(releases_url())
}

fn check_at(releases: String) -> Outcome<Latest> {
    let failure = format!("查不到最新的版本（{releases}/latest）");
    let target = latest_target(&releases).map_err(|detail| Problem::Fatal(format!("{failure}：{detail}")))?;
    let version =
        tag_version(&target).ok_or_else(|| Problem::Fatal(format!("{failure}：轉址裡沒有版本（{target}）")))?;
    Ok(Latest { version, releases })
}

/// `releases/latest` 指向哪裡：網址取 `Location` 標頭；`file://` 取 `latest` 實際指向的路徑
fn latest_target(releases: &str) -> Result<String, String> {
    let latest = format!("{releases}/latest");
    if let Some(path) = latest.strip_prefix("file://") {
        return Path::new(path)
            .canonicalize()
            .map(|path| path.display().to_string())
            .map_err(|error| error.to_string());
    }
    let output = Command::new("curl")
        .args(["--silent", "--show-error", "--head", "--max-time", CHECK_TIMEOUT_SECONDS])
        .arg(&latest)
        .output()
        .map_err(|error| error.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_owned());
    }
    location(&String::from_utf8_lossy(&output.stdout)).ok_or_else(|| "回應裡沒有轉址".to_owned())
}

/// HTTP 標頭裡的 `Location`（不分大小寫）
fn location(headers: &str) -> Option<String> {
    headers.lines().find_map(|line| {
        let (name, value) = line.split_once(':')?;
        name.trim().eq_ignore_ascii_case("location").then(|| value.trim().to_owned())
    })
}

/// 從 `…/tag/v1.2.3` 取出 `1.2.3`
fn tag_version(target: &str) -> Option<String> {
    let (_, tag) = target.trim_end_matches('/').rsplit_once("/tag/")?;
    let version = tag.strip_prefix('v').unwrap_or(tag);
    parse_version(version).map(|_| version.to_owned())
}

/// `X.Y.Z` 的三個數字
fn parse_version(text: &str) -> Option<(u64, u64, u64)> {
    let mut parts = text.trim().split('.').map(|part| part.parse::<u64>().ok());
    let version = (parts.next()??, parts.next()??, parts.next()??);
    parts.next().is_none().then_some(version)
}

/// `latest` 比 `current` 新；讀不懂的版本算不新
fn is_newer(latest: &str, current: &str) -> bool {
    match (parse_version(latest), parse_version(current)) {
        (Some(latest), Some(current)) => latest > current,
        _ => false,
    }
}

/// 下載這個版本的 zip 到 `folder`，跟 release 附的 `.sha256` 比對
///
/// # Errors
/// 下載不到 zip 或雜湊檔、雜湊檔讀不懂、雜湊不符時回傳原因（`Fatal`）
pub fn download(latest: &Latest, folder: &Path) -> Outcome<PathBuf> {
    let archive = folder.join(ARCHIVE_NAME);
    let digest_file = folder.join(format!("{ARCHIVE_NAME}{DIGEST_SUFFIX}"));
    let archive_url = latest.download_url(ARCHIVE_NAME);
    let digest_url = latest.download_url(&format!("{ARCHIVE_NAME}{DIGEST_SUFFIX}"));
    fetch(&digest_url, &digest_file, &format!("下載不到新版的雜湊檔（{digest_url}），不更新"))?;
    fetch(&archive_url, &archive, &format!("下載不到新版（{archive_url}）"))?;
    let listed = fs::read_to_string(&digest_file).ok().and_then(|text| expected_digest(&text));
    let Some(expected) = listed else {
        return Err(Problem::Fatal(format!("讀不懂新版的雜湊檔（{digest_url}），不更新。")));
    };
    verify(&archive, &expected)?;
    Ok(archive)
}

/// `shasum` 格式（`雜湊  檔名`）的雜湊，小寫
fn expected_digest(text: &str) -> Option<String> {
    let first = text.split_whitespace().next()?.to_ascii_lowercase();
    (first.len() == 64 && first.chars().all(|character| character.is_ascii_hexdigit())).then_some(first)
}

fn verify(archive: &Path, expected: &str) -> Outcome {
    let found = digest(archive)
        .map(|bytes| hex(&bytes))
        .map_err(|error| Problem::Fatal(format!("讀不了下載的檔（{}）：{error}", archive.display())))?;
    if found == expected {
        Ok(())
    } else {
        Err(Problem::Fatal(format!("下載的新版跟 release 的雜湊不符（{found}，應為 {expected}），不更新。")))
    }
}

#[cfg(test)]
pub mod tests;
