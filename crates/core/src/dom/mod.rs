//! The parsed document.
//!
//! html5ever (WHATWG tree construction, so broken HTML is repaired the way browsers repair it)
//! builds the tree into an index-based arena: nodes live in one `Vec` and link to each other by
//! index, so dropping a tree of any depth never recurses. A depth guard between the tokenizer
//! and the tree builder keeps tree construction linear on deeply nested input.

mod fallbacks;
mod guard;
mod sink;
mod streaming;

use std::cell::OnceCell;
use std::collections::{HashMap, HashSet};
use std::num::NonZeroU32;
use std::sync::atomic::AtomicBool;

use html5ever::tendril::StrTendril;
use html5ever::tokenizer::{BufferQueue, Tokenizer, TokenizerOpts};
use html5ever::tree_builder::{TreeBuilder, TreeBuilderOpts};
use html5ever::{Attribute, LocalName, Namespace, QualName, TokenizerResult, ns};

/// A node's place in the arena. Only the arena creates ids, so every id names a node.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct NodeId(NonZeroU32);

impl NodeId {
    /// The document node, always the first one.
    pub(crate) const DOCUMENT: NodeId = NodeId(NonZeroU32::MIN);

    /// The node's place in the arena: from 0 to the tree's [`Dom::len`], for per-node tables.
    pub(crate) fn index(self) -> usize {
        // A u32 always fits in usize on the targets this crate builds for.
        (self.0.get() - 1) as usize
    }
}

/// An element and the data the converter reads from it. It is kept small, because every node
/// of the arena has room for one; what few elements have lives in the `Dom`'s side tables.
pub(crate) struct Element {
    space: Space,
    pub(crate) local: LocalName,
    pub(crate) attrs: Box<[Attribute]>,
}

/// An element's namespace. html5ever makes elements only in these three; one byte instead of an
/// atom keeps nodes small.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Space {
    Html,
    Svg,
    MathMl,
    /// Any other, which html5ever never makes, and the name of a node that is not an element.
    None,
}

static HTML: Namespace = ns!(html);
static SVG: Namespace = ns!(svg);
static MATHML: Namespace = ns!(mathml);
static NONE: Namespace = ns!();

impl Element {
    fn new(name: QualName, attrs: Vec<Attribute>) -> Element {
        let space = match name.ns {
            ns!(html) => Space::Html,
            ns!(svg) => Space::Svg,
            ns!(mathml) => Space::MathMl,
            _ => Space::None,
        };
        // The prefix is left out: nothing reads it.
        Element {
            space,
            local: name.local,
            attrs: attrs.into_boxed_slice(),
        }
    }

    pub(crate) fn ns(&self) -> &'static Namespace {
        match self.space {
            Space::Html => &HTML,
            Space::Svg => &SVG,
            Space::MathMl => &MATHML,
            Space::None => &NONE,
        }
    }

    /// The local name, if the element is in the HTML namespace.
    pub(crate) fn html_name(&self) -> Option<&LocalName> {
        (self.space == Space::Html).then_some(&self.local)
    }

    /// Whether the element is a `<script>` or `<style>`, in HTML, SVG or MathML: its text is
    /// code, never shown.
    pub(crate) fn is_script_or_style(&self) -> bool {
        matches!(&*self.local, "script" | "style")
    }

    /// The value of the attribute `name` (in no namespace), if the element has it.
    pub(crate) fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|attr| attr.name.ns == ns!() && &*attr.name.local == name)
            .map(|attr| &*attr.value)
    }
}

/// A step of [`Dom::walk`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Step {
    Enter(NodeId),
    Leave(NodeId),
}

/// What a node is.
pub(crate) enum NodeKind {
    Document,
    /// Template contents or a shadow root: not a child of any node.
    Fragment,
    Doctype,
    Text(StrTendril),
    Comment(Boundary),
    ProcessingInstruction,
    Element(Element),
}

/// What a comment marks: the start or end of a React streaming boundary (`<!--$-->`,
/// `<!--$?-->`, `<!--$!-->` and `<!--/$-->`), or nothing. Comment text is not kept otherwise.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Boundary {
    None,
    Start,
    End,
}

