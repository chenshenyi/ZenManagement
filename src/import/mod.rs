//! 匯入書到 Zen 的書庫：EPUB、PDF 原樣（PDF 可選最佳化），txt 轉成 UTF-8、預設簡轉繁、再用 kaf-cli 轉成 EPUB。
//! 轉檔在電腦上的暫存目錄做，Kobo 上只放成品；書檔與書目同一次寫好（指定的欄位值一起寫進書目），
//! Zen 直接讀自己的書目，不用像 Kobo 原廠書庫那樣先退出、重新連線才能整理。

pub mod converters;
pub mod pdf;
#[cfg(test)]
mod tests;
pub mod tools;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::slice;

use jiff::Timestamp;

use crate::device::layout::{book_stem, disk_usage};
use crate::device::report::format_size;
use crate::library::Session;
use crate::library::values::{Mode, set};
use crate::paths::Local;
use crate::problem::{Outcome, Problem};
use crate::zen::books::{copy_in, remove_copies};
use crate::zen::catalog::Entry;
use crate::zen::identity;
use converters::{TextEncoding, convert_file_to_traditional, to_traditional, to_utf8, txt_to_epub};
use pdf::{is_optimized, optimize_pdf};
use tools::{Tool, find_tools, require_tool};

const SPACE_HEADROOM_BYTES: u64 = 16 * 1024 * 1024;

/// 匯入的選項
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Options {
    /// txt 的編碼
    pub encoding: TextEncoding,
    /// txt 簡轉繁（OpenCC s2twp）
    pub traditional: bool,
    /// PDF 裁白邊、每頁畫成 Sage 螢幕大小的灰階圖
    pub optimize_pdf: bool,
    /// 放在 Zen 書檔資料夾的哪個子資料夾（以「/」分隔，空白是最上層）
    pub folder: String,
    /// 每本書都寫的欄位值：(欄位, 值)
    pub values: Vec<(String, String)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Epub,
    Pdf,
    Txt,
}

impl Format {
    fn of(path: &Path) -> Option<Self> {
        let extension = path.extension()?.to_string_lossy().to_lowercase();
        match extension.as_str() {
            "epub" => Some(Self::Epub),
            "pdf" => Some(Self::Pdf),
            "txt" => Some(Self::Txt),
            _ => None,
        }
    }
}

/// 一本要匯入的書
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub source: PathBuf,
    pub format: Format,
    /// 相對於 Zen 的 `books/`
    pub target: String,
}

/// 檔名已被用掉時加「 (2)」
fn unique(wanted: &str, taken: &BTreeSet<String>) -> String {
    if !taken.contains(wanted) {
        return wanted.to_owned();
    }
    let (stem, suffix) = wanted.rfind('.').map_or((wanted, ""), |dot| wanted.split_at(dot));
    (2..=taken.len() + 2)
        .map(|number| format!("{stem} ({number}){suffix}"))
        .find(|name| !taken.contains(name))
        .unwrap_or_default()
}

/// 檢查來源、欄位值與工具，算出放在哪；不寫任何東西
pub fn plan(session: &Session, sources: &[PathBuf], options: &Options) -> Outcome<Vec<Item>> {
    let folder: Vec<&str> = options.folder.split('/').map(str::trim).filter(|part| !part.is_empty()).collect();
    if folder.iter().any(|part| part.starts_with('.') || *part == "..") {
        return Err(Problem::Usage(format!("資料夾不能以「.」開頭：{}", options.folder)));
    }
    // 欄位值先在一份複本上試寫，有錯在預覽就擋下
    let mut trial = session.catalog.clone();
    trial.books.push(Entry { id: String::new(), file: String::new(), added: 0, values: BTreeMap::new() });
    let last = trial.books.len() - 1;
    for (field, value) in &options.values {
        set(&mut trial, last, field, Mode::Add, slice::from_ref(value)).map_err(Problem::Usage)?;
    }
    let tools = find_tools();
    let has_txt = sources.iter().any(|source| Format::of(source) == Some(Format::Txt));
    let opencc = if has_txt {
        require_tool(tools.kaf_cli.as_deref(), Tool::KafCli)?;
        options.traditional.then(|| require_tool(tools.opencc.as_deref(), Tool::OpenCc)).transpose()?
    } else {
        None
    };
    let mut taken: BTreeSet<String> = session.files.iter().map(|(file, _)| file.clone()).collect();
    let mut items = Vec::new();
    for source in sources {
        let shown = source.display();
        let format = Format::of(source).ok_or_else(|| Problem::Usage(format!("只能匯入 EPUB、PDF、txt：{shown}")))?;
        if !source.is_file() {
            return Err(Problem::Usage(format!("找不到 {shown}")));
        }
        let name = source.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let name = match (format, opencc) {
            // 簡轉繁時檔名也轉（txt 轉出來的 EPUB 書名同樣是繁體）
            (Format::Txt, Some(opencc)) => format!("{}.epub", to_traditional(opencc, book_stem(&name))?.trim()),
            (Format::Txt, None) => format!("{}.epub", book_stem(&name)),
            (Format::Epub | Format::Pdf, _) => name,
        };
        let wanted = folder.iter().copied().chain([name.as_str()]).collect::<Vec<_>>().join("/");
        let target = unique(&wanted, &taken);
        taken.insert(target.clone());
        items.push(Item { source: source.clone(), format, target });
    }
    Ok(items)
}

