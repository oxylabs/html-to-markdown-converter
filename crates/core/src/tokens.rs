//! The token estimate (`estimate-v1`): no tokenizer is exact for every model, so the count is a
//! weighted sum of characters and runs by script, calibrated against OpenAI's `o200k_base` on
//! real pages (there, the estimate is a median of 1.10 times the exact count, below it on about
//! one page in nine). Integer arithmetic only: the same text gives the same count everywhere.
//!
//! Counts are kept in thousandths of a token, so the estimates of pieces joined by whitespace
//! add up exactly; a count is rounded up once, at the end.

use unicode_properties::{GeneralCategoryGroup, UnicodeGeneralCategory};

/// The name of the method, for the result's `tokenizer` field.
pub(crate) const TOKENIZER: &str = "estimate-v1";

/// Weights in thousandths of a token: per character of a class, and per run of a class.
const LATIN: u64 = 109;
/// Latin letters with diacritics, which split words into more tokens.
const LATIN_EXTENDED: u64 = 2961;
/// Per run of Latin letters (a word).
const WORD: u64 = 358;
const DIGIT: u64 = 447;
const DIGIT_RUN: u64 = 1002;
const PUNCTUATION: u64 = 354;
const PUNCTUATION_RUN: u64 = 569;
const SPACE: u64 = 299;
/// A space, tab or line feed alone: what separators between blocks cost.
pub(crate) const SPACE_UNITS: u64 = SPACE;
/// Letters of other alphabets (Cyrillic, Greek, Arabic, Hebrew and others), and their words.
const ALPHABET: u64 = 33;
const ALPHABET_RUN: u64 = 1780;
/// Han, kana and Hangul characters.
const CJK: u64 = 983;
/// Other punctuation and symbols, emoji included.
const SYMBOL: u64 = 366;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    Latin,
    LatinExtended,
    Digit,
    Punctuation,
    Space,
    Cyrillic,
    Greek,
    RightToLeft,
    OtherLetter,
    Cjk,
    Symbol,
}

impl Class {
    fn of(c: char) -> Class {
        if c.is_ascii() {
            return match c {
                'a'..='z' | 'A'..='Z' => Class::Latin,
                '0'..='9' => Class::Digit,
                ' ' | '\n' | '\t' => Class::Space,
                _ => Class::Punctuation,
            };
        }
        match u32::from(c) {
            0x00C0..=0x024F | 0x1E00..=0x1EFF => Class::LatinExtended,
            0x0400..=0x052F => Class::Cyrillic,
            0x0370..=0x03FF => Class::Greek,
            0x0590..=0x06FF | 0x0750..=0x077F | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFF => {
                Class::RightToLeft
            }
            0x3400..=0x9FFF
            | 0xF900..=0xFAFF
            | 0x20000..=0x3134F
            | 0x3040..=0x30FF
            | 0xAC00..=0xD7AF
            | 0x1100..=0x11FF => Class::Cjk,
            _ => match c.general_category_group() {
                GeneralCategoryGroup::Letter | GeneralCategoryGroup::Mark => Class::OtherLetter,
                GeneralCategoryGroup::Number => Class::Digit,
                GeneralCategoryGroup::Separator => Class::Space,
                _ => Class::Symbol,
            },
        }
    }

    /// The class whose runs count: Latin letters with and without diacritics make one word.
    fn run(self) -> Class {
        match self {
            Class::LatinExtended => Class::Latin,
            other => other,
        }
    }
}

/// The class of an ASCII character, as [`Class::of`] gives it.
fn ascii_class(byte: u8) -> Class {
    match byte {
        b'a'..=b'z' | b'A'..=b'Z' => Class::Latin,
        b'0'..=b'9' => Class::Digit,
        b' ' | b'\n' | b'\t' => Class::Space,
        _ => Class::Punctuation,
    }
}

/// The weight of one character of a class.
fn weight(class: Class) -> u64 {
    match class {
        Class::Latin => LATIN,
        Class::LatinExtended => LATIN_EXTENDED,
        Class::Digit => DIGIT,
        Class::Punctuation => PUNCTUATION,
        Class::Space => SPACE,
        Class::Cyrillic | Class::Greek | Class::RightToLeft | Class::OtherLetter => ALPHABET,
        Class::Cjk => CJK,
        Class::Symbol => SYMBOL,
    }
}