/// A node and its links.
pub(crate) struct Node {
    pub(crate) parent: Option<NodeId>,
    pub(crate) prev_sibling: Option<NodeId>,
    pub(crate) next_sibling: Option<NodeId>,
    pub(crate) first_child: Option<NodeId>,
    pub(crate) last_child: Option<NodeId>,
    /// Depth below the document when inserted. Moving a subtree does not update its
    /// descendants; only the depth guard reads this, and only approximately.
    depth: u32,
    /// Never shown: set by the visibility rules before conversion.
    pub(crate) hidden: bool,
    /// A `<noscript>` whose content is shown: the page's content when the page shows almost
    /// nothing else. In `llm` mode also a `<button>` that is the title of a panel of the page.
    pub(crate) shown: bool,
    /// Shown as a block by a class rule of the page's style sheets: it stands apart from the text
    /// around it.
    pub(crate) block: bool,
    pub(crate) kind: NodeKind,
}

// Every node of the arena has this size, so it decides most of the memory a page takes.
const _: () = assert!(size_of::<Node>() <= 64);

impl Node {
    fn new(kind: NodeKind) -> Node {
        Node {
            parent: None,
            prev_sibling: None,
            next_sibling: None,
            first_child: None,
            last_child: None,
            depth: 0,
            hidden: false,
            shown: false,
            block: false,
            kind,
        }
    }
}

/// The document tree.
pub(crate) struct Dom {
    nodes: Vec<Node>,
    /// Elements that may take part in React streaming: `<template>`s with an id `B:…` or `P:…`,
    /// and elements with an id `S:…`, in the order they were made.
    streamed: Vec<NodeId>,
    /// For each `<template>`: the separate fragment holding its contents.
    template_contents: HashMap<NodeId, NodeId>,
    /// Declarative shadow roots, by host element.
    shadow_roots: HashMap<NodeId, NodeId>,
    /// MathML `annotation-xml` elements that are HTML integration points.
    mathml_integration_points: HashSet<NodeId>,
    /// The nodes that have an HTML `<pre>` child, found on first use and forgotten whenever
    /// the tree changes.
    pre_parents: OnceCell<HashSet<NodeId>>,
    /// Returned for an id that names no node, which cannot happen; it saves a panic path.
    missing: Node,
    /// The element returned for a node that is not one, which html5ever never asks for.
    no_element: Element,
}

impl Dom {
    fn with_capacity(capacity: usize) -> Dom {
        let mut dom = Dom {
            nodes: Vec::with_capacity(capacity),
            streamed: Vec::new(),
            template_contents: HashMap::new(),
            shadow_roots: HashMap::new(),
            mathml_integration_points: HashSet::new(),
            pre_parents: OnceCell::new(),
            missing: Node::new(NodeKind::Comment(Boundary::None)),
            no_element: Element::new(QualName::new(None, ns!(), LocalName::from("")), Vec::new()),
        };
        dom.push(NodeKind::Document);
        dom
    }

    /// How many nodes the tree has.
    pub(crate) fn len(&self) -> usize {
        self.nodes.len()
    }

