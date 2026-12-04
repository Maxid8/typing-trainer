//! Import pipeline (design section 4):
//! BookSource -> RawBook -> normalizer -> chunker -> database.

pub mod bundled;
pub mod chunk;
pub mod epub;
pub mod normalize;

use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::db::{repo, AppError};

/// Output of every source format (EPUB now, PDF in F6).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RawBook {
    pub title: String,
    pub author: Option<String>,
    pub lang: Option<String>,
    pub chapters: Vec<RawChapter>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RawChapter {
    pub title: String,
    pub paragraphs: Vec<String>,
}

pub trait BookSource {
    fn extract(&self) -> Result<RawBook, AppError>;
}

/// A book ready to insert: normalized and chunked.
#[derive(Debug)]
pub struct PreparedBook {
    pub title: String,
    pub author: Option<String>,
    pub lang: String,
    pub chapters: Vec<PreparedChapter>,
    pub removed_chars: usize,
}

#[derive(Debug)]
pub struct PreparedChapter {
    pub title: String,
    pub passages: Vec<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportReport {
    pub book_id: i64,
    pub title: String,
    pub author: Option<String>,
    pub chapters: usize,
    pub passages: usize,
    pub chars: usize,
    pub removed_chars: usize,
    pub already_imported: bool,
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// Letters and digits only, lower case: "O N E" and "One." both become "one".
fn title_key(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// Normalizes, drops a repeated chapter title and empty chapters, then chunks.
pub fn prepare(raw: RawBook, max_passage: usize) -> PreparedBook {
    let mut removed_chars = 0;
    let mut chapters = Vec::new();
    for ch in raw.chapters {
        let title = normalize::normalize(&ch.title).text;
        let mut paragraphs: Vec<String> = ch
            .paragraphs
            .iter()
            .map(|p| {
                let n = normalize::normalize(p);
                removed_chars += n.removed;
                n.text
            })
            .filter(|p| !p.is_empty())
            .collect();
        if paragraphs.first().is_some_and(|p| title_key(p) == title_key(&title)) {
            paragraphs.remove(0);
        }
        let passages = chunk::chunk(&paragraphs, max_passage);
        if !passages.is_empty() {
            chapters.push(PreparedChapter { title, passages });
        }
    }
    let title = normalize::normalize(&raw.title).text;
    PreparedBook {
        title: if title.is_empty() { "Untitled".to_string() } else { title },
        author: raw.author.map(|a| normalize::normalize(&a).text).filter(|a| !a.is_empty()),
        lang: raw.lang.unwrap_or_else(|| "en".to_string()),
        chapters,
        removed_chars,
    }
}

/// Full import of one EPUB file. Same bytes twice return the existing book.
pub fn import_epub_bytes(
    conn: &mut Connection,
    bytes: Vec<u8>,
    now_ms: i64,
) -> Result<ImportReport, AppError> {
    let hash = sha256_hex(&bytes);
    if let Some(existing) = repo::book_report_by_hash(conn, &hash)? {
        return Ok(existing);
    }
    let raw = epub::EpubSource::new(bytes).extract()?;
    let book = prepare(raw, chunk::MAX_PASSAGE);
    if book.chapters.is_empty() {
        return Err(AppError::Invalid("the book contains no readable text".into()));
    }
    let book_id = repo::insert_book(conn, &book, "epub", Some(&hash), now_ms)?;
    Ok(ImportReport {
        book_id,
        title: book.title.clone(),
        author: book.author.clone(),
        chapters: book.chapters.len(),
        passages: book.chapters.iter().map(|c| c.passages.len()).sum(),
        chars: book.chapters.iter().flat_map(|c| &c.passages).map(|p| p.len()).sum(),
        removed_chars: book.removed_chars,
        already_imported: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::test_conn;
    use crate::import::epub::tests::build_epub;

    fn sample_epub() -> Vec<u8> {
        build_epub(&[
            (Some("Contents"), "contents.xhtml", "<p>Contents</p>"),
            (Some("PART ONE"), "p1.xhtml", "<h1>PART ONE</h1>"),
            (
                Some("ONE"),
                "c1.xhtml",
                "<p>ONE</p><p>\u{2018}I was there,\u{2019} he said\u{2026}</p><p>Caf\u{00E9} \u{2014} yes.</p>",
            ),
            (None, "c1b.xhtml", "<p>Second file of chapter one.</p>"),
        ])
    }

    #[test]
    fn prepare_normalizes_drops_title_paragraph_and_empty_chapters() {
        let raw = epub::EpubSource::new(sample_epub()).extract().unwrap();
        let book = prepare(raw, chunk::MAX_PASSAGE);
        let titles: Vec<&str> = book.chapters.iter().map(|c| c.title.as_str()).collect();
        // "Contents" and "PART ONE" only repeat their own titles, so they disappear.
        assert_eq!(titles, vec!["ONE"]);
        assert_eq!(
            book.chapters[0].passages,
            vec!["'I was there,' he said... Cafe -- yes. Second file of chapter one."]
        );
    }

    #[test]
    fn import_inserts_once_and_reports_duplicates() {
        let mut conn = test_conn();
        let first = import_epub_bytes(&mut conn, sample_epub(), 1000).unwrap();
        assert!(!first.already_imported);
        assert_eq!((first.chapters, first.passages), (1, 1));
        assert_eq!(first.title, "Test Book");

        let again = import_epub_bytes(&mut conn, sample_epub(), 2000).unwrap();
        assert!(again.already_imported);
        assert_eq!(again.book_id, first.book_id);
        assert_eq!(again.passages, first.passages);

        let epubs = repo::list_books(&conn).unwrap();
        assert_eq!(epubs.iter().filter(|b| b.source_type == "epub").count(), 1);
    }

    #[test]
    fn book_without_text_is_rejected() {
        let mut conn = test_conn();
        let bytes = build_epub(&[(Some("Empty"), "e.xhtml", "<p>Empty</p>")]);
        assert!(matches!(import_epub_bytes(&mut conn, bytes, 0), Err(AppError::Invalid(_))));
    }

    /// Runs the whole pipeline on a real book: `TT_EPUB=path cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn real_book_from_tt_epub() {
        let path = std::env::var("TT_EPUB").expect("set TT_EPUB to an .epub path");
        let bytes = std::fs::read(&path).unwrap();
        let raw = epub::EpubSource::new(bytes.clone()).extract().unwrap();
        let book = prepare(raw, chunk::MAX_PASSAGE);
        let passages: Vec<&String> = book.chapters.iter().flat_map(|c| &c.passages).collect();
        println!(
            "title={:?} author={:?} chapters={} passages={} chars={} removed={}",
            book.title,
            book.author,
            book.chapters.len(),
            passages.len(),
            passages.iter().map(|p| p.len()).sum::<usize>(),
            book.removed_chars
        );
        for c in &book.chapters {
            println!("  {:<24} {:>4} passages", c.title, c.passages.len());
        }
        let mut lens: Vec<usize> = passages.iter().map(|p| p.len()).collect();
        lens.sort();
        let q = |f: f64| lens[((lens.len() - 1) as f64 * f) as usize];
        println!("length min={} p10={} p50={} p90={} max={}", lens[0], q(0.1), q(0.5), q(0.9), q(1.0));
        assert!(!book.chapters.is_empty());
        for p in &passages {
            assert!(!p.is_empty() && p.len() <= chunk::MAX_PASSAGE);
            assert!(p.chars().all(|c| c == ' ' || c.is_ascii_graphic()));
            assert!(!p.contains("  "));
        }
        let mut conn = test_conn();
        let report = import_epub_bytes(&mut conn, bytes, 0).unwrap();
        assert_eq!(report.passages, passages.len());
    }
}

