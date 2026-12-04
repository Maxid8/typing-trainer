//! Bundled public domain books (design 4.4, decisions D14 and D15).

use std::io::{Read, Write};

use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use flate2::Compression;
use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use super::{chunk, prepare, RawBook, RawChapter};
use crate::db::{repo, AppError};

/// Written by `cargo run --bin bundle-books`. An empty list until it has run.
pub static BUNDLED: &[u8] = include_bytes!("../../bundled/books.json.gz");

/// Prefix of `books.file_hash` for bundled books.
pub const KEY_PREFIX: &str = "bundled:";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BundledBook {
    /// Stable key, for example "pg1342".
    pub key: String,
    pub book: RawBook,
}

const START_MARKER: &str = "*** START OF THE PROJECT GUTENBERG EBOOK";
const END_MARKER: &str = "*** END OF THE PROJECT GUTENBERG EBOOK";

fn mentions_gutenberg(s: &str) -> bool {
    s.to_lowercase().contains("gutenberg")
}

/// Removes the Project Gutenberg header, footer and license (design 4.4).
/// Fails, naming the place, if any mention remains afterwards.
pub fn strip_gutenberg(raw: RawBook) -> Result<RawBook, String> {
    // Flatten to (chapter index, paragraph) to find the markers across chapters.
    let mut flat: Vec<(usize, String)> = Vec::new();
    for (ci, ch) in raw.chapters.iter().enumerate() {
        for p in &ch.paragraphs {
            flat.push((ci, p.clone()));
        }
    }
    let start = flat.iter().position(|(_, p)| p.contains(START_MARKER)).map(|i| i + 1).unwrap_or(0);
    let end = flat.iter().position(|(_, p)| p.contains(END_MARKER)).unwrap_or(flat.len());
    if start > end {
        return Err("END marker comes before START marker".into());
    }

    let mut chapters: Vec<RawChapter> = raw
        .chapters
        .iter()
        .map(|c| RawChapter { title: c.title.clone(), paragraphs: Vec::new() })
        .collect();
    for (ci, p) in flat.drain(start..end) {
        chapters[ci].paragraphs.push(p);
    }
    chapters.retain(|c| !c.paragraphs.is_empty() && !mentions_gutenberg(&c.title));

    let book = RawBook { title: raw.title, author: raw.author, lang: raw.lang, chapters };

    if mentions_gutenberg(&book.title) || book.author.as_deref().is_some_and(mentions_gutenberg) {
        return Err("title or author mentions Gutenberg".into());
    }
    for (ci, ch) in book.chapters.iter().enumerate() {
        if mentions_gutenberg(&ch.title) {
            return Err(format!("chapter {ci} title mentions Gutenberg"));
        }
        if let Some((pi, p)) = ch.paragraphs.iter().enumerate().find(|(_, p)| mentions_gutenberg(p)) {
            let snippet: String = p.chars().take(80).collect();
            return Err(format!("chapter {ci} ({}), paragraph {pi} mentions Gutenberg: {snippet:?}", ch.title));
        }
    }
    Ok(book)
}

pub fn encode(books: &[BundledBook]) -> std::io::Result<Vec<u8>> {
    let json = serde_json::to_vec(books)?;
    let mut gz = GzEncoder::new(Vec::new(), Compression::best());
    gz.write_all(&json)?;
    gz.finish()
}

pub fn decode(bytes: &[u8]) -> Result<Vec<BundledBook>, AppError> {
    let mut json = Vec::new();
    GzDecoder::new(bytes)
        .read_to_end(&mut json)
        .map_err(|e| AppError::Internal(format!("bundled books: {e}")))?;
    serde_json::from_slice(&json).map_err(|e| AppError::Internal(format!("bundled books: {e}")))
}