    /// The deepest node, by the depth recorded when nodes were inserted.
    #[cfg_attr(
        not(feature = "bench"),
        expect(dead_code, reason = "only the benchmarks measure depth")
    )]
    pub(crate) fn max_depth(&self) -> u32 {
        self.nodes.iter().map(|node| node.depth).max().unwrap_or(0)
    }

    /// The node `id` names.
    pub(crate) fn node(&self, id: NodeId) -> &Node {
        self.nodes.get(id.index()).unwrap_or(&self.missing)
    }

    fn node_mut(&mut self, id: NodeId) -> Option<&mut Node> {
        self.nodes.get_mut(id.index())
    }

    /// Every node id, in the order the nodes were made.
    pub(crate) fn ids(&self) -> impl Iterator<Item = NodeId> {
        (1..=self.nodes.len()).filter_map(|n| {
            let n = u32::try_from(n).ok()?;
            NonZeroU32::new(n).map(NodeId)
        })
    }

    /// Whether the document has an HTML element with this name.
    pub(crate) fn has_element(&self, name: &str) -> bool {
        self.nodes.iter().any(|node| {
            matches!(&node.kind, NodeKind::Element(element)
                if element.html_name().is_some_and(|local| &**local == name))
        })
    }

    /// Whether `id` has an HTML `<pre>` child. The first call finds every such node at once, so
    /// asking about many nodes costs one walk of the tree.
    pub(crate) fn has_pre_child(&self, id: NodeId) -> bool {
        self.pre_parents
            .get_or_init(|| {
                self.nodes
                    .iter()
                    .filter(|node| {
                        matches!(&node.kind, NodeKind::Element(element)
                            if element.html_name().is_some_and(|local| &**local == "pre"))
                    })
                    .filter_map(|node| node.parent)
                    .collect()
            })
            .contains(&id)
    }

    /// The text inside `root`, without that of scripts and styles.
    pub(crate) fn text_without_code(&self, root: NodeId) -> String {
        let mut text = String::new();
        let mut next = self.next_in(root, root, true);
        while let Some(id) = next {
            let mut descend = true;
            match &self.node(id).kind {
                NodeKind::Text(piece) => text.push_str(piece),
                NodeKind::Element(element) if element.is_script_or_style() => descend = false,
                _ => {}
            }
            next = self.next_in(root, id, descend);
        }
        text
    }

    /// The children of `id`, in order.
    pub(crate) fn ids_of_children(&self, id: NodeId) -> impl Iterator<Item = NodeId> + '_ {
        let mut child = self.node(id).first_child;
        std::iter::from_fn(move || {
            let c = child?;
            child = self.node(c).next_sibling;
            Some(c)
        })
    }

    /// The node after `id` in tree order, staying inside the subtree of `root`; with `descend`
    /// false, the children of `id` are skipped. A walk with it needs no stack and visits each
    /// node once.
    pub(crate) fn next_in(&self, root: NodeId, id: NodeId, descend: bool) -> Option<NodeId> {
        if descend && let Some(child) = self.node(id).first_child {
            return Some(child);
        }
        let mut at = id;
        while at != root {
            let node = self.node(at);
            if let Some(next) = node.next_sibling {
                return Some(next);
            }
            at = node.parent?;
        }
        None
    }

    /// Walks the subtree of `root` depth-first without recursion: `visit` gets `Step::Enter` for
    /// each node, and returns whether to go into its children, then `Step::Leave` for it once its
    /// subtree is done. Each node is entered and left once.
    pub(crate) fn walk(&self, root: NodeId, mut visit: impl FnMut(Step) -> bool) {
        let mut id = root;
        loop {
            if visit(Step::Enter(id))
                && let Some(child) = self.node(id).first_child
            {
                id = child;
                continue;
            }
            loop {
                visit(Step::Leave(id));
                if id == root {
                    return;
                }
                let node = self.node(id);
                match (node.next_sibling, node.parent) {
                    (Some(next), _) => {
                        id = next;
                        break;
                    }
                    (None, Some(parent)) => id = parent,
                    (None, None) => return,
                }
            }
        }
    }

    /// Marks a `<noscript>`, or a `<button>` that is a title, as shown, with its content.
    pub(crate) fn show(&mut self, id: NodeId) {
        if let Some(node) = self.node_mut(id) {
            node.shown = true;
        }
    }

    /// Marks an element as shown as a block by the page's style sheets.
    pub(crate) fn show_as_block(&mut self, id: NodeId) {
        if let Some(node) = self.node_mut(id) {
            node.block = true;
        }
    }

    /// Marks `id` as never shown, with its content.
    pub(crate) fn hide(&mut self, id: NodeId) {
        if let Some(node) = self.node_mut(id) {
            node.hidden = true;
        }
    }

    /// Undoes [`Dom::hide`].
    pub(crate) fn unhide(&mut self, id: NodeId) {
        if let Some(node) = self.node_mut(id) {
            node.hidden = false;
        }
    }

    /// The element `id` names, if it is one.
    pub(crate) fn element(&self, id: NodeId) -> Option<&Element> {
        match &self.node(id).kind {
            NodeKind::Element(element) => Some(element),
            _ => None,
        }
    }

    /// The shadow root attached to the element `id`, if any.
    pub(crate) fn shadow_root(&self, id: NodeId) -> Option<NodeId> {
        self.shadow_roots.get(&id).copied()
    }

    fn push(&mut self, kind: NodeKind) -> NodeId {
        self.nodes.push(Node::new(kind));
        // The node limit keeps the count far below 2^32 for any accepted input size.
        let count = u32::try_from(self.nodes.len()).unwrap_or(u32::MAX);
        NodeId(NonZeroU32::new(count).unwrap_or(NonZeroU32::MAX))
    }

    /// Unlinks `id` from its parent and siblings, in constant time.
    fn detach(&mut self, id: NodeId) {
        self.pre_parents.take();
        let node = self.node(id);
        let (parent, prev, next) = (node.parent, node.prev_sibling, node.next_sibling);
        match prev {
            Some(prev) => self.set(prev, |n| n.next_sibling = next),
            None => parent
                .into_iter()
                .for_each(|p| self.set(p, |n| n.first_child = next)),
        }
        match next {
            Some(next) => self.set(next, |n| n.prev_sibling = prev),
            None => parent
                .into_iter()
                .for_each(|p| self.set(p, |n| n.last_child = prev)),
        }
        self.set(id, |n| {
            n.parent = None;
            n.prev_sibling = None;
            n.next_sibling = None;
        });
    }

    fn set(&mut self, id: NodeId, change: impl FnOnce(&mut Node)) {
        if let Some(node) = self.node_mut(id) {
            change(node);
        }
    }

    /// Appends `child`, which has no parent, as the last child of `parent`.
    fn append_child(&mut self, parent: NodeId, child: NodeId) {
        self.pre_parents.take();
        let (last, depth) = {
            let p = self.node(parent);
            (p.last_child, p.depth.saturating_add(1))
        };
        self.set(child, |c| {
            c.parent = Some(parent);
            c.prev_sibling = last;
            c.next_sibling = None;
            c.depth = depth;
        });
        match last {
            Some(last) => self.set(last, |n| n.next_sibling = Some(child)),
            None => self.set(parent, |n| n.first_child = Some(child)),
        }
        self.set(parent, |n| n.last_child = Some(child));
    }

    /// Inserts `child`, which has no parent, just before `sibling`.
    fn insert_before(&mut self, sibling: NodeId, child: NodeId) {
        self.pre_parents.take();
        let (parent, prev, depth) = {
            let s = self.node(sibling);
            (s.parent, s.prev_sibling, s.depth)
        };
        self.set(child, |c| {
            c.parent = parent;
            c.prev_sibling = prev;
            c.next_sibling = Some(sibling);
            c.depth = depth;
        });
        self.set(sibling, |n| n.prev_sibling = Some(child));
        match prev {
            Some(prev) => self.set(prev, |n| n.next_sibling = Some(child)),
            None => parent
                .into_iter()
                .for_each(|p| self.set(p, |n| n.first_child = Some(child))),
        }
    }

    /// Appends text to `parent`, merging it into a last child that is already text.
    fn append_text(&mut self, parent: NodeId, text: StrTendril) {
        if let Some(last) = self.node(parent).last_child
            && let Some(Node {
                kind: NodeKind::Text(existing),
                ..
            }) = self.node_mut(last)
        {
            existing.push_tendril(&text);
            return;
        }
        let id = self.push(NodeKind::Text(text));
        self.append_child(parent, id);
    }

    /// Inserts text before `sibling`, merging it into a previous sibling that is already text.
    fn insert_text_before(&mut self, sibling: NodeId, text: StrTendril) {
        if let Some(prev) = self.node(sibling).prev_sibling
            && let Some(Node {
                kind: NodeKind::Text(existing),
                ..
            }) = self.node_mut(prev)
        {
            existing.push_tendril(&text);
            return;
        }
        let id = self.push(NodeKind::Text(text));
        self.insert_before(sibling, id);
    }
}

