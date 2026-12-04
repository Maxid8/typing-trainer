//! Text normalizer (design 4.2, decision D11).
//! Output is printable ASCII with single spaces.

use unicode_normalization::char::is_combining_mark;
use unicode_normalization::UnicodeNormalization;

/// Normalized text and the number of characters that had to be removed.
#[derive(Debug, PartialEq, Eq)]
pub struct Normalized {
    pub text: String,
    pub removed: usize,
}

/// Fixed replacements, applied after NFKC.
fn map_char(c: char) -> Option<&'static str> {
    Some(match c {
        '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{201B}' | '\u{2032}' => "'",
        '\u{201C}' | '\u{201D}' | '\u{201E}' | '\u{201F}' | '\u{2033}' => "\"",
        '\u{2026}' => "...",
        '\u{2010}' | '\u{2011}' | '\u{2012}' | '\u{2013}' | '\u{2212}' => "-",
        '\u{2014}' | '\u{2015}' => "--",
        '\u{00AD}' | '\u{200B}' | '\u{200C}' | '\u{200D}' | '\u{2060}' | '\u{FEFF}' => "",
        c if c.is_whitespace() => " ",
        _ => return None,
    })
}

pub fn normalize(input: &str) -> Normalized {
    let mut mapped = String::with_capacity(input.len());
    for c in input.nfkc() {
        match map_char(c) {
            Some(s) => mapped.push_str(s),
            None => mapped.push(c),
        }
    }

    // Remove diacritics: decompose, then drop combining marks (é -> e).
    let mut removed = 0;
    let mut out = String::with_capacity(mapped.len());
    let mut last_space = true; // also trims leading spaces
    for c in mapped.nfd() {
        if is_combining_mark(c) {
            continue;
        }
        if c == ' ' {
            if !last_space {
                out.push(' ');
                last_space = true;
            }
            continue;
        }
        if c.is_ascii_graphic() {
            out.push(c);
            last_space = false;
        } else {
            removed += 1;
        }
    }
    if out.ends_with(' ') {
        out.pop();
    }
    Normalized { text: out, removed }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(s: &str) -> String {
        normalize(s).text
    }

    #[test]
    fn curly_quotes_become_straight() {
        assert_eq!(n("\u{2018}I was there,\u{2019} he said."), "'I was there,' he said.");
        assert_eq!(n("\u{201C}Yes\u{201D}"), "\"Yes\"");
    }

    #[test]
    fn dashes_and_ellipsis() {
        assert_eq!(n("1914\u{2013}18"), "1914-18");
        assert_eq!(n("But\u{2014}no"), "But--no");
        assert_eq!(n("Wait\u{2026}"), "Wait...");
    }

    #[test]
    fn ligatures_and_accents() {
        assert_eq!(n("\u{FB01}nal caf\u{00E9}"), "final cafe");
        assert_eq!(n("na\u{0308}ive"), "naive"); // combining diaeresis
    }

    #[test]
    fn whitespace_is_collapsed_and_trimmed() {
        assert_eq!(n("  a\u{00A0}\u{00A0}b \n\t c  "), "a b c");
        assert_eq!(n("soft\u{00AD}hyphen"), "softhyphen");
    }

    #[test]
    fn untypable_characters_are_removed_and_counted() {
        let r = normalize("snow \u{2603} man \u{4E2D}");
        assert_eq!(r.text, "snow man");
        assert_eq!(r.removed, 2);
    }

    #[test]
    fn output_is_always_printable_ascii() {
        let r = normalize("\u{00BF}Qu\u{00E9}? \u{00C6}sir \u{00DF} \u{1F600} \u{2014} \u{2019}");
        assert!(r.text.chars().all(|c| c == ' ' || c.is_ascii_graphic()), "{:?}", r.text);
    }
}
