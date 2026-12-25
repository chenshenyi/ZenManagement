//! Kobo 磁碟的目錄結構與路徑轉換。

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use nix::sys::statvfs::statvfs;

use crate::device::report::DiskUsage;
use crate::problem::{Outcome, Problem};

pub const DEFAULT_VOLUME: &str = "/Volumes/KOBOeReader";
pub const DB_RELATIVE: &str = ".kobo/KoboReader.sqlite";
pub const ONBOARD_PREFIX: &str = "file:///mnt/onboard/";
pub const BOOKS_DIR: &str = "Books";
pub const APPLEDOUBLE_PREFIX: &str = "._";
pub const WAL_SUFFIX: &str = "-wal";
pub const SHM_SUFFIX: &str = "-shm";
/// SQLite WAL 檔頭長度；比它短的 WAL 不含任何交易
pub const WAL_HEADER_BYTES: u64 = 32;

/// 側載書的 `ContentID` 轉成相對於磁碟根目錄的路徑；書城書回傳 None
pub fn relative_path(content_id: &str) -> Option<&str> {
    content_id.strip_prefix(ONBOARD_PREFIX)
}

/// 以「/」分開的路徑元件（略過空元件與「.」，同 `PurePosixPath.parts`）
pub fn posix_parts(relative: &str) -> Vec<&str> {
    relative.split('/').filter(|part| !part.is_empty() && *part != ".").collect()
}

/// 路徑的最後一個元件（檔名）
pub fn posix_name(relative: &str) -> &str {
    posix_parts(relative).last().copied().unwrap_or("")
}

/// 檔名去掉最後一個副檔名（同 `PurePosixPath.stem`：`a.kepub.epub` → `a.kepub`、`.hidden` 不變）
pub fn posix_stem(relative: &str) -> &str {
    split_suffix(posix_name(relative)).0
}

/// Kobo 的 kepub 是雙重副檔名，兩段都算副檔名
const KEPUB_SUFFIX: &str = ".kepub.epub";

/// 書的檔名去掉副檔名：`.kepub.epub` 整段去掉（不分大小寫），其他同 [`posix_stem`]
pub fn book_stem(relative: &str) -> &str {
    let name = posix_name(relative);
    let cut = name.len().saturating_sub(KEPUB_SUFFIX.len());
    match (name.get(..cut), name.get(cut..)) {
        (Some(stem), Some(suffix)) if !stem.is_empty() && suffix.eq_ignore_ascii_case(KEPUB_SUFFIX) => stem,
        _ => posix_stem(relative),
    }
}

/// 把檔名拆成（stem, suffix）；開頭或結尾的「.」不算副檔名
fn split_suffix(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(index) if index > 0 && index + 1 < name.len() => name.split_at(index),
        _ => (name, ""),
    }
}

/// 在檔名後面接上字串（不用 `with_extension`：名稱含「.」會被截斷）
pub fn sidecar(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(suffix);
    path.with_file_name(name)
}

pub fn database_path(volume: &Path) -> Outcome<PathBuf> {
    let database = volume.join(DB_RELATIVE);
    if database.is_file() {
        Ok(database)
    } else {
        Err(Problem::Fatal(format!("找不到 {}，請確認 Kobo 已用 USB 連線並掛載。", database.display())))
    }
}

/// 磁碟容量（同 `shutil.disk_usage`：已用＝總量－未配置，剩餘＝一般使用者可用）
pub fn disk_usage(volume: &Path) -> Outcome<DiskUsage> {
    let stat =
        statvfs(volume).map_err(|error| Problem::Fatal(format!("讀取 {} 的容量失敗：{error}", volume.display())))?;
    let block = stat.fragment_size();
    let blocks = u64::from(stat.blocks());
    Ok(DiskUsage {
        total: blocks * block,
        used: (blocks - u64::from(stat.blocks_free())) * block,
        free: u64::from(stat.blocks_available()) * block,
    })
}

/// 檔名已被用掉時加「 (2)」「 (3)」…（加在副檔名前）。FAT 不分大小寫，只有大小寫不同也算用掉
pub fn unique_name(wanted: &str, taken: &BTreeSet<String>) -> String {
    let lower: BTreeSet<String> = taken.iter().map(|name| name.to_lowercase()).collect();
    let free = |name: &str| !lower.contains(&name.to_lowercase());
    if free(wanted) {
        return wanted.to_owned();
    }
    let (stem, suffix) = wanted.rfind('.').map_or((wanted, ""), |dot| wanted.split_at(dot));
    (2..=taken.len() + 2)
        .map(|number| format!("{stem} ({number}){suffix}"))
        .find(|name| free(name))
        .unwrap_or_else(|| wanted.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_path_of_sideloaded_and_store_books() {
        assert_eq!(relative_path("file:///mnt/onboard/Books/春演-山谷之歌.pdf"), Some("Books/春演-山谷之歌.pdf"));
        assert_eq!(relative_path("0a1b2c3d-0000-4000-8000-000000000001"), None);
    }

    #[test]
    fn stem_follows_pure_posix_path() {
        for (relative, stem) in [
            ("Books/書海奇航.kepub.epub", "書海奇航.kepub"),
            ("a.pdf", "a"),
            (".hidden", ".hidden"),
            ("noext", "noext"),
            ("trailing.", "trailing."),
        ] {
            assert_eq!(posix_stem(relative), stem, "{relative}");
        }
    }

    #[test]
    fn book_stem_drops_the_whole_kepub_suffix() {
        for (relative, stem) in [
            ("Books/書海奇航.kepub.epub", "書海奇航"),
            ("Books/A.KEPUB.EPUB", "A"),
            ("a.epub", "a"),
            ("a.pdf", "a"),
            (".kepub.epub", ".kepub"),
            ("kepub.epub", "kepub"),
        ] {
            assert_eq!(book_stem(relative), stem, "{relative}");
        }
    }

    #[test]
    fn sidecar_appends_to_name() {
        assert_eq!(
            sidecar(Path::new("/v/.kobo/KoboReader.sqlite"), WAL_SUFFIX),
            PathBuf::from("/v/.kobo/KoboReader.sqlite-wal")
        );
    }

    #[test]
    fn unique_names_ignore_case() {
        let taken = BTreeSet::from(["Song.PDF".to_owned(), "song (2).pdf".to_owned()]);
        assert_eq!(unique_name("song.pdf", &taken), "song (3).pdf");
        assert_eq!(unique_name("other.pdf", &taken), "other.pdf");
    }
}