/// A parsed document.
pub(crate) struct Parsed {
    pub(crate) dom: Dom,
    /// How many elements the depth guard flattened.
    pub(crate) flattened: u64,
    /// The tree reached the node or the attribute limit, so the rest of the input was left out.
    pub(crate) node_limit_reached: bool,
}

/// The most nodes a tree may have: 21 for every 100 bytes of input, and some more. The real
/// test pages make far fewer, about one node for every 100 bytes and at most 7 for every 100, a
/// third of the limit; some markup makes the tree builder copy open elements for each later tag,
/// so a small input could otherwise make a tree that fills the memory.
fn node_limit(input_bytes: usize) -> usize {
    (input_bytes / 100)
        .saturating_mul(21)
        .saturating_add(50_000)
}

/// The most attribute bytes (names and values) the elements of a tree may have together: four
/// times the input, and 1 MiB more. The real test pages have at most about one byte for each
/// byte of input; copies of formatting elements share their attributes' text but are read one
/// by one, so a small input with long attributes could otherwise take time far beyond its size.
fn attribute_limit(input_bytes: usize) -> usize {
    input_bytes.saturating_mul(4).saturating_add(1 << 20)
}

/// Parses an HTML document with the scripting flag off, so `<noscript>` content becomes
/// elements. Elements nested deeper than `max_depth` are flattened.
#[cfg(any(test, feature = "bench"))]
pub(crate) fn parse(html: &str, max_depth: u32) -> Parsed {
    parse_until(html, max_depth, None)
}

