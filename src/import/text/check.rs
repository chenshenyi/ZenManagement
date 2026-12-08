//! 產生後的檢查（`docs/epub.md` 第 8 節）：讀回 ZIP，確認全部不壓縮、`mimetype` 在第一個；
//! 每個 spine 項目只有 `<h1>`／`<p>`、文字已經收合好、字數等於 `zen:chars`，全書字數等於各小檔的和；
//! 目錄的每一項都指到存在的、某章第一個（以 `<h1>` 開頭的）小檔。

use std::collections::BTreeMap;
use std::str;

use super::epub::{PROFILE, chars};
use super::{collapse, zip};

/// `<tag ...>` 裡某個屬性的值（只認雙引號）
fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let start = tag.find(&format!(" {name}=\""))? + name.len() + 3;
    tag.get(start..).and_then(|rest| rest.split('"').next())
}

/// `open` 開頭、`close` 結束的每一段（不含 `open` 與 `close`）
fn sections<'a>(text: &'a str, open: &'a str, close: &'a str) -> impl Iterator<Item = &'a str> {
    text.split(open).skip(1).filter_map(move |rest| rest.split(close).next())
}

fn unescape(text: &str) -> String {
    text.replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&")
}

/// 一個小檔的內文：(有沒有以 `<h1>` 開頭, 字數)
fn body(name: &str, xhtml: &str) -> Result<(bool, u64), String> {
    let inside = xhtml.split("<body>").nth(1).and_then(|rest| rest.split("</body>").next());
    let mut rest = inside.ok_or_else(|| format!("{name} 沒有 <body>"))?.trim_start();
    let (mut count, mut heading, mut first) = (0, false, true);
    while !rest.is_empty() {
        let (tag, after) = ["h1", "p"]
            .into_iter()
            .find_map(|tag| Some((tag, rest.strip_prefix(&format!("<{tag}>"))?)))
            .ok_or_else(|| format!("{name} 有 <h1>、<p> 以外的內容"))?;
        if tag == "h1" && !first {
            return Err(format!("{name} 的 <h1> 不在開頭"));
        }
        let (raw, next) =
            after.split_once(&format!("</{tag}>")).ok_or_else(|| format!("{name} 的 <{tag}> 沒有結束"))?;
        let text = unescape(raw);
        if text.is_empty() || raw.contains('<') || collapse(&text) != text {
            return Err(format!("{name} 有空的或沒收合好的段落"));
        }
        heading |= tag == "h1";
        first = false;
        count += chars(&text);
        rest = next.trim_start();
    }
    Ok((heading, count))
}

/// 檢查一本 Zen 文字 EPUB 的位元組；不合時回傳原因
pub fn verify(bytes: &[u8]) -> Result<(), String> {
    let entries = zip::read(bytes)?;
    match entries.first() {
        Some((name, content)) if name == "mimetype" && content == b"application/epub+zip" => {}
        _ => return Err("第一個項目不是 mimetype".to_owned()),
    }
    let files: BTreeMap<&str, &str> =
        entries.iter().filter_map(|(name, content)| Some((name.as_str(), str::from_utf8(content).ok()?))).collect();
    let opf = files.get("OEBPS/content.opf").ok_or("沒有 OEBPS/content.opf")?;
    if !opf.contains(&format!("<meta property=\"zen:profile\">{PROFILE}</meta>")) {
        return Err("zen:profile 不是 text 1".to_owned());
    }
    let mut total = None;
    let mut counts = BTreeMap::new();
    for meta in sections(opf, "<meta", "</meta>") {
        let Some((tag, value)) = meta.split_once('>') else { continue };
        if attribute(tag, "property") != Some("zen:chars") {
            continue;
        }
        let value: u64 = value.parse().map_err(|error| format!("zen:chars 不是數字：{value}（{error}）"))?;
        if let Some(target) = attribute(tag, "refines") {
            counts.insert(target.trim_start_matches('#').to_owned(), value);
        } else {
            total = Some(value);
        }
    }
    // 「<item」也切到「<itemref」，但那些沒有 href
    let hrefs: BTreeMap<&str, &str> = sections(opf, "<item", "/>")
        .filter_map(|item| Some((attribute(item, "id")?, attribute(item, "href")?)))
        .collect();
    let mut sum = 0;
    let mut firsts = Vec::new();
    for itemref in sections(opf, "<itemref", "/>") {
        let id = attribute(itemref, "idref").ok_or("spine 的項目沒有 idref")?;
        let href = hrefs.get(id).ok_or_else(|| format!("manifest 沒有 {id}"))?;
        let name = format!("OEBPS/{href}");
        let xhtml = files.get(name.as_str()).ok_or_else(|| format!("找不到 {name}"))?;
        let (heading, count) = body(&name, xhtml)?;
        if counts.get(id) != Some(&count) {
            return Err(format!("{name} 的字數是 {count}，zen:chars 寫的是 {:?}", counts.get(id)));
        }
        if heading {
            firsts.push((*href).to_owned());
        }
        sum += count;
    }
    if total != Some(sum) {
        return Err(format!("全書字數 {total:?} 不等於各小檔的和 {sum}"));
    }
    let nav = files.get("OEBPS/nav.xhtml").ok_or("沒有 OEBPS/nav.xhtml")?;
    let targets: Vec<&str> = sections(nav, "<a href=\"", "\"").collect();
    if targets.is_empty() || targets.iter().any(|target| !firsts.iter().any(|first| first == target)) {
        return Err("目錄有項目沒指到某章的第一個小檔".to_owned());
    }
    Ok(())
}
