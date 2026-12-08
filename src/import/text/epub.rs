//! 寫出 Zen 文字 EPUB 的各個檔（`docs/epub.md` 第 1～4 節）：`mimetype`、`container.xml`、`content.opf`、`nav.xhtml`、
//! `text/c<章>-<第幾個>.xhtml`，全部不壓縮。

use std::fmt::Write as _;
use std::fs::File;
use std::io::Read as _;

use jiff::Timestamp;

use super::{Chapter, SPLITTER, zip};
use crate::problem::{Outcome, Problem};

pub const PROFILE: &str = "text 1";
const PREFIX: &str = "zen: https://github.com/chenshenyi/Zen/blob/master/docs/epub.md#";
const CONTAINER: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
<container version=\"1.0\" xmlns=\"urn:oasis:names:tc:opendocument:xmlns:container\">\n\
<rootfiles><rootfile full-path=\"OEBPS/content.opf\" media-type=\"application/oebps-package+xml\"/></rootfiles>\n\
</container>\n";

/// 書的資料：書名、語言、這次產生的 UUID 與時間
#[derive(Debug, Clone)]
pub struct Book {
    pub title: String,
    pub language: String,
    pub identifier: String,
    pub modified: String,
}

/// 新的版本 4 UUID（亂數取自 `/dev/urandom`；讀不到時用現在的時間，只是為了符合 EPUB，Zen 不靠它辨認書）
fn uuid() -> String {
    let mut bytes = [0_u8; 16];
    let random = File::open("/dev/urandom").and_then(|mut file| file.read_exact(&mut bytes));
    if random.is_err() {
        bytes = Timestamp::now().as_nanosecond().to_le_bytes();
    }
    bytes[6] = (bytes[6] & 0x0F) | 0x40;
    bytes[8] = (bytes[8] & 0x3F) | 0x80;
    let mut text = String::with_capacity(36);
    for (position, byte) in bytes.iter().enumerate() {
        if matches!(position, 4 | 6 | 8 | 10) {
            text.push('-');
        }
        let _infallible = write!(text, "{byte:02x}");
    }
    text
}

impl Book {
    pub fn new(title: &str, language: &str) -> Self {
        Self {
            title: title.to_owned(),
            language: language.to_owned(),
            identifier: format!("urn:uuid:{}", uuid()),
            modified: Timestamp::now().strftime("%Y-%m-%dT%H:%M:%SZ").to_string(),
        }
    }
}

/// 只跳脫 `&`、`<`、`>`
pub fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// 一個字串的字數：Unicode 字元數加 1（每個 `<h1>`、`<p>`）
pub fn chars(text: &str) -> u64 {
    u64::try_from(text.chars().count()).unwrap_or(u64::MAX).saturating_add(1)
}

/// 小檔：識別碼（也是檔名）、內容與字數
struct Part {
    id: String,
    xhtml: String,
    chars: u64,
}

fn html_open(language: &str, title: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE html>\n\
         <html xmlns=\"http://www.w3.org/1999/xhtml\" xml:lang=\"{language}\" lang=\"{language}\">\n\
         <head><title>{}</title></head>\n<body>\n",
        escape(title)
    )
}

fn parts(chapters: &[Chapter], language: &str) -> Vec<Part> {
    let mut parts = Vec::new();
    for (number, chapter) in chapters.iter().enumerate() {
        for (position, paragraphs) in chapter.files.iter().enumerate() {
            let mut xhtml = html_open(language, &chapter.title);
            let mut count = 0;
            if position == 0 {
                let _infallible = writeln!(xhtml, "<h1>{}</h1>", escape(&chapter.title));
                count += chars(&chapter.title);
            }
            for paragraph in paragraphs {
                let _infallible = writeln!(xhtml, "<p>{}</p>", escape(paragraph));
                count += chars(paragraph);
            }
            xhtml.push_str("</body>\n</html>\n");
            parts.push(Part { id: format!("c{:04}-{:02}", number + 1, position + 1), xhtml, chars: count });
        }
    }
    parts
}

fn package(book: &Book, parts: &[Part]) -> String {
    let total: u64 = parts.iter().map(|part| part.chars).sum();
    let mut opf = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <package xmlns=\"http://www.idpf.org/2007/opf\" version=\"3.0\" unique-identifier=\"id\" xml:lang=\"{language}\"\n\
         \x20        prefix=\"{PREFIX}\">\n\
         \x20 <metadata xmlns:dc=\"http://purl.org/dc/elements/1.1/\">\n\
         \x20   <dc:identifier id=\"id\">{identifier}</dc:identifier>\n\
         \x20   <dc:title>{title}</dc:title>\n\
         \x20   <dc:language>{language}</dc:language>\n\
         \x20   <meta property=\"dcterms:modified\">{modified}</meta>\n\
         \x20   <meta property=\"zen:profile\">{PROFILE}</meta>\n\
         \x20   <meta property=\"zen:splitter\">{SPLITTER}</meta>\n\
         \x20   <meta property=\"zen:chars\">{total}</meta>\n",
        language = book.language,
        identifier = book.identifier,
        title = escape(&book.title),
        modified = book.modified,
    );
    for part in parts {
        let _infallible =
            writeln!(opf, "    <meta refines=\"#{}\" property=\"zen:chars\">{}</meta>", part.id, part.chars);
    }
    opf.push_str("  </metadata>\n  <manifest>\n");
    opf.push_str("    <item id=\"nav\" href=\"nav.xhtml\" media-type=\"application/xhtml+xml\" properties=\"nav\"/>\n");
    for part in parts {
        let _infallible = writeln!(
            opf,
            "    <item id=\"{0}\" href=\"text/{0}.xhtml\" media-type=\"application/xhtml+xml\"/>",
            part.id
        );
    }
    opf.push_str("  </manifest>\n  <spine>\n");
    for part in parts {
        let _infallible = writeln!(opf, "    <itemref idref=\"{}\"/>", part.id);
    }
    opf.push_str("  </spine>\n</package>\n");
    opf
}

fn navigation(chapters: &[Chapter], language: &str) -> String {
    let mut nav = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE html>\n\
         <html xmlns=\"http://www.w3.org/1999/xhtml\" xmlns:epub=\"http://www.idpf.org/2007/ops\" \
         xml:lang=\"{language}\" lang=\"{language}\">\n<head><title>目錄</title></head>\n<body>\n<nav epub:type=\"toc\"><ol>\n"
    );
    for (number, chapter) in chapters.iter().enumerate() {
        let _infallible =
            writeln!(nav, "<li><a href=\"text/c{:04}-01.xhtml\">{}</a></li>", number + 1, escape(&chapter.title));
    }
    nav.push_str("</ol></nav>\n</body>\n</html>\n");
    nav
}

/// 整本書的 ZIP 位元組
pub fn build(chapters: &[Chapter], book: &Book) -> Outcome<Vec<u8>> {
    let parts = parts(chapters, &book.language);
    let mut entries: Vec<(String, Vec<u8>)> = vec![
        ("mimetype".to_owned(), b"application/epub+zip".to_vec()),
        ("META-INF/container.xml".to_owned(), CONTAINER.as_bytes().to_vec()),
        ("OEBPS/content.opf".to_owned(), package(book, &parts).into_bytes()),
        ("OEBPS/nav.xhtml".to_owned(), navigation(chapters, &book.language).into_bytes()),
    ];
    entries.extend(parts.into_iter().map(|part| (format!("OEBPS/text/{}.xhtml", part.id), part.xhtml.into_bytes())));
    zip::write(&entries).map_err(Problem::Fatal)
}
