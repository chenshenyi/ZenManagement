//! 這個 app 的自我更新：預覽目前版本、最新版本與要取代的 .app；確認後下載、比對雜湊、取代。

use std::path::Path;

use super::Report;
use crate::problem::{Outcome, Problem};
use crate::update::bundle::{self, APP_NAME};
use crate::update::{self, CURRENT_VERSION, Latest};

const NOT_BUNDLED: &str = "目前的執行檔不在 .app 裡（例如 mise run zen、cargo run），沒有可以取代的 app；\
更新打包好的「Zen 管理.app」時從它的「檢查更新…」或它裡面的執行檔（Contents/MacOS/zen-management）執行。";

/// 更新這個 app 到 `latest`；`apply` 是 false 時只預覽
pub fn self_update(latest: &Latest, apply: bool) -> Outcome<Report> {
    update_app(latest, CURRENT_VERSION, bundle::current().as_deref(), apply)
}

fn update_app(latest: &Latest, current_version: &str, app: Option<&Path>, apply: bool) -> Outcome<Report> {
    let mut lines = vec![format!("目前的版本：{current_version}"), format!("最新的版本：{}", latest.version)];
    if !latest.is_newer_than(current_version) {
        lines.push("已經是最新版；不需要動作。".to_owned());
        return Ok(Report::done(lines));
    }
    let app = app.ok_or_else(|| Problem::Refused(format!("{}\n{NOT_BUNDLED}", lines.join("\n"))))?;
    lines.push(format!("要取代的 app：{}", app.display()));
    if !apply {
        lines
            .push(format!("下載 {}、比對雜湊後換掉這個 app（舊的換上新的後才刪），再重新打開。", update::ARCHIVE_NAME));
        return Ok(Report::preview(lines));
    }
    let downloads = tempfile::tempdir().map_err(|error| Problem::Fatal(format!("建不了暫存目錄：{error}")))?;
    let archive = update::download(latest, downloads.path())?;
    let unpacked = bundle::unpack(&archive, app, &latest.version)?;
    lines.extend(bundle::replace(app, &unpacked.app)?);
    lines.push(format!("{APP_NAME} 已更新到 {}；重新打開就是新版。", latest.version));
    Ok(Report::done(lines))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::problem::EXIT_REFUSED;
    use crate::update::tests::{fake_app, fake_release};

    fn latest(version: &str) -> Latest {
        Latest { version: version.to_owned(), releases: "file:///nowhere".to_owned() }
    }

    #[test]
    fn up_to_date_needs_nothing() {
        let report = update_app(&latest("0.1.0"), "0.1.0", None, false).unwrap();
        assert!(!report.pending);
        assert!(report.lines.iter().any(|line| line.contains("不需要動作")), "{:?}", report.lines);
    }

    #[test]
    fn refuses_outside_a_bundle() {
        let error = update_app(&latest("0.2.0"), "0.1.0", None, false).unwrap_err();
        assert_eq!(error.exit_code(), EXIT_REFUSED);
        assert!(error.message().contains("不在 .app 裡"), "{}", error.message());
    }

    #[test]
    fn previews_then_replaces_the_app() {
        let root = tempfile::tempdir().unwrap();
        let releases = fake_release(root.path(), "9.9.9", None);
        let latest = Latest { version: "9.9.9".to_owned(), releases };
        let apps = tempfile::tempdir().unwrap();
        let app = fake_app(apps.path(), "old", "0.1.0");

        let preview = update_app(&latest, "0.1.0", Some(&app), false).unwrap();
        assert!(preview.pending);
        assert!(preview.lines.iter().any(|line| line.contains("要取代的 app")), "{:?}", preview.lines);
        assert_eq!(fs::read_to_string(app.join("Contents/MacOS/zen-management")).unwrap(), "old", "預覽不動");

        let done = update_app(&latest, "0.1.0", Some(&app), true).unwrap();
        assert!(!done.pending);
        assert_eq!(fs::read_to_string(app.join("Contents/MacOS/zen-management")).unwrap(), "new 9.9.9");
        let left: Vec<_> = fs::read_dir(apps.path()).unwrap().map(|entry| entry.unwrap().file_name()).collect();
        assert_eq!(left, vec![APP_NAME], "暫存資料夾與舊版都刪掉");
    }
}