/// How much input the parser reads between checks for a request to stop.
const CHUNK_BYTES: usize = 64 * 1024;

/// Parses as a conversion does, and ends early, with part of the tree, once `stop` is set.
pub(crate) fn parse_until(html: &str, max_depth: u32, stop: Option<&AtomicBool>) -> Parsed {
    parse_in_chunks(html, max_depth, stop, CHUNK_BYTES)
}

/// [`parse_until`], reading the input `chunk` bytes at a time (or a little less, to end on a
/// character). The tokenizer keeps its state between pieces, so the tree is the same for any
/// size.
fn parse_in_chunks(html: &str, max_depth: u32, stop: Option<&AtomicBool>, chunk: usize) -> Parsed {
    // A tendril holds at most 4 GiB. The input limit keeps decoded text below 3 GiB; anything
    // longer is never copied into one.
    let html = if u32::try_from(html.len()).is_ok() {
        html
    } else {
        ""
    };
    let opts = TreeBuilderOpts {
        scripting_enabled: false,
        ..TreeBuilderOpts::default()
    };
    // The arena starts with room for one node per 64 bytes of input and grows past that if
    // needed.
    let sink = sink::Sink::new(html.len() / 64 + 16);
    let guard = guard::Guard::new(
        TreeBuilder::new(sink, opts),
        max_depth,
        (node_limit(html.len()), attribute_limit(html.len())),
        stop,
    );
    // html5ever drops a U+FEFF wherever it starts to read: at the start of the input, again
    // wherever it stopped to report a script's end, and, if left to do it, at the start of
    // each piece. It is dropped here instead, at the first two only.
    let tokenizer = Tokenizer::new(
        guard,
        TokenizerOpts {
            discard_bom: false,
            ..TokenizerOpts::default()
        },
    );
    let input = BufferQueue::default();
    // One copy of the input, as one allocation, which every piece shares: pieces copied one by
    // one would each be a separate allocation, kept by the tree's text until the conversion
    // ends.
    let whole = StrTendril::from(html);
    let total = whole.len32();
    let chunk = u32::try_from(chunk).unwrap_or(u32::MAX).max(1);
    let mut drop_bom = true;
    let mut start = 0;
    while start < total {
        if crate::stop::requested(stop) {
            break;
        }
        let mut end = start.saturating_add(chunk).min(total);
        while usize::try_from(end).is_ok_and(|end| !html.is_char_boundary(end)) {
            end += 1;
        }
        // Always in range: `start < end <= total`.
        let Ok(piece) = whole.try_subtendril(start, end - start) else {
            break;
        };
        start = end;
        input.push_back(piece);
        loop {
            if drop_bom {
                // At the end of a piece, the next one decides.
                let Some(first) = input.peek() else { break };
                if first == '\u{feff}' {
                    input.next();
                }
                drop_bom = false;
            }
            match tokenizer.feed(&input) {
                TokenizerResult::Done => break,
                // A script's end or an encoding declaration: html5ever stops, and reading on
                // starts again.
                TokenizerResult::Script(_) | TokenizerResult::EncodingIndicator(_) => {
                    drop_bom = true;
                }
            }
        }
    }
    if !crate::stop::requested(stop) {
        tokenizer.end();
    }
    let guard = tokenizer.sink;
    let flattened = guard.flattened();
    let node_limit_reached = guard.stopped();
    Parsed {
        dom: guard.into_dom(),
        flattened,
        node_limit_reached,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Everything the parser made: each node with its links, flags and content.
    fn dump(parsed: &Parsed) -> Vec<String> {
        let dom = &parsed.dom;
        let mut lines = vec![format!(
            "flattened {}, node limit {}",
            parsed.flattened, parsed.node_limit_reached
        )];
        for id in dom.ids() {
            let node = dom.node(id);
            let kind = match &node.kind {
                NodeKind::Element(element) => {
                    let attrs: Vec<String> = element
                        .attrs
                        .iter()
                        .map(|attr| format!("{}={:?}", attr.name.local, &*attr.value))
                        .collect();
                    format!("<{} {} {attrs:?}>", &**element.ns(), element.local)
                }
                NodeKind::Text(text) => format!("{:?}", &**text),
                NodeKind::Comment(boundary) => format!("comment {boundary:?}"),
                NodeKind::Document => "document".to_owned(),
                NodeKind::Fragment => "fragment".to_owned(),
                NodeKind::Doctype => "doctype".to_owned(),
                NodeKind::ProcessingInstruction => "pi".to_owned(),
            };
            lines.push(format!(
                "{id:?} {:?} {:?} {:?} {:?} {:?} {} {} {} {:?} {kind}",
                node.parent,
                node.prev_sibling,
                node.next_sibling,
                node.first_child,
                node.last_child,
                node.hidden,
                node.shown,
                node.block,
                dom.shadow_root(id),
            ));
        }
        lines
    }

    #[test]
    fn the_tree_is_the_same_whatever_the_size_of_the_pieces_read() {
        let fixtures =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/cases");
        let mut inputs: Vec<String> = [
            "a &amp; b &notin; c &notit; d &#x1F600; e &#128512; f &am",
            "<p>line\r\nnext\r\rthird\r</p>\r",
            "<p title=\"x &amp y\">caf\u{e9} \u{1F600} \u{4e2d}\u{6587}</p>",
            "<script>if (a < b && c) { x = '</scr' + 'ipt>'; }</script><p>after</p>",
            "<!-- a -- comment --><!DOCTYPE html><title>T &amp; U</title><textarea>&lt;x&gt;</textarea>",
            "<table><tr><td>1<td>2</table><svg><title>s</title><path d=1 /></svg><math><mi>x</mi></math>",
            "<div><template><b>t</b></template><noscript><iframe src=/f></noscript><p>x",
            "\u{feff}\u{feff}<p>\u{feff}a</p><script>x</script>\u{feff}<p>\u{feff}b<script>y</script></p>\u{feff}",
            "<script>x</script>",
            "<!--$?--><template id=\"B:0\"></template><div>fallback</div><!--/$--><div hidden id=\"S:0\">real</div>",
        ]
        .map(str::to_owned)
        .to_vec();
        let mut cases: Vec<_> = walk(&fixtures)
            .into_iter()
            .filter(|path| path.file_name().is_some_and(|name| name == "input.html"))
            .collect();
        cases.sort();
        assert!(cases.len() > 400, "{} fixtures", cases.len());
        for path in cases {
            let bytes = std::fs::read(&path).unwrap();
            inputs.push(String::from_utf8_lossy(&bytes).into_owned());
        }
        for html in &inputs {
            let whole = dump(&parse_in_chunks(html, 512, None, usize::MAX));
            for chunk in [1, 2, 3, 5, 7, 64, 4096] {
                let pieces = dump(&parse_in_chunks(html, 512, None, chunk));
                assert_eq!(pieces, whole, "chunk {chunk}: {html:.200}");
            }
        }
    }

    fn walk(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
        let mut found = Vec::new();
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                found.extend(walk(&path));
            } else {
                found.push(path);
            }
        }
        found
    }
}
