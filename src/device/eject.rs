//! 退出 Kobo（`diskutil eject`）：先用 `diskutil info -plist` 確認 `--volume` 是外接或可卸除磁碟的掛載點，
//! 不是就拒絕；只做一般退出，有程式佔用時照 diskutil 的原因回報，不強制退出。
//!
//! `--volume` 底下沒有 `.kobo` 資料夾（不是 Kobo）就不退出。
//!
//! 退出前另外找上次寫入中斷留下的暫存檔（`*.kobo-writing`）：Kobo 資料庫，以及 Zen 的設定與書庫資料夾裡的。
//! 資料庫的暫存檔在時主檔可能不完整，退出後 Kobo 會用目前的主檔開機，所以多一道確認
//! （CLI 是 `--ignore-interrupted`，視窗是確認對話框）。
//!
//! 「怎麼退出」「怎麼重新讀取」的說法（[`eject_how!`]、[`reload_how!`]）CLI 與視窗共用，同時寫視窗的按鈕與命令列。

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use crate::device::database::{STAGING_SUFFIX, staging_path};
use crate::device::layout::DB_RELATIVE;
use crate::maintenance::junk::walk_files;
use crate::problem::{Outcome, Problem};
use crate::zen::layout::Layout;

/// 怎麼退出 Kobo：視窗的按鈕與命令列都寫（字串常數用 `concat!` 組起來，視窗才換得掉）
macro_rules! eject_how {
    () => {
        "視窗左下角的「退出」，命令列：`mise run zen -- eject`"
    };
}
pub(crate) use eject_how;

/// 怎麼重新讀取：同 [`eject_how!`]
macro_rules! reload_how {
    () => {
        "視窗左下角的「重新讀取」，命令列：`mise run zen -- status`"
    };
}

/// 手動步驟的最後一步（資料庫、設定檔、書檔的還原失敗時）
pub const EJECT_STEP: &str = concat!("退出 Kobo（", eject_how!(), "）再拔 USB");

/// Kobo 的系統資料夾：`--volume` 底下要有它才退出
const KOBO_FOLDER: &str = ".kobo";
const DISKUTIL: &str = "diskutil";
const MOUNT_POINT_KEY: &str = "MountPoint";
/// 外接裝置或可卸除媒體（USB 連接的 Kobo 是 true，內建磁碟是 false）
const EXTERNAL_KEY: &str = "RemovableMediaOrExternalDevice";
const EJECTABLE_KEY: &str = "Ejectable";
/// `diskutil info -plist` 失敗時（例：路徑不是磁碟）原因在這個欄位
const ERROR_MESSAGE_KEY: &str = "ErrorMessage";
/// 退出成功後的提醒（視窗的側欄也顯示這句）
pub const EJECTED_NOTICE: &str = "已退出，可以拔掉 USB。";
const BUSY_HINT: &str = "請關掉正在使用 Kobo 上檔案的程式（例如開著 Kobo 資料夾的 Finder 視窗、預覽、停在 Kobo 資料夾的終端機）後再試一次；\
                         不會強制退出。";
const INTERRUPTED_HINT: &str =
    concat!("退出後 Kobo 會用目前的主檔開機；建議先重新讀取（", reload_how!(), "），照提示的步驟處理後再退出。");

/// `diskutil info -plist` 裡退出要看的欄位
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DiskInfo {
    pub mount_point: Option<String>,
    pub external: bool,
    pub ejectable: bool,
}

/// 從 `diskutil info -plist` 的 XML 取出最上層的欄位；缺的欄位當成 false／沒有
pub fn parse_disk_info(plist: &str) -> DiskInfo {
    DiskInfo {
        mount_point: plist_string(plist, MOUNT_POINT_KEY),
        external: plist_value(plist, EXTERNAL_KEY) == Some("<true/>"),
        ejectable: plist_value(plist, EJECTABLE_KEY) == Some("<true/>"),
    }
}

fn plist_string(plist: &str, key: &str) -> Option<String> {
    plist_value(plist, key).and_then(|value| value.strip_prefix("<string>")?.strip_suffix("</string>").map(unescape))
}

/// `<key>名稱</key>` 後面的下一個元素（`<true/>`、`<string>…</string>`）
fn plist_value<'plist>(plist: &'plist str, key: &str) -> Option<&'plist str> {
    let marker = format!("<key>{key}</key>");
    let rest = plist.get(plist.find(&marker)? + marker.len()..)?.trim_start();
    let end =
        if rest.starts_with("<string>") { rest.find("</string>")? + "</string>".len() } else { rest.find('>')? + 1 };
    rest.get(..end)
}