/// The weight of a run of a class (see [`Class::run`]).
fn run_weight(run: Class) -> u64 {
    match run {
        Class::Latin => WORD,
        Class::Digit => DIGIT_RUN,
        Class::Punctuation => PUNCTUATION_RUN,
        Class::Cyrillic | Class::Greek | Class::RightToLeft | Class::OtherLetter => ALPHABET_RUN,
        _ => 0,
    }
}

/// The estimate of `text` in thousandths of a token. Stretches of ASCII, most of any page,
/// are read byte by byte, without decoding characters.
pub(crate) fn units(text: &str) -> u64 {
    let mut total = 0u64;
    let mut previous: Option<Class> = None;
    let mut add = |class: Class| {
        total += weight(class);
        let run = class.run();
        if previous != Some(run) {
            total += run_weight(run);
        }
        previous = Some(run);
    };
    let mut rest = text;
    loop {
        let ascii = rest
            .bytes()
            .position(|b| !b.is_ascii())
            .unwrap_or(rest.len());
        let (head, tail) = rest.split_at(ascii);
        head.bytes().for_each(|byte| add(ascii_class(byte)));
        let mut chars = tail.chars();
        let Some(c) = chars.next() else {
            break;
        };
        add(Class::of(c));
        rest = chars.as_str();
    }
    total
}

/// Whether a line of text without spaces, such as Chinese or Japanese, may be cut right after
/// `c`: a Han or kana character, or CJK or fullwidth punctuation. The estimates of the pieces
/// on both sides of such a cut add up, as they do at a space: these classes have no weight per
/// run. Hangul is not among them: Korean puts spaces between words.
pub(crate) fn breaks_after(c: char) -> bool {
    matches!(
        u32::from(c),
        0x3000..=0x30FF | 0x3400..=0x9FFF | 0xF900..=0xFAFF | 0xFF00..=0xFFEF | 0x20000..=0x3134F
    ) && run_weight(Class::of(c).run()) == 0
}

/// Thousandths of a token as whole tokens, rounded up.
pub(crate) fn tokens(units: u64) -> u64 {
    units.div_ceil(1000)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_unicode_tables_are_the_pinned_version() {
        // Token counts, emphasis and link text depend on the general categories: a newer
        // table changes them for newly assigned characters, so the version is pinned exactly.
        assert_eq!(unicode_properties::UNICODE_VERSION, (17, 0, 0));
    }

    #[test]
    fn pieces_cut_after_han_kana_or_their_punctuation_add_up() {
        let text = "\u{8fd9}\u{662f}\u{3002}\u{30c6}\u{30b9}\u{30c8}\u{ff0c}A1\u{ff21}\u{ff11}";
        for (at, c) in text.char_indices() {
            let cut = at + c.len_utf8();
            if breaks_after(c) {
                let (a, b) = text.split_at(cut);
                assert_eq!(units(a) + units(b), units(text), "{a:?} {b:?}");
            }
        }
        // Fullwidth letters and digits make runs, so no cut falls after them; Hangul has none.
        assert!(!breaks_after('\u{ff21}') && !breaks_after('\u{ff11}'));
        assert!(!breaks_after('\u{d55c}') && !breaks_after('a'));
        assert!(breaks_after('\u{3002}') && breaks_after('\u{ff0c}'));
    }

    #[test]
    fn pieces_joined_by_whitespace_add_up() {
        let (a, b) = ("Hello, world 42.", "Bonjour, monde — café!");
        assert_eq!(
            units(&format!("{a}\n\n{b}")),
            units(a) + units("\n\n") + units(b)
        );
    }

    #[test]
    fn empty_text_has_no_tokens() {
        assert_eq!(tokens(units("")), 0);
    }

    #[test]
    fn english_is_near_four_characters_a_token() {
        let text =
            "The museum opens its new wing on Saturday, with three galleries of early photographs.";
        // o200k_base: 16 tokens; the test allows the estimate a quarter above that.
        assert!(
            (16..=20).contains(&tokens(units(text))),
            "{}",
            tokens(units(text))
        );
    }
}
