//! Zen 在 Kobo 上的檔案位置（跟 Zen 的 `docs/formats.md` 一致）。Kobo 上 Zen 的 `HOME` 是磁碟根目錄（`/mnt/onboard`），
//! 資料照 XDG 放在以「.」開頭的資料夾，Kobo 不會掃描、不會匯入裡面的書。

use std::path::{Path, PathBuf};

/// 設定（`settings.toml`）
pub const CONFIG_RELATIVE: &str = ".config/zen";
/// 書庫資料（書檔、書目、閱讀進度、筆跡）
pub const DATA_RELATIVE: &str = ".local/share/zen";
/// 找書的快取（可以整個刪掉）
pub const CACHE_RELATIVE: &str = ".cache/zen";
/// 執行時的標記（`.reboot`、`.poweroff`、`.usb`；Zen 0.1.15 起不留記錄檔）
pub const STATE_RELATIVE: &str = ".local/state/zen";
/// 程式本身（NickelMenu 的慣例）
pub const PROGRAM_RELATIVE: &str = ".adds/zen";
pub const BOOKS_DIR: &str = "books";
pub const SCREENSAVER_DIR: &str = "screensaver";
pub const PROGRESS_DIR: &str = "progress";
pub const INK_DIR: &str = "ink";
pub const CATALOG_FILE: &str = "library.json";
pub const SETLIST_FILE: &str = "setlist.json";
pub const SETTINGS_FILE: &str = "settings.toml";

/// 某台 Kobo 上 Zen 的各個位置
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layout {
    pub volume: PathBuf,
    pub config: PathBuf,
    pub data: PathBuf,
    pub books: PathBuf,
    pub cache: PathBuf,
    pub state: PathBuf,
}

impl Layout {
    pub fn of(volume: &Path) -> Self {
        let data = volume.join(DATA_RELATIVE);
        Self {
            volume: volume.to_path_buf(),
            config: volume.join(CONFIG_RELATIVE),
            books: data.join(BOOKS_DIR),
            data,
            cache: volume.join(CACHE_RELATIVE),
            state: volume.join(STATE_RELATIVE),
        }
    }

    pub fn catalog(&self) -> PathBuf {
        self.data.join(CATALOG_FILE)
    }

    pub fn setlist(&self) -> PathBuf {
        self.data.join(SETLIST_FILE)
    }

    pub fn settings(&self) -> PathBuf {
        self.config.join(SETTINGS_FILE)
    }

    /// 一本書的閱讀進度、書籤與跳轉標記
    pub fn progress(&self, id: &str) -> PathBuf {
        self.data.join(PROGRESS_DIR).join(format!("{id}.json"))
    }

    /// 一本 PDF 的筆跡
    pub fn ink(&self, id: &str) -> PathBuf {
        self.data.join(INK_DIR).join(format!("{id}.json"))
    }

    /// 螢幕保護圖（Zen 休眠時挑一張）
    pub fn screensaver(&self) -> PathBuf {
        self.data.join(SCREENSAVER_DIR)
    }

    pub fn program(&self) -> PathBuf {
        self.volume.join(PROGRAM_RELATIVE)
    }

    /// 書檔相對於 `books/` 的路徑（以「/」分隔）轉成磁碟上的位置
    pub fn book(&self, relative: &str) -> PathBuf {
        relative.split('/').fold(self.books.clone(), |path, part| path.join(part))
    }

    /// Zen Management 會寫的資料夾（找中斷的暫存檔用）
    pub fn written_folders(&self) -> [&Path; 2] {
        [&self.config, &self.data]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_follow_xdg_under_the_volume() {
        let layout = Layout::of(Path::new("/Volumes/KOBOeReader"));
        assert_eq!(layout.settings(), Path::new("/Volumes/KOBOeReader/.config/zen/settings.toml"));
        assert_eq!(layout.catalog(), Path::new("/Volumes/KOBOeReader/.local/share/zen/library.json"));
        assert_eq!(layout.book("小說/甲.epub"), Path::new("/Volumes/KOBOeReader/.local/share/zen/books/小說/甲.epub"));
    }
}
