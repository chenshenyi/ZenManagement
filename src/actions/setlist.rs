//! 演出清單的動作（`setlist` 子命令與演出清單頁）：讀出來、把改好的整份寫回。

use std::path::Path;

use super::{Report, finish};
use crate::library::Session;
use crate::library::setlist::{Change, apply as change_setlist};
use crate::paths::Local;
use crate::problem::{Outcome, Problem};
use crate::zen::setlist::{Loaded, Piece, Setlist};

/// 讀書庫與清單；清單裡的書依現在的檔案更新過
pub fn open(volume: &Path) -> Outcome<(Session, Loaded)> {
    let session = Session::open(volume)?;
    let mut loaded = Setlist::load(&session.layout)?;
    loaded.setlist.follow(&session.files);
    Ok((session, loaded))
}

/// 清單裡一首顯示的名稱；書檔不在時標明
pub fn title(session: &Session, piece: &Piece) -> String {
    if session.files.iter().any(|(_, id)| *id == piece.id) {
        let entry = session.catalog.books.iter().find(|entry| entry.id == piece.id);
        let values = entry.map_or_default(|entry| entry.values.clone());
        Session::title(&session.catalog, &piece.file, &values)
    } else {
        format!("{}（找不到書檔）", piece.file)
    }
}

/// 整份清單，一行一首；有分節時另外列出節
pub fn lines(session: &Session, setlist: &Setlist) -> Vec<String> {
    if setlist.concerts.is_empty() {
        return vec!["演出清單是空的。".to_owned()];
    }
    let mut lines = Vec::new();
    for (number, concert) in setlist.concerts.iter().enumerate() {
        lines.push(format!("場次 {}：{}", number + 1, concert.name));
        for (part, section) in concert.sections.iter().enumerate() {
            if concert.sections.len() > 1 || !section.name.is_empty() {
                lines.push(format!("  第 {} 節 {}", part + 1, section.name).trim_end().to_owned());
            }
            let pieces = section.books.iter().enumerate();
            lines.extend(pieces.map(|(index, piece)| format!("  {}. {}", index + 1, title(session, piece))));
        }
    }
    lines
}

/// 把整份清單寫回；`seen` 是改之前讀到的雜湊（期間被別處改過就拒絕）。預覽列出寫入後的清單
pub fn save(volume: &Path, setlist: &Setlist, seen: Option<&str>, apply: bool) -> Outcome<Report> {
    let (session, current) = open(volume)?;
    if current.seen.as_deref() != seen {
        return Err(Problem::Refused("Kobo 上的演出清單在讀取之後被改過，沒有寫入；請重新讀取後再試。".to_owned()));
    }
    setlist.check_zen(&session.layout)?;
    let mut shown = vec!["演出清單會改成：".to_owned()];
    shown.extend(lines(&session, setlist));
    if !apply {
        let pending = *setlist != current.setlist;
        return Ok(Report { lines: shown, pending });
    }
    let backup = setlist.store(&session.layout, &Local::from_environment()?, seen)?;
    let done = "演出清單已更新（Zen 主選單勾「演出清單」查看；需要支援演出清單的 Zen 版本）。";
    Ok(finish(shown, done, backup.as_deref(), "演出清單"))
}

/// 命令列的單一修改
pub fn edit(volume: &Path, change: &Change, apply: bool) -> Outcome<Report> {
    let (_, mut loaded) = open(volume)?;
    change_setlist(&mut loaded.setlist, change).map_err(|reason| Problem::Refused(format!("{reason}；沒有變更。")))?;
    save(volume, &loaded.setlist, loaded.seen.as_deref(), apply)
}
