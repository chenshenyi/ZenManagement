use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::Command;

use super::bundle::{APP_NAME, bundle_of, replace, unpack, version};
use super::*;
use crate::problem::{EXIT_FAILED, EXIT_RESTORED};

#[test]
fn compares_versions() {
    for (latest, current, newer) in [
        ("0.2.0", "0.1.0", true),
        ("0.1.10", "0.1.9", true),
        ("1.0.0", "0.9.9", true),
        ("0.1.0", "0.1.0", false),
        ("0.1.0", "0.2.0", false),
        ("0.2", "0.1.0", false),
        ("0.2.0-beta", "0.1.0", false),
    ] {
        assert_eq!(is_newer(latest, current), newer, "{latest} vs {current}");
    }
}

#[test]
fn reads_the_version_from_the_redirect() {
    let headers = "HTTP/2 302 \r\ndate: x\r\nlocation: https://github.com/o/r/releases/tag/v1.2.3\r\n\r\n";
    let redirect = location(headers).unwrap();
    assert_eq!(tag_version(&redirect).as_deref(), Some("1.2.3"));
    assert_eq!(location("HTTP/2 200 \r\ncontent-type: text/html\r\n"), None);
    for target in ["https://github.com/o/r/releases", "https://x/releases/tag/latest", "https://x/tag/v1.2"] {
        assert_eq!(tag_version(target), None, "{target}");
    }
}

#[test]
fn reads_shasum_lines() {
    let hash = "AB".repeat(32);
    assert_eq!(expected_digest(&format!("{hash}  {ARCHIVE_NAME}\n")), Some("ab".repeat(32)));
    for text in ["", "not-a-hash  file", &"a".repeat(63)] {
        assert_eq!(expected_digest(text), None, "{text}");
    }
}

#[test]
fn finds_the_bundle_of_an_executable() {
    let inside = Path::new("/Applications/Zen 管理.app/Contents/MacOS/zen-management");
    assert_eq!(bundle_of(inside), Some(PathBuf::from("/Applications/Zen 管理.app")));
    for outside in ["/repo/target/release/zen-management", "/x/Contents/MacOS/zen-management", "/zen-management"] {
        assert_eq!(bundle_of(Path::new(outside)), None, "{outside}");
    }
}

/// 合成的 .app：執行檔內容是 `marker`，`Info.plist` 的版本是 `version`
pub fn fake_app(folder: &Path, marker: &str, app_version: &str) -> PathBuf {
    let app = folder.join(APP_NAME);
    fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
    fs::write(app.join("Contents/MacOS/zen-management"), marker).unwrap();
    let plist = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<plist version=\"1.0\"><dict>\
         <key>CFBundleShortVersionString</key><string>{app_version}</string></dict></plist>\n"
    );
    fs::write(app.join("Contents/Info.plist"), plist).unwrap();
    app
}

/// 合成的 release：`latest` 指向 `tag/v<版本>`，`download/v<版本>/` 放 zip 與雜湊檔；回傳 `file://` 的位置
pub fn fake_release(root: &Path, app_version: &str, digest_text: Option<&str>) -> String {
    let built = root.join("built");
    let app = fake_app(&built, &format!("new {app_version}"), app_version);
    let download = root.join(format!("download/v{app_version}"));
    fs::create_dir_all(&download).unwrap();
    let archive = download.join(ARCHIVE_NAME);
    let zipped = Command::new("ditto").args(["-c", "-k", "--keepParent"]).arg(&app).arg(&archive).status();
    assert!(zipped.unwrap().success());
    let digest_line =
        digest_text.map_or_else(|| format!("{}  {ARCHIVE_NAME}\n", hex(&digest(&archive).unwrap())), ToOwned::to_owned);
    fs::write(download.join(format!("{ARCHIVE_NAME}{DIGEST_SUFFIX}")), digest_line).unwrap();
    fs::create_dir_all(root.join(format!("tag/v{app_version}"))).unwrap();
    symlink(format!("tag/v{app_version}"), root.join("latest")).unwrap();
    format!("file://{}", root.display())
}

#[test]
fn checks_and_downloads_a_release() {
    let root = tempfile::tempdir().unwrap();
    let latest = check_at(fake_release(root.path(), "9.9.9", None)).unwrap();
    assert_eq!(latest.version, "9.9.9");
    let downloads = tempfile::tempdir().unwrap();
    let archive = download(&latest, downloads.path()).unwrap();

    let apps = tempfile::tempdir().unwrap();
    let current = fake_app(apps.path(), "old", "0.1.0");
    let unpacked = unpack(&archive, &current, "9.9.9").unwrap();
    assert_eq!(version(&unpacked.app).as_deref(), Some("9.9.9"));
    let error = unpack(&archive, &current, "9.9.8").unwrap_err();
    assert!(error.message().contains("不是預期的 9.9.8"), "{}", error.message());
}

#[test]
fn refuses_a_mismatched_or_missing_digest() {
    for (digest_text, expected) in [(Some("0".repeat(64)), "雜湊不符"), (Some("garbage".to_owned()), "讀不懂")] {
        let root = tempfile::tempdir().unwrap();
        let latest = check_at(fake_release(root.path(), "9.9.9", digest_text.as_deref())).unwrap();
        let error = download(&latest, tempfile::tempdir().unwrap().path()).unwrap_err();
        assert_eq!(error.exit_code(), EXIT_FAILED);
        assert!(error.message().contains(expected), "{expected}：{}", error.message());
    }
    let root = tempfile::tempdir().unwrap();
    let latest = check_at(fake_release(root.path(), "9.9.9", None)).unwrap();
    fs::remove_file(root.path().join(format!("download/v9.9.9/{ARCHIVE_NAME}{DIGEST_SUFFIX}"))).unwrap();
    let error = download(&latest, tempfile::tempdir().unwrap().path()).unwrap_err();
    assert!(error.message().contains("雜湊檔"), "{}", error.message());
}

#[test]
fn replaces_and_restores_the_app() {
    let apps = tempfile::tempdir().unwrap();
    let current = fake_app(apps.path(), "old", "0.1.0");
    let staging = apps.path().join("staging");
    let new = fake_app(&staging, "new", "0.2.0");
    replace(&current, &new).unwrap();
    assert_eq!(fs::read_to_string(current.join("Contents/MacOS/zen-management")).unwrap(), "new");
    assert!(!apps.path().join(format!("{APP_NAME}.old")).exists(), "換上後刪掉舊的");

    let error = replace(&current, &staging.join("missing.app")).unwrap_err();
    assert_eq!(error.exit_code(), EXIT_RESTORED, "{}", error.message());
    assert_eq!(fs::read_to_string(current.join("Contents/MacOS/zen-management")).unwrap(), "new", "換回原本的");
}
