//! 讀已在書庫裡的 EPUB 的文字：`container.xml` → OPF（書名、語言、`zen:profile`、`zen:splitter`、spine）→
//! 每個 spine 項目的段落。段落照 Zen 收合；`<h1>`～`<h6>` 記成「原本是章名」。

use std::collections::BTreeMap;
use std::str;

use crate::import::text::{collapse, unzip};

const ZEN_PROFILE: &str = "text 1";
/// 遇到這些標籤（開或關）就結束目前的段落
const BLOCKS: [&str; 22] = [
    "p",
    "div",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "li",
    "ul",
    "ol",
    "blockquote",
    "section",
    "article",
    "br",
    "hr",
    "tr",
    "td",
    "dt",
    "dd",
    "pre",
    "figcaption",
];
const HEADINGS: [&str; 6] = ["h1", "h2", "h3", "h4", "h5", "h6"];
/// 內容整個略過的標籤
const SKIPPED: [&str; 3] = ["script", "style", "head"];
const PICTURES: [&str; 3] = ["img", "image", "svg"];

/// 一段
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    /// 收合後的文字（不是空的）
    pub text: String,
    pub heading: bool,
}

/// 讀到的書
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Source {
    pub title: Option<String>,
    pub language: Option<String>,
    /// 是 Zen 的文字 EPUB 時的 `zen:splitter`（沒寫時是 0）
    pub splitter: Option<u32>,
    /// 有圖
    pub pictures: bool,
    /// 有 DRM（`META-INF/encryption.xml`、`rights.xml`）
    pub protected: bool,
    /// 每個 spine 項目的段落
    pub documents: Vec<Vec<Block>>,
}

/// `<tag ...>` 裡某個屬性的值（單引號、雙引號都認）
fn attribute(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let mut search = 0;
    while let Some(found) = lower.get(search..)?.find(name) {
        let at = search + found;
        search = at + name.len();
        // 名稱前面是標籤開頭或空白、後面是「=」和引號，才是這個屬性（「id」不會對到「idref」）
        let before = lower.get(..at)?.chars().next_back();
        if before.is_some_and(|character| !character.is_whitespace()) {
            continue;
        }
        let Some(value) = tag.get(search..)?.trim_start().strip_prefix('=').map(str::trim_start) else { continue };
        let Some(quote) = value.chars().next().filter(|quote| *quote == '"' || *quote == '\'') else { continue };
        return value.get(1..)?.split(quote).next().map(unescape);
    }
    None
}

/// 實體還原：`&amp;` 這幾個常用的與數字實體；不認得的原樣留著
pub fn unescape(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('&') {
        output.push_str(rest.get(..start).unwrap_or_default());
        let after = rest.get(start + 1..).unwrap_or_default();
        let entity = after.split_once(';').map(|(name, _)| name).filter(|name| name.len() <= 10);
        let decoded = entity.and_then(|name| match name {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some('\u{a0}'),
            // 跟 Zen 認得的一樣（`document/markup.rs`）
            "hellip" => Some('…'),
            "mdash" => Some('—'),
            "ndash" => Some('–'),
            "ldquo" => Some('“'),
            "rdquo" => Some('”'),
            "lsquo" => Some('‘'),
            "rsquo" => Some('’'),
            "middot" => Some('·'),
            "copy" => Some('©'),
            _ => name
                .strip_prefix("#x")
                .or_else(|| name.strip_prefix("#X"))
                .and_then(|hex| u32::from_str_radix(hex, 16).ok())
                .or_else(|| name.strip_prefix('#').and_then(|decimal| decimal.parse().ok()))
                .and_then(char::from_u32),
        });
        if let (Some(name), Some(character)) = (entity, decoded) {
            output.push(character);
            rest = after.get(name.len() + 1..).unwrap_or_default();
        } else {
            output.push('&');
            rest = after;
        }
    }
    output.push_str(rest);
    output
}

/// 標籤名（小寫，不含命名空間前綴）與是不是結束標籤
fn tag_name(tag: &str) -> (String, bool) {
    let closing = tag.starts_with('/');
    let name = tag
        .trim_start_matches('/')
        .chars()
        .take_while(|character| !character.is_whitespace() && *character != '/' && *character != '>')
        .collect::<String>()
        .to_ascii_lowercase();
    (name.rsplit(':').next().unwrap_or_default().to_owned(), closing)
}

