//! US QWERTY geometry for the error taxonomy (design 7.3, decision D17).
//!
//! Each key has a row and the x position of its centre, in key widths.
//! Row starts follow a standard keyboard: Tab is 1.5 wide, Caps Lock 1.75,
//! left Shift 2.25.

/// (row, x of the first key's centre, unshifted keys, shifted keys)
const ROWS: &[(u8, f64, &str, &str)] = &[
    (0, 0.5, "`1234567890-=", "~!@#$%^&*()_+"),
    (1, 2.0, "qwertyuiop[]\\", "QWERTYUIOP{}|"),
    (2, 2.25, "asdfghjkl;'", "ASDFGHJKL:\""),
    (3, 2.75, "zxcvbnm,./", "ZXCVBNM<>?"),
];

/// The space bar sits under these bottom row keys.
const SPACE_NEIGHBOURS: &str = "cvbnm";

struct Key {
    base: char,
    row: u8,
    x: f64,
}

fn keys() -> Vec<Key> {
    let mut out = Vec::new();
    for &(row, x0, plain, _) in ROWS {
        for (i, base) in plain.chars().enumerate() {
            out.push(Key { base, row, x: x0 + i as f64 });
        }
    }
    out
}

/// Every typable character and its unshifted key, for example ('A', 'a') and ('!', '1').
pub fn base_map() -> Vec<(char, char)> {
    let mut out = vec![(' ', ' ')];
    for &(_, _, plain, shifted) in ROWS {
        for (b, s) in plain.chars().zip(shifted.chars()) {
            out.push((b, b));
            out.push((s, b));
        }
    }
    out
}

/// Unordered pairs of neighbouring keys (by unshifted character), both directions.
pub fn adjacent_pairs() -> Vec<(char, char)> {
    let ks = keys();
    let mut out = Vec::new();
    for a in &ks {
        for b in &ks {
            if a.base == b.base {
                continue;
            }
            let dx = (a.x - b.x).abs();
            let same_row = a.row == b.row && (dx - 1.0).abs() < 1e-9;
            let next_row = a.row.abs_diff(b.row) == 1 && dx <= 0.75 + 1e-9;
            if same_row || next_row {
                out.push((a.base, b.base));
            }
        }
    }
    for c in SPACE_NEIGHBOURS.chars() {
        out.push((' ', c));
        out.push((c, ' '));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn neighbours(k: char) -> String {
        let mut v: Vec<char> = adjacent_pairs().into_iter().filter(|p| p.0 == k).map(|p| p.1).collect();
        v.sort();
        v.into_iter().collect()
    }

    #[test]
    fn home_row_key_has_six_neighbours() {
        assert_eq!(neighbours('f'), "cdgrtv");
        assert_eq!(neighbours('j'), "hikmnu");
    }

    #[test]
    fn edge_keys_and_space() {
        assert_eq!(neighbours('q'), "12aw");
        assert_eq!(neighbours(' '), "bcmnv");
        assert!(neighbours('b').contains(' '));
    }

    #[test]
    fn adjacency_is_symmetric() {
        let pairs = adjacent_pairs();
        for &(a, b) in &pairs {
            assert!(pairs.contains(&(b, a)), "{a} -> {b} has no reverse");
        }
    }

    #[test]
    fn shifted_characters_map_to_their_key() {
        let m = base_map();
        let base = |c: char| m.iter().find(|p| p.0 == c).map(|p| p.1);
        assert_eq!(base('A'), Some('a'));
        assert_eq!(base('!'), Some('1'));
        assert_eq!(base('"'), Some('\''));
        assert_eq!(base('?'), Some('/'));
        assert_eq!(base(' '), Some(' '));
        // All printable ASCII is covered.
        for c in (b' '..=b'~').map(char::from) {
            assert!(base(c).is_some(), "missing {c:?}");
        }
    }
}
