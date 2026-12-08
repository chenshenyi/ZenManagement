//! 這台電腦上的檔案位置，照 XDG Base Directory：環境變數（絕對路徑）優先，否則用預設（macOS 也一樣，不用 `~/Library`）。
//!
//! | 種類 | 環境變數 | 預設 | 放什麼 |
//! | --- | --- | --- | --- |
//! | 設定 | `XDG_CONFIG_HOME` | `~/.config` | `zen-management/ui.json`（視窗設定） |
//! | 資料 | `XDG_DATA_HOME` | `~/.local/share` | `zen-management/backups/{db,catalog,settings}`（備份） |
//!
//! 從 Kobo 移除的書與檔案放 `~/zen-removed/<日期>/`（給人翻找的資料夾，不是程式資料）。

use std::env;
use std::ffi::OsString;
use std::fs;
use std::io;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};

use crate::problem::{Outcome, Problem};

/// 每個 XDG 資料夾底下這個工具的資料夾
pub const APP_DIR: &str = "zen-management";
const BACKUPS_DIR: &str = "backups";
/// Kobo 資料庫的備份（`KoboReader-<時間>.sqlite`）
pub const DB_BACKUP_DIR: &str = "db";
/// Zen 書目（`library.json`）的備份
pub const CATALOG_BACKUP_DIR: &str = "catalog";
/// Zen 設定（`settings.toml`）的備份
pub const SETTINGS_BACKUP_DIR: &str = "settings";
const HOME_PREFIX: &str = "~";
/// 從 Kobo 移除的書與檔案（相對於家目錄）
pub const REMOVED_DIR: &str = "zen-removed";

/// 這台電腦上要寫的位置：備份與從 Kobo 移除的東西（測試換成暫存目錄，不寫真的家目錄）
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Local {
    /// `<資料>/zen-management/backups`
    pub backups: PathBuf,
    /// `~/zen-removed`（底下再分日期）
    pub removed: PathBuf,
}

impl Local {
    pub fn from_environment() -> Outcome<Self> {
        Ok(Self { backups: backups_dir()?, removed: home()?.join(REMOVED_DIR) })
    }

    #[cfg(test)]
    pub fn under(root: &Path) -> Self {
        Self { backups: root.join("backups"), removed: root.join("removed") }
    }
}

/// 用到的 XDG 資料夾
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Config,
    Data,
}

impl Kind {
    pub const fn variable(self) -> &'static str {
        match self {
            Self::Config => "XDG_CONFIG_HOME",
            Self::Data => "XDG_DATA_HOME",
        }
    }

    /// 沒設環境變數時，相對於家目錄的預設位置
    pub const fn default_relative(self) -> &'static str {
        match self {
            Self::Config => ".config",
            Self::Data => ".local/share",
        }
    }
}

/// 這種資料夾的位置：環境變數是非空的絕對路徑就用它（XDG 規定相對路徑要忽略），否則用預設
pub fn base(kind: Kind, home: &Path, lookup: impl Fn(&str) -> Option<OsString>) -> PathBuf {
    lookup(kind.variable())
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .unwrap_or_else(|| home.join(kind.default_relative()))
}

pub fn home() -> Outcome<PathBuf> {
    env::home_dir().ok_or_else(|| Problem::Fatal("找不到家目錄，無法決定備份與設定的位置".to_owned()))
}

/// 這個工具在這種資料夾裡的位置（`<base>/zen-management`）
pub fn app_dir(kind: Kind) -> Outcome<PathBuf> {
    Ok(base(kind, &home()?, |name| env::var_os(name)).join(APP_DIR))
}

/// 備份的根目錄：`<資料>/zen-management/backups`
pub fn backups_dir() -> Outcome<PathBuf> {
    Ok(app_dir(Kind::Data)?.join(BACKUPS_DIR))
}

/// 備份與設定的資料夾只給自己讀寫
const PRIVATE_DIRECTORY_MODE: u32 = 0o700;

/// 建立資料夾（含上層），新建的都是 0700；已存在的不改
pub fn create_private_dir(path: &Path) -> io::Result<()> {
    fs::DirBuilder::new().recursive(true).mode(PRIVATE_DIRECTORY_MODE).create(path)
}

/// 顯示用：家目錄寫成 `~`
pub fn display_in(path: &Path, home: &Path) -> String {
    path.strip_prefix(home).map_or_else(
        |_| path.display().to_string(),
        |rest| {
            if rest.as_os_str().is_empty() {
                HOME_PREFIX.to_owned()
            } else {
                format!("{HOME_PREFIX}/{}", rest.display())
            }
        },
    )
}

/// 顯示用（找不到家目錄時照寫完整路徑）
pub fn display(path: &Path) -> String {
    env::home_dir().map_or_else(|| path.display().to_string(), |home| display_in(path, &home))
}

/// 備份資料夾底下某個子資料夾的顯示名稱，結尾帶「/」
pub fn backups_label(child: &str) -> String {
    backups_dir().map_or_else(
        |_| format!("{APP_DIR}/{BACKUPS_DIR}/{child}/"),
        |directory| format!("{}/", display(&directory.join(child))),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn environment_wins_only_when_absolute() {
        let home = Path::new("/Users/someone");
        let set = |value: &'static str| move |_: &str| Some(OsString::from(value));
        assert_eq!(base(Kind::Data, home, |_| None), Path::new("/Users/someone/.local/share"));
        assert_eq!(base(Kind::Config, home, |_| None), Path::new("/Users/someone/.config"));
        assert_eq!(base(Kind::Data, home, set("/data")), Path::new("/data"));
        assert_eq!(base(Kind::Data, home, set("relative/dir")), Path::new("/Users/someone/.local/share"));
    }

    #[test]
    fn home_is_shown_as_tilde() {
        let home = Path::new("/Users/someone");
        assert_eq!(display_in(Path::new("/Users/someone/.config/zen-management"), home), "~/.config/zen-management");
        assert_eq!(display_in(home, home), "~");
    }
}