/// 一份 XHTML 的段落；有圖時 `pictures` 設成 true
fn blocks(xhtml: &str, pictures: &mut bool) -> Vec<Block> {
    let body = xhtml.find("<body").map_or(xhtml, |start| xhtml.get(start..).unwrap_or_default());
    let mut found = Vec::new();
    let (mut current, mut heading) = (String::new(), false);
    let mut flush = |pending: &mut String, titled: &mut bool| {
        let text = collapse(&unescape(pending));
        if !text.is_empty() {
            found.push(Block { text, heading: *titled });
        }
        pending.clear();
        *titled = false;
    };
    let mut rest = body;
    while let Some(start) = rest.find('<') {
        current.push_str(rest.get(..start).unwrap_or_default());
        let after = rest.get(start + 1..).unwrap_or_default();
        // 註解裡可以有「>」
        if let Some(comment) = after.strip_prefix("!--") {
            rest = comment.split_once("-->").map_or("", |(_, following)| following);
            continue;
        }
        let Some(end) = after.find('>') else { break };
        let tag = after.get(..end).unwrap_or_default();
        rest = after.get(end + 1..).unwrap_or_default();
        let (name, closing) = tag_name(tag);
        if !closing && !tag.ends_with('/') && SKIPPED.contains(&name.as_str()) {
            rest = rest.find(&format!("</{name}")).and_then(|close| rest.get(close..)).unwrap_or_default();
        } else if PICTURES.contains(&name.as_str()) {
            *pictures = true;
        } else if BLOCKS.contains(&name.as_str()) {
            flush(&mut current, &mut heading);
            heading = !closing && HEADINGS.contains(&name.as_str());
        }
    }
    current.push_str(rest);
    flush(&mut current, &mut heading);
    found
}

/// 相對於 `base`（某個檔所在的資料夾，以「/」結尾或空的）的路徑；去掉 `#…`、還原 `%XX`、處理 `..`
fn resolve(base: &str, href: &str) -> String {
    let path = href.split('#').next().unwrap_or_default();
    let mut bytes = Vec::with_capacity(path.len());
    let mut iterator = path.bytes();
    while let Some(byte) = iterator.next() {
        if byte == b'%' {
            let pair: Vec<u8> = iterator.clone().take(2).collect();
            if let Some(value) = str::from_utf8(&pair).ok().and_then(|hex| u8::from_str_radix(hex, 16).ok()) {
                bytes.push(value);
                iterator.nth(1);
                continue;
            }
        }
        bytes.push(byte);
    }
    let joined = format!("{base}{}", String::from_utf8_lossy(&bytes));
    let mut parts: Vec<&str> = Vec::new();
    for part in joined.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            other => parts.push(other),
        }
    }
    parts.join("/")
}

/// `open` 開頭到 `close` 的每一段標籤內容
fn tags<'a>(text: &'a str, open: &'a str) -> impl Iterator<Item = &'a str> {
    text.split(open).skip(1).filter_map(|rest| rest.split('>').next())
}

/// `<open…>文字</close>` 的文字
fn element(opf: &str, name: &str) -> Option<String> {
    let start = opf.find(&format!("<{name}"))?;
    let rest = opf.get(start..)?;
    let inside = rest.get(rest.find('>')? + 1..)?;
    let text = inside.get(..inside.find('<')?)?;
    Some(collapse(&unescape(text))).filter(|text| !text.is_empty())
}

/// `<meta property="名稱">值</meta>` 的值
fn meta(opf: &str, property: &str) -> Option<String> {
    let marker = format!("property=\"{property}\"");
    let start = opf.find(&marker)?;
    let rest = opf.get(start..)?;
    let inside = rest.get(rest.find('>')? + 1..)?;
    inside.get(..inside.find('<')?).map(|value| value.trim().to_owned())
}

