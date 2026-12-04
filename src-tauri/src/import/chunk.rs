//! Chunker (design 4.3): normalized paragraphs to passages of at most
//! MAX_PASSAGE characters. Input must be ASCII (byte index = char index).

pub const MAX_PASSAGE: usize = 600;

/// Same rule as `isSentenceEnd` in the TypeScript engine: the position after
/// `.`, `!` or `?` (plus closing quotes or brackets), followed by a space or
/// the text end.
pub fn is_sentence_end(text: &[u8], b: usize) -> bool {
    if b == 0 || b > text.len() {
        return false;
    }
    if b == text.len() {
        return true;
    }
    if text[b] != b' ' {
        return false;
    }
    let mut i = b;
    while i > 0 && matches!(text[i - 1], b'\'' | b'"' | b')') {
        i -= 1;
    }
    i > 0 && matches!(text[i - 1], b'.' | b'!' | b'?')
}

/// Splits one paragraph into pieces of at most `max` characters.
fn split_long(p: &str, max: usize) -> Vec<String> {
    let bytes = p.as_bytes();
    let mut pieces = Vec::new();
    let mut start = 0;
    while bytes.len() - start > max {
        let limit = start + max;
        // Prefer the last sentence end inside the limit.
        let cut = (start + 1..=limit)
            .rev()
            .find(|&b| is_sentence_end(bytes, b))
            // Else the last space inside the limit.
            .or_else(|| (start + 1..limit).rev().find(|&b| bytes[b] == b' '))
            // Else a hard cut (a single "word" longer than the limit).
            .unwrap_or(limit);
        pieces.push(p[start..cut].trim().to_string());
        start = cut;
        while start < bytes.len() && bytes[start] == b' ' {
            start += 1;
        }
    }
    if start < bytes.len() {
        pieces.push(p[start..].to_string());
    }
    pieces
}

/// Joins whole paragraphs (or pieces of long ones) while they fit.
pub fn chunk(paragraphs: &[String], max: usize) -> Vec<String> {
    let mut passages = Vec::new();
    let mut current = String::new();
    for p in paragraphs {
        debug_assert!(p.is_ascii(), "chunker expects normalized ASCII text");
        for piece in split_long(p, max) {
            if !current.is_empty() && current.len() + 1 + piece.len() > max {
                passages.push(std::mem::take(&mut current));
            }
            if !current.is_empty() {
                current.push(' ');
            }
            current.push_str(&piece);
        }
    }
    if !current.is_empty() {
        passages.push(current);
    }
    passages
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn sentence_end_rule_matches_the_engine() {
        let t = b"Hi there. Go 'now!' Done";
        let ends: Vec<usize> = (0..=t.len()).filter(|&b| is_sentence_end(t, b)).collect();
        assert_eq!(ends, vec![9, 19, 24]);
        assert!(!is_sentence_end(b"book,' thought", 6));
        assert!(!is_sentence_end(b"3.14 x", 2));
    }

    #[test]
    fn short_paragraphs_are_joined_while_they_fit() {
        let out = chunk(&s(&["aaaa.", "bbbb.", "cccc."]), 11);
        assert_eq!(out, s(&["aaaa. bbbb.", "cccc."]));
    }

    #[test]
    fn long_paragraph_is_cut_at_sentence_ends() {
        let out = chunk(&s(&["One two. Three four. Five six."]), 20);
        // "One two. Three four." is exactly 20 characters, so it fits.
        assert_eq!(out, s(&["One two. Three four.", "Five six."]));
        let out = chunk(&s(&["One two. Three four. Five six."]), 19);
        assert_eq!(out, s(&["One two.", "Three four.", "Five six."]));
    }

    #[test]
    fn long_sentence_is_cut_at_a_space() {
        let out = chunk(&s(&["aaa bbb ccc ddd"]), 8);
        assert_eq!(out, s(&["aaa bbb", "ccc ddd"]));
    }

    #[test]
    fn a_word_longer_than_the_limit_is_hard_cut() {
        let out = chunk(&s(&["abcdefghij"]), 4);
        assert_eq!(out, s(&["abcd", "efgh", "ij"]));
    }

    #[test]
    fn passages_respect_the_limit_and_keep_all_words() {
        let para: Vec<String> = (0..40)
            .map(|i| format!("Sentence number {i} has a few words. And another one here!"))
            .collect();
        let out = chunk(&para, MAX_PASSAGE);
        assert!(out.iter().all(|p| !p.is_empty() && p.len() <= MAX_PASSAGE));
        assert_eq!(out.join(" "), para.join(" "));
    }
}