/// Inserts every bundled book that is not in the database yet. Existing ones
/// are never changed (D15). Returns how many were inserted.
pub fn seed_bundled(conn: &mut Connection, data: &[u8], now_ms: i64) -> Result<usize, AppError> {
    let mut inserted = 0;
    for b in decode(data)? {
        let key = format!("{KEY_PREFIX}{}", b.key);
        let exists: Option<i64> = conn
            .query_row("SELECT id FROM books WHERE file_hash = ?1", [&key], |r| r.get(0))
            .optional()?;
        if exists.is_some() {
            continue;
        }
        let prepared = prepare(b.book, chunk::MAX_PASSAGE);
        if prepared.chapters.is_empty() {
            continue;
        }
        repo::insert_book(conn, &prepared, "epub", Some(&key), now_ms)?;
        inserted += 1;
    }
    Ok(inserted)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::test_conn;
    use crate::import::epub::tests::build_epub;
    use crate::import::{epub::EpubSource, BookSource};

    fn gutenberg_like() -> RawBook {
        let bytes = build_epub(&[
            (
                None,
                "header.xhtml",
                "<p>The Project Gutenberg eBook of Test Book</p><p>This ebook is for the use of anyone.</p>\
                 <p>*** START OF THE PROJECT GUTENBERG EBOOK TEST BOOK ***</p><p>TEST BOOK</p>",
            ),
            (Some("CHAPTER I"), "c1.xhtml", "<p>CHAPTER I</p><p>First chapter text.</p>"),
            (
                Some("CHAPTER II"),
                "c2.xhtml",
                "<p>Second chapter text.</p><p>*** END OF THE PROJECT GUTENBERG EBOOK TEST BOOK ***</p>\
                 <p>Updated editions will replace the previous one.</p>",
            ),
            (Some("THE FULL PROJECT GUTENBERG LICENSE"), "lic.xhtml", "<p>License text.</p>"),
        ]);
        EpubSource::new(bytes).extract().unwrap()
    }

    #[test]
    fn strip_keeps_only_the_text_between_the_markers() {
        let book = strip_gutenberg(gutenberg_like()).unwrap();
        let summary: Vec<(String, Vec<String>)> = book
            .chapters
            .iter()
            .map(|c| (c.title.clone(), c.paragraphs.iter().map(|p| p.trim().to_string()).collect()))
            .collect();
        assert_eq!(
            summary,
            vec![
                ("Front matter".to_string(), vec!["TEST BOOK".to_string()]),
                ("CHAPTER I".to_string(), vec!["CHAPTER I".to_string(), "First chapter text.".to_string()]),
                ("CHAPTER II".to_string(), vec!["Second chapter text.".to_string()]),
            ]
        );
    }

    #[test]
    fn strip_fails_on_a_remaining_mention() {
        let mut raw = gutenberg_like();
        raw.chapters[1].paragraphs.push("Thanks to the gutenberg volunteers.".into());
        let err = strip_gutenberg(raw).unwrap_err();
        assert!(err.contains("chapter 1") && err.contains("gutenberg volunteers"), "{err}");
    }

    #[test]
    fn strip_rejects_markers_in_the_wrong_order() {
        let raw = RawBook {
            title: "T".into(),
            author: None,
            lang: None,
            chapters: vec![RawChapter {
                title: "C".into(),
                paragraphs: vec![format!("{END_MARKER} X ***"), format!("{START_MARKER} X ***")],
            }],
        };
        assert!(strip_gutenberg(raw).is_err());
    }

    #[test]
    fn encode_decode_round_trip() {
        let books = vec![BundledBook { key: "pg1".into(), book: strip_gutenberg(gutenberg_like()).unwrap() }];
        let back = decode(&encode(&books).unwrap()).unwrap();
        assert_eq!(back.len(), 1);
        assert_eq!(back[0].key, "pg1");
        assert_eq!(back[0].book.chapters.len(), 3);
    }

    #[test]
    fn seeding_inserts_once_and_marks_books_as_bundled() {
        let mut conn = test_conn();
        let book = strip_gutenberg(gutenberg_like()).unwrap();
        let data = encode(&[
            BundledBook { key: "pg1".into(), book: book.clone() },
            BundledBook { key: "pg2".into(), book },
        ])
        .unwrap();

        assert_eq!(seed_bundled(&mut conn, &data, 1000).unwrap(), 2);
        assert_eq!(seed_bundled(&mut conn, &data, 2000).unwrap(), 0);

        let books = repo::list_books(&conn).unwrap();
        assert_eq!(books.iter().filter(|b| b.bundled).count(), 2);
        assert!(books.iter().filter(|b| b.source_type == "builtin").all(|b| !b.bundled));
    }

    #[test]
    fn the_shipped_bundle_decodes_and_has_no_gutenberg_text() {
        for b in decode(BUNDLED).unwrap() {
            let again = strip_gutenberg(b.book.clone()).expect("shipped book must be clean");
            assert_eq!(again.chapters.len(), b.book.chapters.len(), "{}", b.key);
        }
    }
}
