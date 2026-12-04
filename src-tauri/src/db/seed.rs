//! Migration 2: built-in sample passages, stored as one book.
//! All texts are public domain (Project Gutenberg), with ASCII punctuation.

use rusqlite::{params, Transaction};

const SAMPLES: &[(&str, &str)] = &[
    (
        "Jane Austen, Pride and Prejudice (1813)",
        "It is a truth universally acknowledged, that a single man in possession of a good fortune, \
         must be in want of a wife. However little known the feelings or views of such a man may be \
         on his first entering a neighbourhood, this truth is so well fixed in the minds of the \
         surrounding families, that he is considered the rightful property of some one or other of \
         their daughters.",
    ),
    (
        "Lewis Carroll, Alice's Adventures in Wonderland (1865)",
        "Alice was beginning to get very tired of sitting by her sister on the bank, and of having \
         nothing to do: once or twice she had peeped into the book her sister was reading, but it \
         had no pictures or conversations in it, 'and what is the use of a book,' thought Alice \
         'without pictures or conversations?'",
    ),
    (
        "Herman Melville, Moby-Dick (1851)",
        "Call me Ishmael. Some years ago - never mind how long precisely - having little or no money \
         in my purse, and nothing particular to interest me on shore, I thought I would sail about a \
         little and see the watery part of the world.",
    ),
    (
        "Arthur Conan Doyle, A Scandal in Bohemia (1891)",
        "To Sherlock Holmes she is always the woman. I have seldom heard him mention her under any \
         other name. In his eyes she eclipses and predominates the whole of her sex.",
    ),
    (
        "Charles Dickens, A Tale of Two Cities (1859)",
        "It was the best of times, it was the worst of times, it was the age of wisdom, it was the \
         age of foolishness, it was the epoch of belief, it was the epoch of incredulity, it was the \
         season of Light, it was the season of Darkness, it was the spring of hope, it was the \
         winter of despair.",
    ),
];

pub(super) fn m002_builtin_passages(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute(
        "INSERT INTO books (title, author, lang, source_type, file_hash, imported_at_ms)
         VALUES ('Sample passages', NULL, 'en', 'builtin', NULL, CAST(unixepoch('subsec') * 1000 AS INTEGER))",
        [],
    )?;
    let book_id = tx.last_insert_rowid();
    for (idx, (title, text)) in SAMPLES.iter().enumerate() {
        tx.execute(
            "INSERT INTO chapters (book_id, idx, title) VALUES (?1, ?2, ?3)",
            params![book_id, idx as i64, title],
        )?;
        let chapter_id = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO passages (chapter_id, idx, text, char_count) VALUES (?1, 0, ?2, ?3)",
            params![chapter_id, text, text.chars().count() as i64],
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::SAMPLES;

    #[test]
    fn samples_are_ascii_without_double_spaces() {
        for (title, text) in SAMPLES {
            assert!(text.is_ascii(), "{title} is not ASCII");
            assert!(!text.contains("  "), "{title} has a double space");
            assert_eq!(text.trim(), *text, "{title} has outer whitespace");
        }
    }
}
