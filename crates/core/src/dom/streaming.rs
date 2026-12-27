//! React streaming: content the server sent late, put where the page's own script would put it.
//!
//! A streamed page first sends a boundary, `<!--$?--><template id="B:0"></template>` followed by
//! a fallback (a skeleton or "Loading…") up to `<!--/$-->`, and later the content in a hidden
//! segment, `<div hidden id="S:0">…</div>`, with a script that replaces the fallback by the
//! segment's children. A segment can also fill a placeholder, `<template id="P:0">`. Without
//! the script the content stays hidden and the skeleton shows, so the same replacement is done
//! here, before anything reads the tree.

use std::collections::{HashMap, HashSet};

use super::{Boundary, Dom, NodeId, NodeKind};

/// The steps allowed for finding boundary ends, per node of the document. Each parent's
/// children are counted once, which takes at most one step per node; only segments that bring
/// boundaries with them make a parent count again.
const STEPS_PER_NODE: usize = 8;

/// The end of each boundary, found in one pass over the children of the boundary's parent.
struct Ends<'a> {
    /// The `<template id="B:…">` elements.
    boundaries: &'a HashSet<NodeId>,
    /// For each parent counted: the end of the boundary of each template among its children.
    by_parent: HashMap<NodeId, HashMap<NodeId, Option<NodeId>>>,
    steps_left: usize,
}

/// What [`Ends::of`] finds.
enum End {
    At(NodeId),
    None,
    /// The steps ran out: the document is built to make this slow.
    OutOfSteps,
}

impl Ends<'_> {
    /// The comment that ends the boundary `template` starts: the first `<!--/$-->` among the
    /// template's following siblings that is not the end of a boundary nested in the fallback.
    fn of(&mut self, dom: &Dom, template: NodeId) -> End {
        let Some(parent) = dom.node(template).parent else {
            return End::None;
        };
        if !self.by_parent.contains_key(&parent) {
            let Some(ends) = self.count(dom, parent) else {
                return End::OutOfSteps;
            };
            self.by_parent.insert(parent, ends);
        }
        match self
            .by_parent
            .get(&parent)
            .and_then(|ends| ends.get(&template))
        {
            Some(Some(end)) => End::At(*end),
            _ => End::None,
        }
    }

    /// The ends of the boundaries among the children of `parent`. A template's boundary ends at
    /// the first `<!--/$-->` met while as many boundaries are open as at the template.
    fn count(&mut self, dom: &Dom, parent: NodeId) -> Option<HashMap<NodeId, Option<NodeId>>> {
        let mut ends = HashMap::new();
        let mut waiting: Vec<(NodeId, usize)> = Vec::new();
        let mut open = 0usize;
        for child in dom.ids_of_children(parent) {
            self.steps_left = self.steps_left.checked_sub(1)?;
            match dom.node(child).kind {
                NodeKind::Comment(Boundary::Start) => open += 1,
                NodeKind::Comment(Boundary::End) => {
                    while let Some(&(template, at)) = waiting.last()
                        && at == open
                    {
                        waiting.pop();
                        ends.insert(template, Some(child));
                    }
                    open = open.saturating_sub(1);
                }
                _ if self.boundaries.contains(&child) => waiting.push((child, open)),
                _ => {}
            }
        }
        for (template, _) in waiting {
            ends.insert(template, None);
        }
        Some(ends)
    }

    /// Forgets the ends found among the children of `parent`, which changed.
    fn forget(&mut self, parent: NodeId) {
        self.by_parent.remove(&parent);
    }
}

impl Dom {
    /// Moves each streamed segment's children (a `<template>` segment's contents) to its
    /// boundary or placeholder, and removes the fallback, the template and the empty segment.
    /// Segments without a matching template stay as they are.
    pub(crate) fn place_streamed_segments(&mut self) {
        if self.streamed.is_empty() {
            return;
        }
        let mut templates: HashMap<String, NodeId> = HashMap::new();
        let mut segments: Vec<(String, NodeId)> = Vec::new();
        for &id in &self.streamed {
            let Some(name) = self.element(id).and_then(|element| element.attr("id")) else {
                continue;
            };
            match name.split_once(':') {
                Some(("S", suffix)) => segments.push((suffix.to_owned(), id)),
                Some(_) => {
                    templates.entry(name.to_owned()).or_insert(id);
                }
                None => {}
            }
        }
        let boundaries: HashSet<NodeId> = templates
            .iter()
            .filter(|(name, _)| name.starts_with("B:"))
            .map(|(_, &id)| id)
            .collect();
        let mut ends = Ends {
            boundaries: &boundaries,
            by_parent: HashMap::new(),
            steps_left: self.len().saturating_mul(STEPS_PER_NODE),
        };
        for (suffix, segment) in segments {
            // A segment written as a `<template>` holds its content in the template's contents.
            let source = self
                .template_contents
                .get(&segment)
                .copied()
                .unwrap_or(segment);
            let target = if let Some(&boundary) = templates.get(&format!("B:{suffix}")) {
                let end = match ends.of(self, boundary) {
                    End::At(end) => end,
                    End::None => continue,
                    End::OutOfSteps => return,
                };
                // A segment that holds its own boundary would move into itself.
                if self.is_inside(end, segment) || self.is_inside(end, source) {
                    continue;
                }
                // The fallback: everything between the template and the end of the boundary.
                // It holds as many boundary starts as ends, so the other boundaries keep theirs.
                while let Some(fallback) = self.node(boundary).next_sibling {
                    if fallback == end {
                        break;
                    }
                    self.detach(fallback);
                }
                (end, boundary)
            } else if let Some(&placeholder) = templates.get(&format!("P:{suffix}")) {
                if self.is_inside(placeholder, segment) || self.is_inside(placeholder, source) {
                    continue;
                }
                (placeholder, placeholder)
            } else {
                continue;
            };
            let (before, template) = target;
            // Boundary comments or templates among the moved children change the ends among
            // the children they join and leave.
            if self.ids_of_children(source).any(|child| {
                boundaries.contains(&child)
                    || matches!(
                        self.node(child).kind,
                        NodeKind::Comment(Boundary::Start | Boundary::End)
                    )
            }) {
                if let Some(parent) = self.node(before).parent {
                    ends.forget(parent);
                }
                ends.forget(source);
            }
            self.move_children_before(source, before);
            self.detach(template);
            self.detach(segment);
        }
    }