/// 讀 EPUB 的位元組
pub fn read(bytes: &[u8]) -> Result<Source, String> {
    let entries = unzip(bytes)?;
    let files: BTreeMap<&str, &[u8]> =
        entries.iter().map(|(name, content)| (name.as_str(), content.as_slice())).collect();
    let text = |name: &str| files.get(name).map(|content| String::from_utf8_lossy(content).into_owned());
    let protected = files.contains_key("META-INF/encryption.xml") || files.contains_key("META-INF/rights.xml");
    let container = text("META-INF/container.xml").ok_or("沒有 META-INF/container.xml")?;
    let opf_path = tags(&container, "<rootfile")
        .find_map(|tag| attribute(tag, "full-path"))
        .ok_or("container.xml 沒寫 OPF 在哪")?;
    let opf = text(&opf_path).ok_or_else(|| format!("找不到 {opf_path}"))?;
    let base = opf_path.rsplit_once('/').map_or_else(String::new, |(folder, _)| format!("{folder}/"));
    let manifest: BTreeMap<String, String> = tags(&opf, "<item ")
        .chain(tags(&opf, "<opf:item "))
        .filter_map(|tag| Some((attribute(tag, "id")?, attribute(tag, "href")?)))
        .collect();
    let profile = meta(&opf, "zen:profile");
    let splitter = (profile.as_deref() == Some(ZEN_PROFILE))
        .then(|| meta(&opf, "zen:splitter").and_then(|value| value.parse().ok()).unwrap_or(0));
    let mut source = Source {
        title: element(&opf, "dc:title"),
        language: element(&opf, "dc:language"),
        splitter,
        protected,
        ..Source::default()
    };
    for idref in tags(&opf, "<itemref").chain(tags(&opf, "<opf:itemref")).filter_map(|tag| attribute(tag, "idref")) {
        let href = manifest.get(&idref).ok_or_else(|| format!("manifest 沒有 {idref}"))?;
        let path = resolve(&base, href);
        let xhtml = text(&path).ok_or_else(|| format!("找不到 {path}"))?;
        let found = blocks(&xhtml, &mut source.pictures);
        source.documents.push(found);
    }
    if source.documents.is_empty() {
        return Err("spine 是空的".to_owned());
    }
    Ok(source)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entities_and_attributes() {
        assert_eq!(unescape("A&amp;B &lt;x&gt; &#20013;&#x6587; &unknown; &"), "A&B <x> 中文 &unknown; &");
        assert_eq!(
            attribute(r#"rootfile full-path='OPS/book.opf' media-type="x""#, "full-path").as_deref(),
            Some("OPS/book.opf")
        );
        assert_eq!(attribute(r#"item id="c1" href="a&amp;b.xhtml""#, "href").as_deref(), Some("a&b.xhtml"));
        assert_eq!(attribute(r#"itemref xidref="x" idref="y""#, "idref").as_deref(), Some("y"));
        assert_eq!(attribute(r#"idref="c1" id="x""#, "id").as_deref(), Some("x"), "id 不會對到 idref");
    }

    #[test]
    fn comments_and_self_closing_tags_do_not_swallow_text() {
        let xhtml =
            "<body><p>甲<!-- a > b --></p><script src=\"x.js\"/><style/><p>乙&hellip;&ldquo;丙&rdquo;</p></body>";
        let found = blocks(xhtml, &mut false);
        let texts: Vec<&str> = found.iter().map(|block| block.text.as_str()).collect();
        assert_eq!(texts, ["甲", "乙…“丙”"]);
    }

    #[test]
    fn paths_resolve_like_links() {
        assert_eq!(resolve("OEBPS/", "text/c%201.xhtml#top"), "OEBPS/text/c 1.xhtml");
        assert_eq!(resolve("OPS/sub/", "../Text/a.xhtml"), "OPS/Text/a.xhtml");
        assert_eq!(resolve("", "a.xhtml"), "a.xhtml");
    }

    #[test]
    fn blocks_follow_markup() {
        let xhtml = "<html><head><title>略過</title><style>p{}</style></head><body>\n\
            <h2 class=\"t\">第一章　開始</h2><div><p>第一段\n  文字</p><p>A &amp; B<br/>第二行</p></div>\
            <p><img src=\"x.png\"/></p><p>   </p><script>略過</script>最後</body></html>";
        let mut pictures = false;
        let found = blocks(xhtml, &mut pictures);
        let texts: Vec<(&str, bool)> = found.iter().map(|block| (block.text.as_str(), block.heading)).collect();
        assert_eq!(
            texts,
            [("第一章　開始", true), ("第一段文字", false), ("A & B", false), ("第二行", false), ("最後", false)]
        );
        assert!(pictures);
    }
}
