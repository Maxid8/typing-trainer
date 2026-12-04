//! Builds `bundled/books.json.gz` from downloaded Project Gutenberg EPUBs
//! (design 4.4, decisions D14 and D15).
//!
//! Usage, from `src-tauri`:
//!     cargo run --bin bundle-books -- ../tools/gutenberg-cache
//!
//! File names must contain the ebook number as `pg<number>`, as written by
//! `tools/fetch-gutenberg.ps1` (for example `pg1342-pride-and-prejudice.epub`).

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use typing_trainer_lib::import::bundled::{encode, strip_gutenberg, BundledBook};
use typing_trainer_lib::import::epub::EpubSource;
use typing_trainer_lib::import::{chunk, prepare, BookSource};

const OUTPUT: &str = "bundled/books.json.gz";

/// "pg1342-pride.epub" -> "pg1342"
fn key_from_name(path: &Path) -> Option<String> {
    let name = path.file_stem()?.to_str()?.to_lowercase();
    let rest = name.split("pg").nth(1)?;
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    (!digits.is_empty()).then(|| format!("pg{digits}"))
}

fn run(dir: &Path) -> Result<(), String> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_err(|e| format!("cannot read {}: {e}", dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("epub")))
        .collect();
    files.sort();
    if files.is_empty() {
        return Err(format!("no .epub files in {}", dir.display()));
    }

    let mut books = Vec::new();
    println!("{:<8} {:<40} {:>8} {:>9} {:>10}", "key", "title", "chapters", "passages", "chars");
    for path in &files {
        let key = key_from_name(path)
            .ok_or_else(|| format!("{}: name must contain pg<number>", path.display()))?;
        let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let raw = EpubSource::new(bytes).extract().map_err(|e| format!("{key}: {e}"))?;
        let book = strip_gutenberg(raw).map_err(|e| format!("{key}: {e}"))?;

        // Report what the app will load, without storing the prepared form.
        let prepared = prepare(book.clone(), chunk::MAX_PASSAGE);
        let passages: usize = prepared.chapters.iter().map(|c| c.passages.len()).sum();
        let chars: usize = prepared.chapters.iter().flat_map(|c| &c.passages).map(|p| p.len()).sum();
        println!(
            "{:<8} {:<40} {:>8} {:>9} {:>10}",
            key,
            prepared.title.chars().take(40).collect::<String>(),
            prepared.chapters.len(),
            passages,
            chars
        );
        if prepared.removed_chars > 0 {
            println!("         {} untypable characters removed", prepared.removed_chars);
        }
        books.push(BundledBook { key, book });
    }

    let data = encode(&books).map_err(|e| e.to_string())?;
    std::fs::write(OUTPUT, &data).map_err(|e| format!("cannot write {OUTPUT}: {e}"))?;
    println!("wrote {OUTPUT}: {} books, {} bytes", books.len(), data.len());
    Ok(())
}

fn main() -> ExitCode {
    let Some(dir) = std::env::args().nth(1) else {
        eprintln!("usage: bundle-books <folder with pg<number>*.epub files>");
        return ExitCode::from(2);
    };
    match run(Path::new(&dir)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_come_from_file_names() {
        assert_eq!(key_from_name(Path::new("pg1342-pride-and-prejudice.epub")).as_deref(), Some("pg1342"));
        assert_eq!(key_from_name(Path::new("PG36.epub")).as_deref(), Some("pg36"));
        assert_eq!(key_from_name(Path::new("dracula.epub")), None);
    }
}