    /// Whether `id` is `ancestor` or inside it.
    fn is_inside(&self, id: NodeId, ancestor: NodeId) -> bool {
        let mut at = Some(id);
        while let Some(node) = at {
            if node == ancestor {
                return true;
            }
            at = self.node(node).parent;
        }
        false
    }

    fn move_children_before(&mut self, from: NodeId, before: NodeId) {
        while let Some(child) = self.node(from).first_child {
            self.detach(child);
            self.insert_before(before, child);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use crate::dom::{Boundary, Dom, NodeId, NodeKind, Step, parse};

    /// A reference placement: a walk over the following siblings for each boundary. The
    /// counting in `place_streamed_segments` must give the same tree.
    fn place_by_walking(dom: &mut Dom) {
        let mut templates: HashMap<String, NodeId> = HashMap::new();
        let mut segments: Vec<(String, NodeId)> = Vec::new();
        for &id in &dom.streamed {
            let Some(name) = dom.element(id).and_then(|element| element.attr("id")) else {
                continue;
            };
            match name.split_once(':') {
                Some(("S", suffix)) => segments.push((suffix.to_owned(), id)),
                Some(_) => {
                    templates.entry(name.to_owned()).or_insert(id);
                }
                None => {}
            }
        }
        let walk_to_end = |dom: &Dom, template: NodeId| {
            let mut depth = 0usize;
            let mut next = dom.node(template).next_sibling;
            while let Some(id) = next {
                match dom.node(id).kind {
                    NodeKind::Comment(Boundary::Start) => depth += 1,
                    NodeKind::Comment(Boundary::End) if depth == 0 => return Some(id),
                    NodeKind::Comment(Boundary::End) => depth -= 1,
                    _ => {}
                }
                next = dom.node(id).next_sibling;
            }
            None
        };
        for (suffix, segment) in segments {
            if let Some(&boundary) = templates.get(&format!("B:{suffix}")) {
                let Some(end) = walk_to_end(dom, boundary) else {
                    continue;
                };
                if dom.is_inside(end, segment) {
                    continue;
                }
                while let Some(fallback) = dom.node(boundary).next_sibling {
                    if fallback == end {
                        break;
                    }
                    dom.detach(fallback);
                }
                dom.move_children_before(segment, end);
                dom.detach(boundary);
            } else if let Some(&placeholder) = templates.get(&format!("P:{suffix}")) {
                if dom.is_inside(placeholder, segment) {
                    continue;
                }
                dom.move_children_before(segment, placeholder);
                dom.detach(placeholder);
            } else {
                continue;
            }
            dom.detach(segment);
        }
    }

    /// The document's tree as text: each node's kind and id, nested.
    fn shape(dom: &Dom) -> String {
        let mut out = String::new();
        dom.walk(NodeId::DOCUMENT, |step| {
            match step {
                Step::Enter(id) => {
                    out.push('(');
                    match &dom.node(id).kind {
                        NodeKind::Element(element) => {
                            out.push_str(&element.local);
                            out.push_str(element.attr("id").unwrap_or_default());
                        }
                        NodeKind::Comment(boundary) => out.push_str(&format!("{boundary:?}")),
                        NodeKind::Text(text) => out.push_str(text),
                        _ => out.push('.'),
                    }
                }
                Step::Leave(_) => out.push(')'),
            }
            true
        });
        out
    }

    /// Random streamed documents, from a fixed seed: boundaries, nested boundaries, ends,
    /// placeholders and segments that hold any of them.
    fn documents() -> impl Iterator<Item = String> {
        let mut state = 0x2545_f491_4f6c_dd1d_u64;
        let mut next = move |below: u64| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state % below
        };
        (0..3_000).map(move |_| {
            let mut html = String::new();
            let mut open_segments = 0;
            for _ in 0..next(40) {
                let n = next(4);
                match next(9) {
                    0 => html.push_str(&format!("<template id=\"B:{n}\"></template>")),
                    1 => html.push_str(&format!("<template id=\"P:{n}\"></template>")),
                    2 => html.push_str("<!--$-->"),
                    3 => html.push_str("<!--/$-->"),
                    4 => {
                        html.push_str(&format!("<div hidden id=\"S:{n}\">"));
                        open_segments += 1;
                    }
                    5 if open_segments > 0 => {
                        html.push_str("</div>");
                        open_segments -= 1;
                    }
                    6 => html.push_str("<p>text</p>"),
                    7 => html.push_str("<!--$?-->"),
                    _ => html.push_str("<div>"),
                }
            }
            html
        })
    }

    #[test]
    fn counting_places_segments_as_walking_does() {
        let mut placed = 0;
        for html in documents() {
            let mut counted = parse(&html, 512).dom;
            let mut walked = parse(&html, 512).dom;
            let before = shape(&counted);
            counted.place_streamed_segments();
            place_by_walking(&mut walked);
            let after = shape(&counted);
            assert_eq!(after, shape(&walked), "{html}");
            placed += usize::from(after != before);
        }
        // Many documents have segments that are placed.
        assert!(placed > 500, "only {placed} documents changed");
    }
}
