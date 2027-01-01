// SPDX-License-Identifier: GPL-3.0-or-later
//! Finding and replacing plain text.

use std::ops::Range;

fn same(a: char, b: char, match_case: bool) -> bool {
    a == b || (!match_case && a.to_lowercase().eq(b.to_lowercase()))
}

// the length in bytes of `query` at the start of `text`, if it is there
fn starts_with(text: &str, query: &str, match_case: bool) -> Option<usize> {
    let mut chars = text.chars();
    let mut length = 0;
    for wanted in query.chars() {
        let found = chars.next()?;
        if !same(found, wanted, match_case) {
            return None;
        }
        length += found.len_utf8();
    }
    Some(length)
}

/// Where `query` appears, as byte ranges that do not overlap.
pub fn find(text: &str, query: &str, match_case: bool) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    if query.is_empty() {
        return found;
    }
    let mut from = 0;
    for (at, _) in text.char_indices() {
        if at >= from
            && let Some(length) = starts_with(&text[at..], query, match_case)
        {
            found.push(at..at + length);
            from = at + length;
        }
    }
    found
}

/// The text with every one of `ranges`, which are in order, replaced.
pub fn replace(text: &str, ranges: &[Range<usize>], with: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut done = 0;
    for range in ranges {
        out.push_str(&text[done..range.start]);
        out.push_str(with);
        done = range.end;
    }
    out.push_str(&text[done..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_without_overlapping() {
        assert_eq!(find("aaaa", "aa", true), [0..2, 2..4]);
        assert_eq!(find("abc", "", true), []);
        assert_eq!(find("abc", "abcd", true), []);
    }

    #[test]
    fn case_can_be_ignored_beyond_ascii() {
        assert_eq!(find("Été été", "été", false), [0..5, 6..11]);
        assert_eq!(find("Été été", "été", true).first(), Some(&(6..11)));
    }

    #[test]
    fn replaces_every_match() {
        let text = "one two one";
        assert_eq!(replace(text, &find(text, "one", true), "1"), "1 two 1");
        assert_eq!(replace(text, &[], "1"), text);
        // what is put in is not searched again
        assert_eq!(replace("aa", &find("aa", "a", true), "aa"), "aaaa");
    }
}
