//! Content that only a script shows. Pages often leave an empty element where an image or a
//! block of content goes, which their script fills, and put the content itself in a
//! `<noscript>` right after it for visitors without JavaScript. Without the script the empty
//! element shows nothing, so that `<noscript>` is shown instead, as such a visitor would see
//! the page. A notice about JavaScript and a tracking frame are not content.

use html5ever::local_name;

use std::collections::HashMap;

use super::{Dom, NodeId, NodeKind, Step};

/// What the content of a node holds, as the fallback rules read it.
#[derive(Clone, Copy, Default)]
struct Holds {
    /// Text that is not only white space.
    text: bool,
    /// Text about JavaScript.
    javascript: bool,
    /// A frame, object or embedded content.
    frame: bool,
    /// Something other than images and their wrappers: text, or any other element.
    not_image: bool,
    /// An image, outside the content of another image.
    image: bool,
}

impl Holds {
    /// Adds a child of the node: `child` is the child, `inside` what the child's content holds.
    fn add(&mut self, dom: &Dom, child: NodeId, inside: Holds) {
        self.text |= inside.text;
        self.javascript |= inside.javascript;
        self.frame |= inside.frame;
        match &dom.node(child).kind {
            NodeKind::Text(text) => {
                if !text.chars().all(char::is_whitespace) {
                    self.text = true;
                    self.not_image = true;
                }
                self.javascript |= text.to_lowercase().contains("javascript");
            }
            NodeKind::Comment(_) => {}
            NodeKind::Element(element) => match element.html_name() {
                Some(
                    &local_name!("iframe")
                    | &local_name!("frame")
                    | &local_name!("frameset")
                    | &local_name!("object")
                    | &local_name!("embed"),
                ) => {
                    self.frame = true;
                    self.not_image = true;
                }
                // What an image holds is not looked at.
                Some(&local_name!("img")) => self.image = true,
                Some(
                    &local_name!("picture")
                    | &local_name!("source")
                    | &local_name!("a")
                    | &local_name!("span")
                    | &local_name!("div"),
                ) => {
                    self.not_image |= inside.not_image;
                    self.image |= inside.image;
                }
                _ => self.not_image = true,
            },
            _ => self.not_image = true,
        }
    }

    /// Content of a fallback: at least one image, possibly in a link, a picture or a wrapper,
    /// and nothing else; or text that is not a notice about JavaScript, and no frame, object or
    /// embedded content.
    fn is_fallback_content(self) -> bool {
        (self.image && !self.not_image) || (self.text && !self.javascript && !self.frame)
    }
}

impl Dom {
    /// Shows each `<noscript>` that directly follows an empty `<div>` or `<span>` and holds
    /// content: images, or text that is not about JavaScript, and no frames. Tracking pixels
    /// inside it are dropped later, like any others.
    pub(crate) fn show_image_fallbacks(&mut self) {
        let candidates: Vec<NodeId> = self
            .ids()
            .filter(|&id| self.is_noscript_after_placeholder(id))
            .collect();
        // What each node's content holds, found once for each node: a `<noscript>` inside
        // another one is not walked again.
        let mut holds: HashMap<NodeId, Holds> = HashMap::new();
        let fallbacks: Vec<NodeId> = candidates
            .into_iter()
            .filter(|&id| self.holds(id, &mut holds).is_fallback_content())
            .collect();
        for id in fallbacks {
            self.show(id);
        }
    }

    fn is_noscript_after_placeholder(&self, id: NodeId) -> bool {
        let is_noscript = self
            .element(id)
            .and_then(|element| element.html_name())
            .is_some_and(|name| *name == local_name!("noscript"));
        is_noscript
            && self
                .previous_element(id)
                .is_some_and(|before| self.is_placeholder(before))
    }

    /// What the content of `root` holds, walking only the nodes not already in `known`, and
    /// recording each node walked there.
    fn holds(&self, root: NodeId, known: &mut HashMap<NodeId, Holds>) -> Holds {
        if let Some(&found) = known.get(&root) {
            return found;
        }
        let mut open: Vec<Holds> = Vec::new();
        self.walk(root, |step| match step {
            Step::Enter(id) => {
                let found = known.get(&id).copied();
                open.push(found.unwrap_or_default());
                // A node already walked is not walked again.
                found.is_none()
            }
            Step::Leave(id) => {
                let inside = open.pop().unwrap_or_default();
                known.insert(id, inside);
                if let Some(parent) = open.last_mut() {
                    parent.add(self, id, inside);
                }
                true
            }
        });
        known.get(&root).copied().unwrap_or_default()
    }