pub fn lines(items: &[Item], options: &Options) -> Vec<String> {
    let mut lines: Vec<String> = items
        .iter()
        .map(|item| {
            let how = match item.format {
                Format::Pdf if options.optimize_pdf => "（PDF 最佳化）",
                Format::Epub | Format::Pdf => "",
                Format::Txt if options.traditional => "（txt 轉繁體 EPUB）",
                Format::Txt => "（txt 轉 EPUB）",
            };
            format!("匯入 {} → {}{how}", item.source.display(), item.target)
        })
        .collect();
    if !options.values.is_empty() {
        let values: Vec<String> = options.values.iter().map(|(field, value)| format!("{field}：{value}")).collect();
        lines.push(format!("每本書的欄位：{}", values.join("、")));
    }
    lines
}

/// 在電腦上的暫存目錄做好要放進 Kobo 的檔
fn prepare(item: &Item, options: &Options, work: &Path) -> Outcome<PathBuf> {
    match item.format {
        Format::Epub => Ok(item.source.clone()),
        Format::Pdf if !options.optimize_pdf => Ok(item.source.clone()),
        Format::Pdf => {
            let bytes = fs::read(&item.source)
                .map_err(|error| Problem::Fatal(format!("讀不到 {}：{error}", item.source.display())))?;
            if is_optimized(&bytes) {
                return Ok(item.source.clone());
            }
            let output = work.join("optimized.pdf");
            optimize_pdf(&item.source, &output)?;
            Ok(output)
        }
        Format::Txt => {
            let tools = find_tools();
            let kaf_cli = require_tool(tools.kaf_cli.as_deref(), Tool::KafCli)?;
            let title = book_stem(&item.target).rsplit('/').next().unwrap_or_default().to_owned();
            let bytes = fs::read(&item.source)
                .map_err(|error| Problem::Fatal(format!("讀不到 {}：{error}", item.source.display())))?;
            let utf8 = to_utf8(&bytes, options.encoding).map_err(|reason| {
                Problem::Fatal(format!("{} 的編碼判斷不出來：{reason}（用 --encoding 指定）", item.source.display()))
            })?;
            let text = work.join(format!("{title}.txt"));
            fs::write(&text, utf8).map_err(|error| Problem::Fatal(error.to_string()))?;
            if options.traditional {
                let opencc = require_tool(tools.opencc.as_deref(), Tool::OpenCc)?;
                let converted = work.join(format!("{title}.繁.txt"));
                convert_file_to_traditional(opencc, &text, &converted)?;
                fs::rename(&converted, &text).map_err(|error| Problem::Fatal(error.to_string()))?;
            }
            // 書名是放進 Kobo 的檔名（簡轉繁時已經轉過）；一律明確帶 -author（kaf-cli 沒帶時寫 YSTYLE），作者交給 Zen 的自訂欄位
            txt_to_epub(kaf_cli, &text, &title, "", None)
        }
    }
}

/// 匯入；回傳略過的（已經在書庫的）書
pub fn apply(session: &Session, items: &[Item], options: &Options, local: &Local) -> Outcome<Vec<String>> {
    let mut catalog = session.catalog.clone();
    let mut known: BTreeSet<String> = session.files.iter().map(|(_, id)| id.clone()).collect();
    known.extend(catalog.books.iter().map(|entry| entry.id.clone()));
    let added = u64::try_from(Timestamp::now().as_second()).unwrap_or_default();
    let mut prepared: Vec<(PathBuf, &Item, tempfile::TempDir)> = Vec::new();
    let mut skipped = Vec::new();
    for item in items {
        let work = tempfile::tempdir().map_err(|error| Problem::Fatal(error.to_string()))?;
        let file = prepare(item, options, work.path())?;
        let id = identity::of_file(&file).map_err(|error| Problem::Fatal(error.to_string()))?;
        if !known.insert(id) {
            skipped.push(format!("{}（已經在 Zen 書庫）", item.source.display()));
            continue;
        }
        prepared.push((file, item, work));
    }
    let needed: u64 =
        prepared.iter().filter_map(|(file, _, _)| fs::metadata(file).ok()).map(|metadata| metadata.len()).sum();
    let free = disk_usage(&session.layout.volume)?.free;
    if free < needed + SPACE_HEADROOM_BYTES {
        return Err(Problem::Refused(format!(
            "Kobo 的空間不夠：要 {}，剩 {}；什麼都沒有匯入。",
            format_size(needed),
            format_size(free)
        )));
    }
    let mut copied = Vec::new();
    for (file, item, _) in &prepared {
        let target = session.layout.book(&item.target);
        if let Err(reason) = copy_in(file, &target) {
            remove_copies(&copied);
            return Err(Problem::Fatal(format!(
                "複製 {} 到 Kobo 失敗：{reason}；什麼都沒有匯入。",
                item.source.display()
            )));
        }
        copied.push(target);
        let id = identity::of_file(file).map_err(|error| Problem::Fatal(error.to_string()))?;
        catalog.books.push(Entry { id, file: item.target.clone(), added, values: BTreeMap::new() });
        let last = catalog.books.len() - 1;
        for (field, value) in &options.values {
            set(&mut catalog, last, field, Mode::Add, slice::from_ref(value)).map_err(Problem::Usage)?;
        }
    }
    if !copied.is_empty()
        && let Err(problem) = session.save(&catalog, local)
    {
        remove_copies(&copied);
        return Err(problem.with_note("這次複製的書檔已刪掉。"));
    }
    Ok(skipped)
}
