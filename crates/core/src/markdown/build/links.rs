//! Links: which `<a>` elements become links, their destinations, and what content they wrap.

use unicode_properties::{GeneralCategory, GeneralCategoryGroup, UnicodeGeneralCategory};

use crate::dom::{Dom, Element, NodeId, NodeKind};
use crate::markdown::{LinkId, link, media};
use crate::urls::Destination;
use crate::{Images, Links, Mode, WarningCode};

use super::Builder;
use super::role::{Role, role};
use super::text::Space;

/// What an `<a>` element becomes.
pub(super) enum Entry {
    /// A link.
    Link,
    /// Its content, as text.
    Text,
    /// Nothing: a self-link in a heading that shows only symbols.
    Dropped,
    /// A link written whole as its accessible name: its content shows nothing.
    Named,
}

/// The content of the open link that goes into it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Wrap {
    /// The content in the first block that has some (all of it, unless the link holds blocks).
    FirstText,
    /// The content of this heading.
    Heading(NodeId),
    /// Nothing more.
    Done,
}

/// The open link.
pub(super) struct ActiveLink {
    pub(super) id: LinkId,
    pub(super) wrap: Wrap,
}

/// Whether an `href` names a fragment of the page itself.
fn is_fragment(href: &str) -> bool {
    href.trim_start_matches(['\t', '\n', '\u{c}', '\r', ' '])
        .starts_with('#')
}

/// Whether the content of `root` shows nothing but whitespace and symbols (punctuation,
/// symbols, marks and format characters), like the `#`, `¶` and `🔗` of self-links.
fn shows_only_symbols(dom: &Dom, root: NodeId) -> bool {
    let symbol = |ch: char| {
        ch.is_whitespace()
            || matches!(
                ch.general_category_group(),
                GeneralCategoryGroup::Punctuation
                    | GeneralCategoryGroup::Symbol
                    | GeneralCategoryGroup::Mark
            )
            || ch.general_category() == GeneralCategory::Format
    };
    let mut next = dom.next_in(root, root, true);
    while let Some(id) = next {
        if let NodeKind::Text(text) = &dom.node(id).kind
            && !text.chars().all(symbol)
        {
            return false;
        }
        let descend = !matches!(role(dom, id), Role::Dropped | Role::Media | Role::Svg);
        next = dom.next_in(root, id, descend);
    }
    true
}

/// File name endings of images (lowercase): a link to one is the image at full size.
const IMAGE_FILE_ENDINGS: [&str; 10] = [
    ".png", ".jpg", ".jpeg", ".gif", ".webp", ".avif", ".svg", ".bmp", ".tif", ".tiff",
];

/// Whether an `href`'s path names an image file (`/images/can-large.png?c=1`).
fn is_image_file(href: &str) -> bool {
    let path = href.split(['?', '#']).next().unwrap_or_default().trim_end();
    IMAGE_FILE_ENDINGS.iter().any(|ending| {
        path.len() > ending.len()
            && path
                .get(path.len() - ending.len()..)
                .is_some_and(|end| end.eq_ignore_ascii_case(ending))
    })
}

/// Whether the content of `root` is images and nothing else to read: at least one `<img>`, and
/// no text but whitespace.
fn shows_only_images(dom: &Dom, root: NodeId) -> bool {
    let mut image = false;
    let mut next = dom.next_in(root, root, true);
    while let Some(id) = next {
        match &dom.node(id).kind {
            NodeKind::Text(text) if !text.chars().all(char::is_whitespace) => return false,
            _ => {}
        }
        let role = role(dom, id);
        image |= role == Role::Image;
        let descend = !matches!(role, Role::Dropped | Role::Image | Role::Media | Role::Svg);
        next = dom.next_in(root, id, descend);
    }
    image
}

/// Whether the content of `root` shows nothing at all: no text but whitespace, no image,
/// media or math, and no graphic with a name. An icon drawn by a style sheet or an unnamed
/// graphic is all it holds.
fn shows_nothing(dom: &Dom, root: NodeId) -> bool {
    let mut next = dom.next_in(root, root, true);
    while let Some(id) = next {
        if let NodeKind::Text(text) = &dom.node(id).kind
            && !text.chars().all(char::is_whitespace)
        {
            return false;
        }
        let role = role(dom, id);
        match role {
            Role::Image | Role::Media | Role::Math => return false,
            Role::Svg
                if dom
                    .element(id)
                    .is_some_and(|element| media::svg_name(dom, id, element).is_some()) =>
            {
                return false;
            }
            _ => {}
        }
        let descend = !matches!(role, Role::Dropped | Role::Svg);
        next = dom.next_in(root, id, descend);
    }
    true
}

