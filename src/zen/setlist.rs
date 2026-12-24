//! Zen 的演出清單（`setlist.json`）：Zen Management 寫、Zen 只讀。分成場次，每個場次依曲序列書。
//! 格式見 Zen 的 `docs/formats.md`「setlist.json」，兩邊要一致。

use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::device::database::backup::BackupNaming;
use crate::paths::{Local, SETLIST_BACKUP_DIR};
use crate::problem::{Outcome, Problem};
use crate::zen::layout::Layout;
use crate::zen::storage::{self, fingerprint};

/// 這版讀寫的格式
pub const VERSION: u32 = 1;
const NAMING: BackupNaming = BackupNaming { prefix: "setlist-", suffix: ".json" };

/// 清單裡的一首
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Piece {
    /// 書檔內容算出的識別碼
    pub id: String,
    /// 相對於 `books/`；識別碼對不到時 Zen 用這個找
    #[serde(default)]
    pub file: String,
}

/// 一個場次
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Section {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub books: Vec<Piece>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Setlist {
    #[serde(default)]
    pub version: u32,
    #[serde(default)]
    pub sections: Vec<Section>,
}

/// 讀到的清單與讀取時的雜湊（寫回前比對，沒有檔案是 None）
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Loaded {
    pub setlist: Setlist,
    pub seen: Option<String>,
}

impl Setlist {
    /// 沒有檔案是空的清單；格式錯或版本較新時拒絕（避免寫回時弄丟內容）
    pub fn load(layout: &Layout) -> Outcome<Loaded> {
        let path = layout.setlist();
        let shown = path.display();
        let seen = fingerprint(&path)?;
        let bytes = match fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == ErrorKind::NotFound => {
                return Ok(Loaded { setlist: Self { version: VERSION, ..Self::default() }, seen: None });
            }
            Err(error) => return Err(Problem::Fatal(format!("讀不到 {shown}：{error}"))),
        };
        let setlist: Self = serde_json::from_slice(&bytes)
            .map_err(|error| Problem::Refused(format!("{shown} 格式錯誤，沒有變更：{error}")))?;
        if setlist.version > VERSION {
            return Err(Problem::Refused(format!(
                "{shown} 是較新的格式（第 {} 版），請更新 Zen Management。",
                setlist.version
            )));
        }
        Ok(Loaded { setlist, seen })
    }

    /// 依書檔資料夾現在的內容（`(路徑, 識別碼)`）更新每一首：書被改名就換路徑，內容換過就換識別碼。
    /// 兩個都對不到的原樣留著（書加回來就接得上）
    pub fn follow(&mut self, files: &[(String, String)]) {
        for piece in self.sections.iter_mut().flat_map(|section| &mut section.books) {
            let found = files
                .iter()
                .find(|(_, id)| *id == piece.id)
                .or_else(|| files.iter().find(|(file, _)| *file == piece.file));
            if let Some((file, id)) = found {
                piece.file.clone_from(file);
                piece.id.clone_from(id);
            }
        }
    }

    /// 寫回 Kobo；成功時回傳備份（原本沒有檔案時是 None）
    pub fn store(&self, layout: &Layout, local: &Local, seen: Option<&str>) -> Outcome<Option<PathBuf>> {
        let mut setlist = self.clone();
        setlist.version = VERSION;
        let mut bytes = serde_json::to_vec_pretty(&setlist).map_err(|error| Problem::Fatal(error.to_string()))?;
        bytes.push(b'\n');
        let backups = local.backups.join(SETLIST_BACKUP_DIR);
        let target = layout.setlist();
        storage::write(&storage::Write { target: &target, bytes: &bytes, seen, backups: &backups, naming: NAMING })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pieces_follow_renamed_and_replaced_books() {
        let piece = |id: &str, file: &str| Piece { id: id.to_owned(), file: file.to_owned() };
        let books = vec![piece("甲", "舊名.pdf"), piece("舊碼", "乙.pdf"), piece("丙", "丙.pdf")];
        let mut setlist = Setlist { version: 1, sections: vec![Section { name: "一".to_owned(), books }] };
        setlist.follow(&[("新名.pdf".to_owned(), "甲".to_owned()), ("乙.pdf".to_owned(), "新碼".to_owned())]);
        assert_eq!(
            setlist.sections[0].books,
            [piece("甲", "新名.pdf"), piece("新碼", "乙.pdf"), piece("丙", "丙.pdf")]
        );
    }

    #[test]
    fn newer_or_broken_files_are_not_overwritten() {
        let folder = tempfile::tempdir().unwrap();
        let layout = Layout::of(folder.path());
        assert_eq!(Setlist::load(&layout).unwrap().seen, None);
        fs::create_dir_all(&layout.data).unwrap();
        for text in ["{", r#"{"version": 2}"#] {
            fs::write(layout.setlist(), text).unwrap();
            assert!(Setlist::load(&layout).is_err(), "{text}");
        }
    }
}
