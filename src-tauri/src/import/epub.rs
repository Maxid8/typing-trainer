//! EPUB reader (design 4.1, decision D4): spine and table of contents with
//! `rbook`, XHTML to paragraphs with `scraper`.

use std::collections::HashMap;
use std::io::Cursor;

use rbook::Epub;
use scraper::{ElementRef, Html, Node};

use super::{BookSource, RawBook, RawChapter};
use crate::db::AppError;

pub const FRONT_MATTER: &str = "Front matter";

pub struct EpubSource {
    bytes: Vec<u8>,
}

impl EpubSource {
    pub fn new(bytes: Vec<u8>) -> Self {
        Self { bytes }
    }
}

fn epub_err(e: impl std::fmt::Display) -> AppError {
    AppError::Invalid(format!("cannot read EPUB: {e}"))
}

impl BookSource for EpubSource {
    fn extract(&self) -> Result<RawBook, AppError> {
        let epub = Epub::read(Cursor::new(self.bytes.clone())).map_err(epub_err)?;

        let meta = epub.metadata();
        let title = meta.title().map(|t| t.value().trim().to_string()).unwrap_or_default();
        let author = meta.creators().next().map(|c| c.value().trim().to_string());
        let lang = meta.language().map(|l| l.scheme().code().to_string());

        // Manifest id -> first TOC label pointing at that document.
        let mut toc_titles: HashMap<String, String> = HashMap::new();
        if let Some(contents) = epub.toc().contents() {
            for entry in contents.flatten() {
                if let Some(m) = entry.manifest_entry() {
                    toc_titles
                        .entry(m.id().to_string())
                        .or_insert_with(|| entry.label().trim().to_string());
                }
            }
        }

        let mut chapters: Vec<RawChapter> = Vec::new();
        for item in epub.spine().iter() {
            if !item.is_linear() {
                continue;
            }
            let Some(doc) = item.manifest_entry() else { continue };
            if !doc.media_type().contains("html") {
                continue;
            }
            let html = doc.read_str().map_err(epub_err)?;
            let paragraphs = html_paragraphs(&html);

            match toc_titles.get(doc.id()) {
                Some(label) => chapters.push(RawChapter { title: label.clone(), paragraphs }),
                None => match chapters.last_mut() {
                    // A converter split this chapter into several files.
                    Some(current) => current.paragraphs.extend(paragraphs),
                    None => chapters
                        .push(RawChapter { title: FRONT_MATTER.to_string(), paragraphs }),
                },
            }
        }

        Ok(RawBook { title, author, lang, chapters })
    }
}

const BLOCK_TAGS: &[&str] = &[
    "p", "div", "h1", "h2", "h3", "h4", "h5", "h6", "li", "blockquote", "pre", "section",
    "article", "header", "footer", "aside", "dd", "dt", "td", "th", "tr", "table", "ul", "ol",
    "figure", "figcaption", "hr", "body",
];
const SKIP_TAGS: &[&str] = &["script", "style", "head", "title", "svg", "math", "img"];

/// Text of block elements, one string per paragraph. Whitespace is not
/// collapsed here; the normalizer does that.
pub fn html_paragraphs(html: &str) -> Vec<String> {
    let doc = Html::parse_document(html);
    let mut out = Vec::new();
    let mut buf = String::new();
    walk(doc.root_element(), &mut buf, &mut out);
    flush(&mut buf, &mut out);
    out
}

fn flush(buf: &mut String, out: &mut Vec<String>) {
    if !buf.trim().is_empty() {
        out.push(std::mem::take(buf));
    } else {
        buf.clear();
    }
}

fn walk(el: ElementRef, buf: &mut String, out: &mut Vec<String>) {
    let name = el.value().name();
    if SKIP_TAGS.contains(&name) {
        return;
    }
    let block = BLOCK_TAGS.contains(&name);
    if block {
        flush(buf, out);
    }
    for child in el.children() {
        match child.value() {
            Node::Text(t) => buf.push_str(t),
            Node::Element(e) if e.name() == "br" => buf.push(' '),
            Node::Element(_) => {
                if let Some(child_el) = ElementRef::wrap(child) {
                    walk(child_el, buf, out);
                }
            }
            _ => {}
        }
    }
    if block {
        flush(buf, out);
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use rbook::epub::EpubChapter;

    /// Builds an in-memory EPUB. Each item: (toc title or None for unlisted, href, body).
    pub(crate) fn build_epub(items: &[(Option<&str>, &str, &str)]) -> Vec<u8> {
        let chapters: Vec<EpubChapter> = items
            .iter()
            .map(|(title, href, body)| match title {
                Some(t) => EpubChapter::new(*t).href(*href).xhtml_body(body.as_bytes().to_vec()),
                None => EpubChapter::unlisted(*href).xhtml_body(body.as_bytes().to_vec()),
            })
            .collect();
        Epub::builder()
            .identifier("urn:test")
            .title("Test Book")
            .author("Test Author")
            .language("en")
            .chapter(chapters)
            .write()
            .to_vec()
            .expect("build test epub")
    }

    #[test]
    fn paragraphs_from_blocks_with_inline_elements_joined() {
        let p = html_paragraphs(
            "<html><head><title>T</title><style>p{}</style></head><body>\
             <p>One <span>two</span> <b>three</b></p>\
             <div><p>Inner</p>tail text</div>\
             <p>line<br/>break</p><p>   </p><script>x()</script></body></html>",
        );
        let p: Vec<String> = p.iter().map(|s| s.trim().to_string()).collect();
        assert_eq!(p, vec!["One two three", "Inner", "tail text", "line break"]);
    }

    #[test]
    fn chapters_follow_toc_and_unlisted_files_join_the_previous_chapter() {
        let bytes = build_epub(&[
            (None, "cover.xhtml", "<p>Cover text</p>"),
            (Some("ONE"), "c1.xhtml", "<p>ONE</p><p>First.</p>"),
            (None, "c1b.xhtml", "<p>Split part.</p>"),
            (Some("TWO"), "c2.xhtml", "<p>Second.</p>"),
        ]);
        let book = EpubSource::new(bytes).extract().unwrap();
        assert_eq!(book.title, "Test Book");
        assert_eq!(book.author.as_deref(), Some("Test Author"));
        assert_eq!(book.lang.as_deref(), Some("en"));
        let titles: Vec<&str> = book.chapters.iter().map(|c| c.title.as_str()).collect();
        assert_eq!(titles, vec![FRONT_MATTER, "ONE", "TWO"]);
        let one: Vec<&str> = book.chapters[1].paragraphs.iter().map(|s| s.trim()).collect();
        assert_eq!(one, vec!["ONE", "First.", "Split part."]);
    }

    #[test]
    fn garbage_is_rejected_as_invalid() {
        let r = EpubSource::new(b"not a zip file".to_vec()).extract();
        assert!(matches!(r, Err(AppError::Invalid(_))));
    }
}