/// The first heading inside `root`, if there is one outside dropped content and code.
fn first_heading(dom: &Dom, root: NodeId) -> Option<NodeId> {
    let mut next = dom.next_in(root, root, true);
    while let Some(id) = next {
        let role = role(dom, id);
        if let Role::Heading(_) = role {
            return Some(id);
        }
        let descend = !matches!(role, Role::Dropped | Role::Code | Role::Media | Role::Svg);
        next = dom.next_in(root, id, descend);
    }
    None
}

/// A link title: newlines become spaces, and other control characters but tabs are dropped.
/// `None` when it shows nothing.
pub(super) fn title(value: &str) -> Option<String> {
    let title: String = value
        .chars()
        .filter_map(|ch| match ch {
            '\n' | '\r' | '\u{c}' => Some(' '),
            '\t' => Some(ch),
            _ if ch.is_ascii_control() => None,
            _ => Some(ch),
        })
        .collect();
    (!title.trim().is_empty()).then_some(title)
}

impl Builder {
    /// The URL a link to `href` (on the element `id`) is written with, or `None` when the link is
    /// written as its text: links are text by the options, unsafe, or not URLs at all.
    pub(super) fn destination(&mut self, dom: &Dom, id: NodeId, href: &str) -> Option<String> {
        match self.links {
            Links::Text => return None,
            Links::Clean if is_fragment(href) => return None,
            // Images written without their address (as alt text, or not at all) leave out the
            // link to the full-size file too: a gallery's thumbnails.
            Links::Clean
                if matches!(self.images, Images::Alt | Images::Drop)
                    && is_image_file(href)
                    && shows_only_images(dom, id) =>
            {
                return None;
            }
            _ => {}
        }
        let destination = match self.resolver.link(href) {
            Destination::Url(url) => url,
            Destination::Unresolved(url) => {
                self.warn(WarningCode::RelativeUrlsUnresolved);
                url
            }
            Destination::Unsafe => {
                self.warn(WarningCode::UnsafeUrlRemoved);
                return None;
            }
            Destination::Invalid => return None,
        };
        Some(match self.links {
            Links::Clean => link::without_tracking(&destination).into_owned(),
            _ => destination,
        })
    }

    /// Enters an `<a>` element.
    pub(super) fn enter_link(&mut self, dom: &Dom, id: NodeId, element: &Element) -> Entry {
        let Some(href) = element.attr("href") else {
            return Entry::Text;
        };
        if self.heading.is_some() && is_fragment(href) && shows_only_symbols(dom, id) {
            return Entry::Dropped;
        }
        if self.active.is_some() {
            self.warn(WarningCode::NestedLinkFlattened);
            return Entry::Text;
        }
        let Some(destination) = self.destination(dom, id, href) else {
            return Entry::Text;
        };
        let title = match self.mode {
            Mode::Full => element.attr("title").and_then(title),
            Mode::Llm => None,
        };
        self.targets.push((destination, title));
        let Some(link) = u32::try_from(self.targets.len()).ok().and_then(LinkId::new) else {
            return Entry::Text;
        };
        let wrap = match (self.heading, &self.code) {
            (None, None) => first_heading(dom, id).map_or(Wrap::FirstText, Wrap::Heading),
            _ => Wrap::FirstText,
        };
        self.active = Some(ActiveLink { id: link, wrap });
        if wrap == Wrap::FirstText {
            self.set_link(Some(link));
            // In `full` mode, a link that shows nothing, such as an icon, reads as its
            // accessible name, set apart from the text before it. `llm` mode leaves such links
            // out: they are share buttons, social icons and logos.
            if self.mode == Mode::Full
                && let Some(label) = element.attr("aria-label").and_then(self::title)
                && shows_nothing(dom, id)
            {
                self.push_text(&format!(" {}", label.trim()));
                self.leave_link();
                return Entry::Named;
            }
        }
        Entry::Link
    }

    pub(super) fn leave_link(&mut self) {
        self.set_link(None);
        self.active = None;
    }

    /// Sets the link that content gets from here on. A code span ends where it changes.
    pub(super) fn set_link(&mut self, link: Option<LinkId>) {
        if self.styles.link() == link {
            return;
        }
        self.styles = self.styles.with_link(link);
        let Some((code, styles)) = &mut self.code else {
            return;
        };
        let text = std::mem::take(code);
        let before = std::mem::replace(styles, styles.with_link(link));
        if !text.is_empty() {
            // A space pending in the code stays on this side, if more content follows.
            if self.pending_space == Some(Space::InCode) {
                self.pending_space = Some(Space::AfterCode);
            }
            self.push_code(text, before);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::is_image_file;

    #[test]
    fn image_files_are_named_by_the_end_of_their_path() {
        assert!(is_image_file("/images/can-large.PNG?c=1"));
        assert!(is_image_file("https://ex.com/a.jpeg#top"));
        assert!(!is_image_file("/gallery/2"));
        assert!(!is_image_file(".png"));
        assert!(!is_image_file("/a.png/page"));
    }
}