    /// The element before `id`, past white space and comments.
    fn previous_element(&self, id: NodeId) -> Option<NodeId> {
        let mut at = self.node(id).prev_sibling;
        while let Some(node) = at {
            match &self.node(node).kind {
                NodeKind::Element(_) => return Some(node),
                NodeKind::Text(text) if text.chars().all(char::is_whitespace) => {}
                NodeKind::Comment(_) => {}
                _ => return None,
            }
            at = self.node(node).prev_sibling;
        }
        None
    }

    /// An empty `<div>` or `<span>`: where a script puts the image. An `<img>` without a
    /// source is not one: it takes the source of the `<noscript>` image itself.
    fn is_placeholder(&self, id: NodeId) -> bool {
        let wrapper = self
            .element(id)
            .and_then(|element| element.html_name())
            .is_some_and(|name| matches!(*name, local_name!("div") | local_name!("span")));
        wrapper
            && self
                .ids_of_children(id)
                .all(|child| match &self.node(child).kind {
                    NodeKind::Text(text) => text.chars().all(char::is_whitespace),
                    NodeKind::Comment(_) => true,
                    _ => false,
                })
    }
}

#[cfg(test)]
mod tests {
    use html5ever::local_name;

    use crate::dom::{Dom, NodeId, NodeKind, parse};

    /// A reference check: a walk of each candidate's content. The single pass in
    /// `show_image_fallbacks` must find the same fallbacks.
    fn fallbacks_by_walking(dom: &Dom) -> Vec<NodeId> {
        let holds_content = |root: NodeId| {
            let mut text = String::new();
            let mut next = dom.node(root).first_child;
            while let Some(id) = next {
                match &dom.node(id).kind {
                    NodeKind::Text(t) => {
                        text.push(' ');
                        text.push_str(t);
                    }
                    NodeKind::Element(element)
                        if element.html_name().is_some_and(|name| {
                            matches!(
                                *name,
                                local_name!("iframe")
                                    | local_name!("frame")
                                    | local_name!("frameset")
                                    | local_name!("object")
                                    | local_name!("embed")
                            )
                        }) =>
                    {
                        return false;
                    }
                    _ => {}
                }
                next = dom.next_in(root, id, true);
            }
            !text.trim().is_empty() && !text.to_lowercase().contains("javascript")
        };
        let holds_only_images = |root: NodeId| {
            let mut images = 0usize;
            let mut next = dom.node(root).first_child;
            while let Some(id) = next {
                let mut descend = true;
                match &dom.node(id).kind {
                    NodeKind::Text(text) if text.chars().all(char::is_whitespace) => {}
                    NodeKind::Comment(_) => {}
                    NodeKind::Element(element) => match element.html_name() {
                        Some(&local_name!("img")) => {
                            images += 1;
                            descend = false;
                        }
                        Some(
                            &local_name!("picture")
                            | &local_name!("source")
                            | &local_name!("a")
                            | &local_name!("span")
                            | &local_name!("div"),
                        ) => {}
                        _ => return false,
                    },
                    _ => return false,
                }
                next = dom.next_in(root, id, descend);
            }
            images > 0
        };
        dom.ids()
            .filter(|&id| {
                dom.is_noscript_after_placeholder(id)
                    && (holds_only_images(id) || holds_content(id))
            })
            .collect()
    }

    /// Random documents of noscripts, placeholders, images, frames and text, from a fixed seed.
    fn documents() -> impl Iterator<Item = String> {
        const PARTS: [&str; 16] = [
            "<div></div><noscript>",
            "<span> </span><noscript>",
            "<noscript>",
            "</noscript>",
            "<img src=/a.png>",
            "<picture><source srcset=/b.png><img src=/b.png></picture>",
            "<a href=/x>",
            "</a>",
            "<iframe src=/f></iframe>",
            "words",
            "Please enable JavaScript.",
            " ",
            "<!-- note -->",
            "<p>para</p>",
            "<svg><title>t</title></svg>",
            "<div>",
        ];
        let mut state = 0x9e37_79b9_7f4a_7c15_u64;
        let mut next = move |below: u64| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state % below
        };
        (0..3_000).map(move |_| {
            (0..next(30))
                .filter_map(|_| usize::try_from(next(16)).ok())
                .filter_map(|index| PARTS.get(index).copied())
                .collect()
        })
    }

    #[test]
    fn one_pass_finds_the_fallbacks_a_walk_finds() {
        let mut found = 0;
        for html in documents() {
            let mut dom = parse(&html, 512).dom;
            let expected = fallbacks_by_walking(&dom);
            dom.show_image_fallbacks();
            let shown: Vec<NodeId> = dom.ids().filter(|&id| dom.node(id).shown).collect();
            assert_eq!(shown, expected, "{html}");
            found += usize::from(!expected.is_empty());
        }
        assert!(found > 300, "only {found} documents have fallbacks");
    }
}