fn unescape(text: &str) -> String {
    text.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

/// 只有外接或可卸除、可退出、而且 `volume` 本身就是掛載點時才能退出；不能時回傳原因
pub fn check_ejectable(volume: &Path, info: &DiskInfo) -> Result<(), String> {
    let shown = volume.display();
    if info.mount_point.as_deref().map(Path::new) != Some(volume) {
        return Err(format!("{shown} 不是磁碟的掛載點，不退出。"));
    }
    if !info.external {
        return Err(format!("{shown} 在內建磁碟上（不是外接或可卸除的磁碟），不退出。"));
    }
    if !info.ejectable {
        return Err(format!("{shown} 是 macOS 標示為不能退出的磁碟，不退出。"));
    }
    Ok(())
}

fn is_staging(path: &Path) -> bool {
    path.file_name().is_some_and(|name| name.to_string_lossy().ends_with(STAGING_SUFFIX))
}

/// 上次寫入中斷留下的暫存檔：Kobo 資料庫的，以及 Zen 的設定、書目與書檔資料夾裡的，依路徑排序
pub fn interrupted_leftovers(volume: &Path) -> Vec<PathBuf> {
    let layout = Layout::of(volume);
    let database = staging_path(&volume.join(DB_RELATIVE));
    let mut zen: Vec<PathBuf> =
        layout.written_folders().into_iter().flat_map(walk_files).filter(|path| is_staging(path)).collect();
    zen.sort();
    Some(database).filter(|path| path.exists()).into_iter().chain(zen).collect()
}

/// 有中斷的暫存檔時的警告（相對於 `volume` 的路徑）
pub fn interrupted_lines(volume: &Path, leftovers: &[PathBuf]) -> Vec<String> {
    let mut lines = vec!["Kobo 上有上次寫入中斷留下的暫存檔：".to_owned()];
    lines.extend(leftovers.iter().map(|path| format!("  {}", path.strip_prefix(volume).unwrap_or(path).display())));
    lines.push(INTERRUPTED_HINT.to_owned());
    lines
}

/// 子行程的輸出（stdout、stderr 合在一起、去掉前後空白）；沒有輸出時寫結束碼
fn output_text(output: &Output) -> String {
    let text = format!("{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
    let trimmed = text.trim();
    if trimmed.is_empty() {
        format!("{DISKUTIL} 結束碼 {}", output.status.code().unwrap_or(-1))
    } else {
        trimmed.to_owned()
    }
}

fn diskutil(arguments: &[&str], volume: &Path) -> Outcome<Output> {
    Command::new(DISKUTIL)
        .args(arguments)
        .arg(volume)
        .output()
        .map_err(|error| Problem::Fatal(format!("無法執行 {DISKUTIL}：{error}")))
}

/// 確認可以退出後執行 `diskutil eject`，回傳 diskutil 的訊息。
/// 找不到 `volume`、diskutil 執行失敗或退出失敗是 `Fatal`；不是外接／可卸除磁碟的掛載點是 `Refused`
pub fn eject(volume: &Path) -> Outcome<String> {
    let shown = volume.display();
    if !volume.is_dir() {
        return Err(Problem::Fatal(format!("找不到 {shown}：Kobo 沒有連線（或已經退出）。")));
    }
    if !volume.join(KOBO_FOLDER).is_dir() {
        return Err(Problem::Refused(format!("{shown} 底下沒有 {KOBO_FOLDER} 資料夾，不是 Kobo，不退出。")));
    }
    let volume = fs::canonicalize(volume).map_err(|error| Problem::Fatal(format!("讀不到 {shown}：{error}")))?;
    let info = diskutil(&["info", "-plist"], &volume)?;
    let plist = String::from_utf8_lossy(&info.stdout);
    if !info.status.success() {
        let reason = plist_string(&plist, ERROR_MESSAGE_KEY).unwrap_or_else(|| output_text(&info));
        return Err(Problem::Refused(format!(
            "{shown} 不是外接或可卸除磁碟的掛載點（{DISKUTIL}：{reason}），不退出。"
        )));
    }
    check_ejectable(&volume, &parse_disk_info(&plist)).map_err(Problem::Refused)?;
    let ejected = diskutil(&["eject"], &volume)?;
    if !ejected.status.success() {
        return Err(Problem::Fatal(format!("退出 {shown} 失敗：{}\n{BUSY_HINT}", output_text(&ejected))));
    }
    Ok(output_text(&ejected))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plist(entries: &str) -> String {
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<plist version=\"1.0\">\n<dict>\n{entries}\n</dict>\n</plist>\n"
        )
    }

    const KOBO: &str = "\t<key>Ejectable</key>\n\t<true/>\n\t<key>EjectableOnly</key>\n\t<false/>\n\
                        \t<key>MountPoint</key>\n\t<string>/Volumes/KOBOeReader</string>\n\
                        \t<key>RemovableMediaOrExternalDevice</key>\n\t<true/>\n";

    #[test]
    fn reads_the_three_fields_and_ignores_similar_keys() {
        let info = parse_disk_info(&plist(KOBO));
        assert_eq!(
            info,
            DiskInfo { mount_point: Some("/Volumes/KOBOeReader".to_owned()), external: true, ejectable: true }
        );
        // 內建磁碟：EjectableOnly 為 true 也不算 Ejectable
        let internal = "<key>EjectableOnly</key><true/><key>Ejectable</key><false/>\
                        <key>MountPoint</key><string>/</string><key>RemovableMediaOrExternalDevice</key><false/>";
        assert_eq!(
            parse_disk_info(&plist(internal)),
            DiskInfo { mount_point: Some("/".to_owned()), external: false, ejectable: false }
        );
        assert_eq!(parse_disk_info(""), DiskInfo::default(), "沒有欄位");
        let escaped = "<key>MountPoint</key><string>/Volumes/A &amp; B</string>";
        assert_eq!(parse_disk_info(&plist(escaped)).mount_point.as_deref(), Some("/Volumes/A & B"));
        let failed = "<key>Error</key><true/><key>ErrorMessage</key><string>Could not find disk: /tmp</string>";
        assert_eq!(plist_string(&plist(failed), ERROR_MESSAGE_KEY).as_deref(), Some("Could not find disk: /tmp"));
    }

    #[test]
    fn only_an_external_ejectable_mount_point_is_ejected() {
        let volume = Path::new("/Volumes/KOBOeReader");
        let kobo = parse_disk_info(&plist(KOBO));
        assert_eq!(check_ejectable(volume, &kobo), Ok(()));
        let cases = [
            ("掛載點是上一層", DiskInfo { mount_point: Some("/".to_owned()), ..kobo.clone() }, "不是磁碟的掛載點"),
            ("沒有掛載點", DiskInfo { mount_point: None, ..kobo.clone() }, "不是磁碟的掛載點"),
            ("內建磁碟", DiskInfo { external: false, ..kobo.clone() }, "內建磁碟"),
            ("不能退出", DiskInfo { ejectable: false, ..kobo }, "不能退出"),
        ];
        for (name, info, reason) in cases {
            let result = check_ejectable(volume, &info);
            assert!(result.as_ref().is_err_and(|message| message.contains(reason)), "{name}：{result:?}");
        }
    }

    #[test]
    fn refuses_a_folder_without_kobo_folder() {
        let folder = tempfile::tempdir().unwrap();
        let refused = eject(folder.path()).unwrap_err();
        assert!(matches!(refused, Problem::Refused(_)) && refused.message().contains(".kobo"), "{refused:?}");
    }

    #[test]
    fn finds_leftovers_of_the_database_and_zen_folders() {
        let volume = tempfile::tempdir().unwrap();
        let root = volume.path();
        assert!(interrupted_leftovers(root).is_empty(), "什麼都沒有");
        for folder in [".kobo", ".config/zen", ".local/share/zen/books/小說", ".kobo/iink", "Books"] {
            fs::create_dir_all(root.join(folder)).unwrap();
        }
        for file in [
            ".kobo/KoboReader.sqlite.kobo-writing",
            ".config/zen/settings.toml.kobo-writing",
            ".local/share/zen/library.json.kobo-writing",
            ".local/share/zen/books/小說/書.epub.kobo-writing",
            ".local/share/zen/books/小說/書.epub",
            ".kobo/iink/不是我們的.kobo-writing",
            "Books/不是我們的.epub.kobo-writing",
        ] {
            fs::write(root.join(file), b"").unwrap();
        }
        let leftovers = interrupted_leftovers(root);
        let relative: Vec<_> = leftovers.iter().map(|path| path.strip_prefix(root).unwrap().to_owned()).collect();
        assert_eq!(
            relative,
            [
                ".kobo/KoboReader.sqlite.kobo-writing",
                ".config/zen/settings.toml.kobo-writing",
                ".local/share/zen/books/小說/書.epub.kobo-writing",
                ".local/share/zen/library.json.kobo-writing",
            ]
            .map(PathBuf::from),
            "只找 Kobo 資料庫與 Zen Management 會寫的資料夾"
        );
    }
}
