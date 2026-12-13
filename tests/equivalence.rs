//! `match_regex!` must agree with `regex::Regex::is_match` on every
//! pattern/input pair listed here. This pins the search semantics of the
//! macro, including `^`/`$` anchors and empty matches.

use const_regex::match_regex;

macro_rules! check {
    ($pat:literal, $($input:literal),*) => {{
        const fn f(bytes: &[u8]) -> bool {
            match_regex!($pat, bytes)
        }
        let re = regex::Regex::new($pat).unwrap();
        $(
            assert_eq!(
                f($input.as_bytes()),
                re.is_match($input),
                "pattern {:?} input {:?}",
                $pat,
                $input
            );
        )*
    }};
}

#[test]
fn agrees_with_regex_crate() {
    // The Esotereel `NamespacedID` validation pattern: full match only.
    check!(
        "^[a-zA-Z0-9_.:-]+$",
        "core",
        "",
        "a b",
        "a/b",
        "a:b-c_d.e",
        "ABC_123",
        "a\n",
        "a\nb"
    );
    // The crate's own doctest pattern.
    check!(
        "^(meta-)*regex matching",
        "meta-meta-regex matching",
        "a good idea",
        "regex matching",
        "meta-regex matching",
        "xregex matching"
    );
    // Unanchored search.
    check!("foo", "xfooy", "bar", "foo", "");
    // Anchored at the start, open at the end (prefix match).
    check!("^ab", "abc", "xab", "ab", "");
    // Alternation where one branch is end-anchored.
    check!("a$|b", "a", "b", "ax", "ab", "", "ba");
    // Empty matches.
    check!("a*", "", "aaa", "b", "aab");
    check!("a+", "", "aaa", "b");
    // Character class, no anchors.
    check!("[0-9]+", "abc123", "abc", "123", "");
    // Full match, lowercase only.
    check!("^[a-z]+$", "abc", "abc1", "ABC", "");
    // End anchor without a start anchor.
    check!("ab$", "ab", "xab", "abx", "aab", "");
    // Escaped start-of-haystack anchor.
    check!(r"\Aab", "ab", "xab", "abc");
}
