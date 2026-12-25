//! Zen 的演出清單（`setlist.json`）：Zen Management 寫、Zen 只讀。分成場次，場次分成節，每一節依曲序列書。
//! 格式見 Zen 的 `docs/formats.md`「setlist.json」，兩邊要一致。
//! 第 1 版只有場次；每場只有一個沒有名稱的節時照舊寫第 1 版，舊的 Zen 也讀得到。

use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::device::database::backup::BackupNaming;
use crate::paths::{Local, SETLIST_BACKUP_DIR};
use crate::problem::{Outcome, Problem};
use crate::zen::layout::Layout;
use crate::zen::storage::{self, fingerprint};
use crate::zen::support;

/// 這版讀寫的最新格式
pub const VERSION: u32 = 2;
/// 第一個讀得懂第 2 版（分節）的 Zen
pub const SECTIONS_MIN_ZEN: &str = "0.1.17";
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

/// 一節；第 1 版的場次也長這樣
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Section {
    /// 可以是空的（不顯示標題）
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub books: Vec<Piece>,
}

/// 一個場次；至少有一節
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Concert {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub sections: Vec<Section>,
}

impl Concert {
    /// 只有一個沒有名稱的節
    const fn is_plain(&self) -> bool {
        matches!(self.sections.as_slice(), [section] if section.name.is_empty())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Setlist {
    pub concerts: Vec<Concert>,
}

/// 檔案的內容：第 1 版是 `sections`（場次），第 2 版是 `concerts`
#[derive(Debug, Default, Serialize, Deserialize)]
struct File {
    #[serde(default)]
    version: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sections: Option<Vec<Section>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    concerts: Option<Vec<Concert>>,
}

/// 讀到的清單與讀取時的雜湊（寫回前比對，沒有檔案是 None）
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Loaded {
    pub setlist: Setlist,
    pub seen: Option<String>,
}

impl From<File> for Setlist {
    fn from(file: File) -> Self {
        let mut concerts = file.concerts.unwrap_or_else(|| {
            let old = file.sections.unwrap_or_default().into_iter();
            old.map(|Section { name, books }| Concert { name, sections: vec![Section { name: String::new(), books }] })
                .collect()
        });
        for concert in &mut concerts {
            if concert.sections.is_empty() {
                concert.sections.push(Section::default());
            }
        }
        Self { concerts }
    }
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
                return Ok(Loaded { setlist: Self::default(), seen: None });
            }
            Err(error) => return Err(Problem::Fatal(format!("讀不到 {shown}：{error}"))),
        };
        let file: File = serde_json::from_slice(&bytes)
            .map_err(|error| Problem::Refused(format!("{shown} 格式錯誤，沒有變更：{error}")))?;
        if file.version > VERSION {
            return Err(Problem::Refused(format!(
                "{shown} 是較新的格式（第 {} 版），請更新 Zen Management。",
                file.version
            )));
        }
        Ok(Loaded { setlist: file.into(), seen })
    }

    /// 依書檔資料夾現在的內容（`(路徑, 識別碼)`）更新每一首：書被改名就換路徑，內容換過就換識別碼。
    /// 兩個都對不到的原樣留著（書加回來就接得上）
    pub fn follow(&mut self, files: &[(String, String)]) {
        let sections = self.concerts.iter_mut().flat_map(|concert| &mut concert.sections);
        for piece in sections.flat_map(|section| &mut section.books) {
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

    /// 有分節（要寫第 2 版）時，Kobo 上的 Zen 要讀得懂
    pub fn check_zen(&self, layout: &Layout) -> Outcome {
        if self.concerts.iter().all(Concert::is_plain) {
            return Ok(());
        }
        support::check_at_least(&layout.volume, SECTIONS_MIN_ZEN)
    }

    fn to_file(&self) -> File {
        if self.concerts.iter().all(Concert::is_plain) {
            let flat = self.concerts.iter().map(|concert| Section {
                name: concert.name.clone(),
                books: concert.sections.iter().flat_map(|section| section.books.clone()).collect(),
            });
            File { version: 1, sections: Some(flat.collect()), concerts: None }
        } else {
            File { version: VERSION, sections: None, concerts: Some(self.concerts.clone()) }
        }
    }

    /// 寫回 Kobo；成功時回傳備份（原本沒有檔案時是 None）
    pub fn store(&self, layout: &Layout, local: &Local, seen: Option<&str>) -> Outcome<Option<PathBuf>> {
        self.check_zen(layout)?;
        let mut bytes =
            serde_json::to_vec_pretty(&self.to_file()).map_err(|error| Problem::Fatal(error.to_string()))?;
        bytes.push(b'\n');
        let backups = local.backups.join(SETLIST_BACKUP_DIR);
        let target = layout.setlist();
        storage::write(&storage::Write { target: &target, bytes: &bytes, seen, backups: &backups, naming: NAMING })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::zen::support::install_zen;

    fn piece(id: &str, file: &str) -> Piece {
        Piece { id: id.to_owned(), file: file.to_owned() }
    }

    fn concert(sections: &[(&str, &str)]) -> Concert {
        let sections = sections
            .iter()
            .map(|(name, id)| Section { name: (*name).to_owned(), books: vec![piece(id, id)] })
            .collect();
        Concert { name: "一".to_owned(), sections }
    }

    #[test]
    fn pieces_follow_renamed_and_replaced_books() {
        let books = vec![piece("甲", "舊名.pdf"), piece("舊碼", "乙.pdf"), piece("丙", "丙.pdf")];
        let sections = vec![Section { name: String::new(), books }];
        let mut setlist = Setlist { concerts: vec![Concert { name: "一".to_owned(), sections }] };
        setlist.follow(&[("新名.pdf".to_owned(), "甲".to_owned()), ("乙.pdf".to_owned(), "新碼".to_owned())]);
        assert_eq!(
            setlist.concerts[0].sections[0].books,
            [piece("甲", "新名.pdf"), piece("新碼", "乙.pdf"), piece("丙", "丙.pdf")]
        );
    }

    #[test]
    fn newer_or_broken_files_are_not_overwritten() {
        let folder = tempfile::tempdir().unwrap();
        let layout = Layout::of(folder.path());
        assert_eq!(Setlist::load(&layout).unwrap().seen, None);
        fs::create_dir_all(&layout.data).unwrap();
        for text in ["{", r#"{"version": 3}"#] {
            fs::write(layout.setlist(), text).unwrap();
            assert!(Setlist::load(&layout).is_err(), "{text}");
        }
    }

    #[test]
    fn sections_need_a_newer_zen_and_round_trip() {
        let folder = tempfile::tempdir().unwrap();
        let layout = Layout::of(folder.path());
        let local = Local::under(&folder.path().join("mac"));
        fs::create_dir_all(&layout.data).unwrap();
        fs::write(layout.setlist(), r#"{"version":1,"sections":[{"name":"一","books":[{"id":"甲","file":"甲"}]}]}"#)
            .unwrap();
        install_zen(folder.path(), "0.1.16");
        let loaded = Setlist::load(&layout).unwrap();
        assert_eq!(loaded.setlist.concerts, [concert(&[("", "甲")])]);
        loaded.setlist.store(&layout, &local, loaded.seen.as_deref()).unwrap();
        assert!(fs::read_to_string(layout.setlist()).unwrap().contains("\"version\": 1"), "沒分節照舊寫第 1 版");

        let split = Setlist { concerts: vec![concert(&[("上半", "甲"), ("下半", "乙")])] };
        let before = Setlist::load(&layout).unwrap().seen;
        assert!(split.store(&layout, &local, before.as_deref()).is_err(), "Zen 太舊");
        assert_eq!(Setlist::load(&layout).unwrap().seen, before, "檔案沒有變");
        install_zen(folder.path(), SECTIONS_MIN_ZEN);
        split.store(&layout, &local, before.as_deref()).unwrap();
        assert_eq!(Setlist::load(&layout).unwrap().setlist, split);
    }
}
