//! Character classes, written to match the Python reference: `\w`, `\s` and
//! `str.strip()` there are Unicode aware, and each differs a little from the
//! closest method on `char`.

use unicode_properties::{GeneralCategoryGroup, UnicodeGeneralCategory};

/// A letter or a number in any script (Python's `[^\W_]`).
pub(crate) fn is_alnum(c: char) -> bool {
    if c.is_ascii() {
        return c.is_ascii_alphanumeric();
    }
    matches!(
        c.general_category_group(),
        GeneralCategoryGroup::Letter | GeneralCategoryGroup::Number
    )
}

/// A letter, a number or "_" (Python's `\w`). Combining marks do not count.
pub(crate) fn is_word(c: char) -> bool {
    c == '_' || is_alnum(c)
}

/// Whitespace as Python's `\s` and `str.strip()` see it: Unicode White_Space
/// plus the four ASCII separators U+001C to U+001F.
pub(crate) fn is_space(c: char) -> bool {
    c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
}

/// `[A-Za-z0-9_]`.
pub(crate) fn is_name_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// Does `text` start with `word`, in either case of ASCII letters only?
pub(crate) fn starts_with_ci(text: &str, word: &str) -> bool {
    text.as_bytes()
        .get(..word.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(word.as_bytes()))
}

/// A Telegram username: a letter, then 3 to 31 letters, digits or "_".
pub(crate) fn is_username(s: &str) -> bool {
    let b = s.as_bytes();
    (4..=32).contains(&b.len()) && b[0].is_ascii_alphabetic() && b.iter().all(|&c| is_name_byte(c))
}

/// One or more ASCII digits.
pub(crate) fn is_digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}
