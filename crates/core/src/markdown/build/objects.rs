//! Images, media and math.

use crate::dom::{Dom, Element, NodeId};
use crate::markdown::media::{self, Source};
use crate::markdown::{Block, Image, Inline, LinkId};
use crate::urls::Destination;
use crate::{Images, Mode, WarningCode};

use super::Builder;
use super::links::title;

/// The text of the TeX annotation (`encoding="application/x-tex"`) inside a `<math>`.
fn tex_annotation(dom: &Dom, math: NodeId) -> Option<String> {
    let mut next = dom.next_in(math, math, true);
    while let Some(id) = next {
        if let Some(element) = dom.element(id)
            && &*element.local == "annotation"
            && element
                .attr("encoding")
                .is_some_and(|encoding| encoding.trim().eq_ignore_ascii_case("application/x-tex"))
        {
            return Some(dom.text_without_code(id));
        }
        next = dom.next_in(math, id, true);
    }
    None
}

impl Builder {
    /// Writes `<math>`: the TeX of an `application/x-tex` annotation, or else `alttext`, as a
    /// code span, or a `math` code block when `display="block"`. Returns whether that was done;
    /// otherwise the element's text shows.
    pub(super) fn math(&mut self, dom: &Dom, id: NodeId, element: &Element) -> bool {
        let Some(tex) =
            tex_annotation(dom, id).or_else(|| element.attr("alttext").map(str::to_owned))
        else {
            return false;
        };
        // Like all code, TeX keeps no control characters but tabs and newlines.
        let tex: String = tex
            .chars()
            .filter(|&ch| !ch.is_ascii_control() || matches!(ch, '\t' | '\n'))
            .collect();
        let tex = tex.trim();
        if tex.is_empty() {
            return false;
        }
        let block = element
            .attr("display")
            .is_some_and(|display| display.trim().eq_ignore_ascii_case("block"));
        if block
            && self.pre.is_none()
            && self.code.is_none()
            && self.heading.is_none()
            && !self.term
            && self.cell.is_none()
        {
            self.end_block();
            self.started = true;
            self.containers
                .push(Block::Code(Some("math".to_owned()), format!("{tex}\n")));
        } else {
            self.enter_code();
            self.push_text(tex);
            self.leave_code();
        }
        true
    }

    /// An `<img>` element: an image with a usable source, else its alt text. Tracking pixels
    /// show nothing, and in code an image is its alt text.
    pub(super) fn image(&mut self, dom: &Dom, id: NodeId, element: &Element) {
        if media::is_tracking_pixel(element) {
            return;
        }
        let alt = element.attr("alt").map(media::one_line).unwrap_or_default();
        match self.images {
            Images::Drop => return,
            Images::WithAlt if alt.trim().is_empty() => return,
            Images::Alt => {
                if !alt.trim().is_empty() {
                    self.push_alt(&alt);
                }
                return;
            }
            _ => {}
        }
        let source = media::image_source(dom, id, element, &self.resolver);
        if source.data_uri {
            self.warn(WarningCode::DataUriOmitted);
        }
        if source.unsafe_url {
            self.warn(WarningCode::UnsafeUrlRemoved);
        }
        let Source {
            url: Some((url, unresolved)),
            ..
        } = source
        else {
            self.push_alt(&alt);
            return;
        };
        if unresolved {
            self.warn(WarningCode::RelativeUrlsUnresolved);
        }
        if self.code.is_some() {
            self.push_alt(&alt);
            return;
        }
        let title = match self.mode {
            Mode::Full => element.attr("title").and_then(title),
            Mode::Llm => None,
        };
        // In a link that wraps other content, an image keeps a link of its own.
        let mut styles = self.styles;
        if let Some(active) = &self.active
            && styles.link().is_none()
        {
            styles = styles.with_link(Some(active.id));
        }
        self.started = true;
        self.push_pending_space(styles);
        self.end_run();
        let image = Image {
            alt,
            source: url,
            title,
        };
        self.items.push(Inline::Image(Box::new(image), styles));
    }

    /// Video, audio and embedded content: a link to an `http(s)` source, named by the
    /// element's `title` or `aria-label`, or else by the URL (an autolink).
    pub(super) fn media(&mut self, dom: &Dom, id: NodeId, element: &Element) {
        let Some(src) = media::media_source(dom, id, element) else {
            return;
        };
        let url = match self.resolver.source(src) {
            Destination::Url(url) => url,
            Destination::Unresolved(url) => {
                self.warn(WarningCode::RelativeUrlsUnresolved);
                url
            }
            Destination::Unsafe | Destination::Invalid => return,
        };
        let name = ["title", "aria-label"]
            .iter()
            .filter_map(|name| element.attr(name))
            .map(media::one_line)
            .find(|name| !name.is_empty())
            .unwrap_or_else(|| url.clone());
        if self.active.is_some() {
            self.warn(WarningCode::NestedLinkFlattened);
            self.push_text(&name);
            return;
        }
        self.targets.push((url, None));
        let Some(link) = u32::try_from(self.targets.len()).ok().and_then(LinkId::new) else {
            return;
        };
        self.styles = self.styles.with_link(Some(link));
        self.push_text(&name);
        self.styles = self.styles.with_link(None);
    }
}
