# const-regex

Fork of [leo60228/const-regex](https://github.com/leo60228/const-regex),
modernized: `regex-automata` 0.1 → 0.4, `syn` 1 → 2, edition 2018 → 2024.

Changes from upstream 0.1.0 (see `0.2.0`):

- `$` (and `\A`) anchors are supported now. Upstream 0.1.0 panicked with
  `anchors such as ^, $, \A and \z are not supported`, so a pattern like
  `^[a-zA-Z0-9_.:-]+$` could not even be compiled.
- The generated matcher follows regex search semantics. Before, a pattern
  without `$` matched a mere prefix (`"a b"` matched `^[a-z]+`), and there
  was no way to require a full match. Now the end-of-input transition is
  checked after the last byte, so `^...$` is a true full match.
- Generated code is deterministic (states and transitions are emitted in
  sorted order).
- `tests/equivalence.rs` checks every listed pattern/input pair against the
  `regex` crate's `is_match`.

<!-- cargo-sync-readme start -->

Proc macro to match regexes in const fns. The regex must be a string literal, but the bytes
matched can be any value.

The macro expects an `&[u8]`, but you can easily use `str::as_bytes`.

Matching follows the usual regex search semantics: it returns `true` if
the pattern matches anywhere in the input. A leading `^` anchors the
match to the start of the input, and a trailing `$` requires the match to
end at the end of the input, so `^[a-z]+$` only matches inputs that
consist entirely of lowercase ASCII letters.

```rust
const fn this_crate(bytes: &[u8]) -> bool {
    const_regex::match_regex!("^(meta-)*regex matching", bytes)
}

assert!(this_crate(b"meta-meta-regex matching"));
assert!(!this_crate(b"a good idea"));
```

<!-- cargo-sync-readme end -->
