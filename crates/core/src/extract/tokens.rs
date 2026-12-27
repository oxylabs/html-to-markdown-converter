//! Attribute tokens: a `class`, `id`, `role`, `aria-label` or `data-testid` value split on every
//! character that is not an ASCII letter or digit, so `post-header__title` gives `post`,
//! `header`, `title`. Patterns match whole tokens without case, never substrings.

use crate::dom::Element;

use super::patterns;

pub(super) struct Tokens<'a> {
    rest: &'a str,
}

impl<'a> Tokens<'a> {
    pub(super) fn of(value: &'a str) -> Tokens<'a> {
        Tokens { rest: value }
    }
}

impl<'a> Iterator for Tokens<'a> {
    type Item = &'a str;

    fn next(&mut self) -> Option<&'a str> {
        // Only ASCII bytes are looked for, so both cuts are on character boundaries.
        let bytes = self.rest.as_bytes();
        let start = bytes.iter().position(u8::is_ascii_alphanumeric)?;
        let len = bytes
            .iter()
            .skip(start)
            .take_while(|b| b.is_ascii_alphanumeric())
            .count();
        let token = self.rest.get(start..start + len)?;
        self.rest = self.rest.get(start + len..)?;
        Some(token)
    }
}

/// Whether `words`, all lowercase, has the token.
pub(super) fn is_one_of(token: &str, words: &[&str]) -> bool {
    words.iter().any(|word| token.eq_ignore_ascii_case(word))
}

/// Whether one of the tokens is `word`.
pub(super) fn has(tokens: &[&str], word: &str) -> bool {
    tokens.iter().any(|token| token.eq_ignore_ascii_case(word))
}

/// The class names of an element that name what it is. Left out: names that start with two
/// dashes, which are modifiers (`--loading`, `--ads-dark` for a design system's dark theme),
/// and utility classes holding a CSS value in brackets or parentheses
/// (`[--band:var(--cookie-banner-height)]`), whose words are styles.
pub(super) fn naming_classes(element: &Element) -> impl Iterator<Item = &str> {
    element
        .attr("class")
        .into_iter()
        .flat_map(str::split_ascii_whitespace)
        .filter(|class| !class.starts_with("--") && !class.contains(['[', '(']))
}

/// The tokens of an element's naming classes, `id`, `role`, `aria-label` and `data-testid`.
pub(super) fn of_element(element: &Element) -> Vec<&str> {
    naming_classes(element)
        .chain(
            ["id", "role", "aria-label", "data-testid"]
                .into_iter()
                .filter_map(|name| element.attr(name)),
        )
        .flat_map(Tokens::of)
        .collect()
}

/// The soft-boilerplate group the tokens name, if any: the first in the order of the lists.
pub(super) fn negative_group(tokens: &[&str]) -> Option<&'static str> {
    patterns::NEGATIVE_TOKENS
        .iter()
        .find(|(_, words)| tokens.iter().any(|token| is_one_of(token, words)))
        .map(|(group, _)| *group)
        .or_else(|| {
            patterns::PAIRED
                .iter()
                .find(|(_, word, partners)| {
                    has(tokens, word) && partners.iter().any(|partner| has(tokens, partner))
                })
                .map(|(group, _, _)| *group)
        })
}

/// Whether a class name or the `id` of an element starts with the word `modal` (`modal`,
/// `modal-dialog`, `modal_body`, `modal-review-form`): an overlay a script opens, or one of its
/// parts. A control named after one (`modal-trigger`) is not.
pub(super) fn is_modal(element: &Element) -> bool {
    naming_classes(element)
        .chain(element.attr("id"))
        .any(|name| {
            let mut words = Tokens::of(name);
            words
                .next()
                .is_some_and(|word| word.eq_ignore_ascii_case("modal"))
                && !words
                    .next()
                    .is_some_and(|word| is_one_of(word, &patterns::MODAL_CONTROL_WORDS))
        })
}

/// Whether the tokens mark main content: used only for scoring.
pub(super) fn is_positive(tokens: &[&str]) -> bool {
    patterns::POSITIVE_TOKENS
        .iter()
        .any(|word| has(tokens, word))
        || (has(tokens, "md") && has(tokens, "content"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paired_tokens_need_their_partner() {
        assert_eq!(negative_group(&["header", "title"]), None);
        assert_eq!(negative_group(&["site", "header"]), Some("chrome"));
        assert_eq!(negative_group(&["more", "stories"]), Some("related"));
        assert_eq!(negative_group(&["adjust"]), None);
        assert!(is_positive(&["md", "content"]) && !is_positive(&["md"]));
        assert!(is_positive(&["article"]) && is_positive(&["entry", "md"]));
    }

    #[test]
    fn modals_are_named_from_the_start_and_their_controls_are_not_modals() {
        let modal = |html: &str| {
            let dom = crate::dom::parse(html, 512).dom;
            let mut found = None;
            dom.walk(crate::dom::NodeId::DOCUMENT, |step| {
                if let crate::dom::Step::Enter(id) = step
                    && let Some(element) = dom.element(id).filter(|e| e.attr("title").is_some())
                {
                    found = Some(is_modal(element));
                }
                true
            });
            found
        };
        assert_eq!(modal(r#"<div title class="modal fade"></div>"#), Some(true));
        assert_eq!(
            modal(r#"<div title class="x modal_body"></div>"#),
            Some(true)
        );
        assert_eq!(
            modal(r#"<div title id="modal-review-form"></div>"#),
            Some(true)
        );
        assert_eq!(
            modal(r#"<div title class="modal-trigger"></div>"#),
            Some(false)
        );
        assert_eq!(
            modal(r#"<div title class="card-control-modal"></div>"#),
            Some(false)
        );
        assert_eq!(
            modal(r#"<div title class="modalities"></div>"#),
            Some(false)
        );
    }

    #[test]
    fn values_split_on_anything_but_ascii_letters_and_digits() {
        let tokens: Vec<&str> = Tokens::of(" post-header__title Cookie2 é x").collect();
        assert_eq!(tokens, ["post", "header", "title", "Cookie2", "x"]);
    }

    #[test]
    fn class_modifiers_are_not_names() {
        let html = r#"<div class="--ads-dark card --no-aside" id="main-ad"></div>"#;
        let dom = crate::dom::parse(html, 512).dom;
        let mut tokens: Vec<String> = Vec::new();
        dom.walk(crate::dom::NodeId::DOCUMENT, |step| {
            if let crate::dom::Step::Enter(id) = step
                && let Some(element) = dom.element(id).filter(|e| e.attr("id").is_some())
            {
                tokens = of_element(element).into_iter().map(str::to_owned).collect();
            }
            true
        });
        assert_eq!(tokens, ["card", "main", "ad"]);
    }
}
