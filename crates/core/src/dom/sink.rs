//! html5ever's `TreeSink` for the arena.

use std::borrow::Cow;
use std::cell::{Cell, Ref, RefCell};
use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::fmt;

use html5ever::tendril::StrTendril;
use html5ever::tree_builder::{ElemName, ElementFlags, NodeOrText, QuirksMode, TreeSink};
use html5ever::{Attribute, LocalName, Namespace, QualName, ns};

use super::{Boundary, Dom, Element, NodeId, NodeKind};

/// Builds the arena. html5ever calls it through `&self`, so the arena sits in a `RefCell`;
/// html5ever never holds the element-name borrow across another call.
pub(super) struct Sink {
    dom: RefCell<Dom>,
    /// Elements linked into the tree so far, and the depth of the last one and whether it is
    /// an HTML element: the depth guard's view of where html5ever inserts.
    inserted: Cell<u64>,
    last_depth: Cell<u32>,
    last_is_html: Cell<bool>,
    /// The bytes of the attribute names and values of every element made so far, copies of
    /// formatting elements included.
    attribute_bytes: Cell<usize>,
    /// Attributes added to elements after they were made (`<html>` and `<body>` take those of
    /// later tags of their name that they lack): kept here, with the names each element already
    /// has, and put into the elements when parsing ends. Nothing reads those elements'
    /// attributes before then, and each addition costs only its own attributes.
    added: RefCell<HashMap<NodeId, Added>>,
}

/// The attributes added to one element, and the names it has with them.
struct Added {
    names: HashSet<QualName>,
    attrs: Vec<Attribute>,
}

impl Sink {
    pub(super) fn new(capacity: usize) -> Sink {
        Sink {
            dom: RefCell::new(Dom::with_capacity(capacity)),
            inserted: Cell::new(0),
            last_depth: Cell::new(0),
            last_is_html: Cell::new(false),
            attribute_bytes: Cell::new(0),
            added: RefCell::new(HashMap::new()),
        }
    }

    /// The bytes of the attributes of every element made so far.
    pub(super) fn attribute_bytes(&self) -> usize {
        self.attribute_bytes.get()
    }

    pub(super) fn inserted(&self) -> u64 {
        self.inserted.get()
    }

    /// How many nodes the tree has.
    pub(super) fn nodes(&self) -> usize {
        self.dom.borrow().len()
    }

    pub(super) fn last_depth(&self) -> u32 {
        self.last_depth.get()
    }

    /// Whether the last element linked into the tree is an HTML element, not SVG or MathML.
    pub(super) fn last_is_html(&self) -> bool {
        self.last_is_html.get()
    }

    fn note_insert(&self, dom: &Dom, id: NodeId) {
        let node = dom.node(id);
        if let NodeKind::Element(element) = &node.kind {
            self.inserted.set(self.inserted.get().saturating_add(1));
            self.last_depth.set(node.depth);
            self.last_is_html.set(element.html_name().is_some());
        }
    }
}

/// An element's name, as html5ever reads it.
pub(super) struct Name<'a>(Ref<'a, Element>);

impl fmt::Debug for Name<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Name").field(&self.0.local).finish()
    }
}

impl ElemName for Name<'_> {
    fn ns(&self) -> &Namespace {
        self.0.ns()
    }

    fn local_name(&self) -> &LocalName {
        &self.0.local
    }
}

impl TreeSink for Sink {
    type Handle = NodeId;
    type Output = Dom;
    type ElemName<'a> = Name<'a>;

    fn finish(self) -> Dom {
        let mut dom = self.dom.into_inner();
        // Each element's attributes, then those added to it, in the order they came.
        for (id, added) in self.added.into_inner() {
            if let Some(super::Node {
                kind: NodeKind::Element(element),
                ..
            }) = dom.node_mut(id)
                && !added.attrs.is_empty()
            {
                let mut all = std::mem::take(&mut element.attrs).into_vec();
                all.extend(added.attrs);
                element.attrs = all.into_boxed_slice();
            }
        }
        dom
    }

    // Broken HTML is normal input, not an error.
    fn parse_error(&self, _msg: Cow<'static, str>) {}

    fn get_document(&self) -> NodeId {
        NodeId::DOCUMENT
    }

    fn elem_name<'a>(&'a self, target: &'a NodeId) -> Name<'a> {
        Name(Ref::map(self.dom.borrow(), |dom| {
            dom.element(*target).unwrap_or(&dom.no_element)
        }))
    }

    fn create_element(&self, name: QualName, attrs: Vec<Attribute>, flags: ElementFlags) -> NodeId {
        let mut dom = self.dom.borrow_mut();
        let template_contents = flags.template.then(|| dom.push(NodeKind::Fragment));
        let streamed = attrs
            .iter()
            .find(|attr| attr.name.ns == ns!() && &*attr.name.local == "id")
            .is_some_and(|id| {
                id.value.starts_with("S:")
                    || (flags.template
                        && (id.value.starts_with("B:") || id.value.starts_with("P:")))
            });
        let bytes = attrs
            .iter()
            .map(|attr| attr.name.local.len().saturating_add(attr.value.len()))
            .fold(self.attribute_bytes.get(), usize::saturating_add);
        self.attribute_bytes.set(bytes);
        let id = dom.push(NodeKind::Element(Element::new(name, attrs)));
        if let Some(contents) = template_contents {
            dom.template_contents.insert(id, contents);
        }
        if flags.mathml_annotation_xml_integration_point {
            dom.mathml_integration_points.insert(id);
        }
        if streamed {
            dom.streamed.push(id);
        }
        id
    }

    fn create_comment(&self, text: StrTendril) -> NodeId {
        let boundary = match &*text {
            "$" | "$?" | "$!" => Boundary::Start,
            "/$" => Boundary::End,
            _ => Boundary::None,
        };
        self.dom.borrow_mut().push(NodeKind::Comment(boundary))
    }

    fn create_pi(&self, _target: StrTendril, _data: StrTendril) -> NodeId {
        self.dom.borrow_mut().push(NodeKind::ProcessingInstruction)
    }

    fn append(&self, parent: &NodeId, child: NodeOrText<NodeId>) {
        let mut dom = self.dom.borrow_mut();
        match child {
            NodeOrText::AppendNode(node) => {
                dom.append_child(*parent, node);
                self.note_insert(&dom, node);
            }
            NodeOrText::AppendText(text) => dom.append_text(*parent, text),
        }
    }

    fn append_based_on_parent_node(
        &self,
        element: &NodeId,
        prev_element: &NodeId,
        child: NodeOrText<NodeId>,
    ) {
        let has_parent = self.dom.borrow().node(*element).parent.is_some();
        if has_parent {
            self.append_before_sibling(element, child);
        } else {
            self.append(prev_element, child);
        }
    }

    fn append_doctype_to_document(
        &self,
        _name: StrTendril,
        _public_id: StrTendril,
        _system_id: StrTendril,
    ) {
        let mut dom = self.dom.borrow_mut();
        let doctype = dom.push(NodeKind::Doctype);
        dom.append_child(NodeId::DOCUMENT, doctype);
    }

    fn get_template_contents(&self, target: &NodeId) -> NodeId {
        self.dom
            .borrow()
            .template_contents
            .get(target)
            .copied()
            .unwrap_or(*target)
    }

    fn same_node(&self, x: &NodeId, y: &NodeId) -> bool {
        x == y
    }

    fn set_quirks_mode(&self, _mode: QuirksMode) {}

    fn append_before_sibling(&self, sibling: &NodeId, new_node: NodeOrText<NodeId>) {
        let mut dom = self.dom.borrow_mut();
        match new_node {
            NodeOrText::AppendNode(node) => {
                dom.detach(node);
                dom.insert_before(*sibling, node);
                self.note_insert(&dom, node);
            }
            NodeOrText::AppendText(text) => dom.insert_text_before(*sibling, text),
        }
    }

    fn add_attrs_if_missing(&self, target: &NodeId, attrs: Vec<Attribute>) {
        let mut added = self.added.borrow_mut();
        let added = match added.entry(*target) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => {
                let dom = self.dom.borrow();
                let Some(element) = dom.element(*target) else {
                    return;
                };
                entry.insert(Added {
                    names: element.attrs.iter().map(|attr| attr.name.clone()).collect(),
                    attrs: Vec::new(),
                })
            }
        };
        for attr in attrs {
            if added.names.insert(attr.name.clone()) {
                added.attrs.push(attr);
            }
        }
    }

    fn remove_from_parent(&self, target: &NodeId) {
        self.dom.borrow_mut().detach(*target);
    }

    fn reparent_children(&self, node: &NodeId, new_parent: &NodeId) {
        let mut dom = self.dom.borrow_mut();
        while let Some(child) = dom.node(*node).first_child {
            dom.detach(child);
            dom.append_child(*new_parent, child);
        }
    }

    fn is_mathml_annotation_xml_integration_point(&self, handle: &NodeId) -> bool {
        self.dom.borrow().mathml_integration_points.contains(handle)
    }

    /// Declarative shadow DOM: the template's contents become the host's shadow root.
    fn attach_declarative_shadow(
        &self,
        location: &NodeId,
        template: &NodeId,
        _attrs: &[Attribute],
    ) -> bool {
        let mut dom = self.dom.borrow_mut();
        let Some(&contents) = dom.template_contents.get(template) else {
            return false;
        };
        if dom.element(*location).is_none() || dom.shadow_roots.contains_key(location) {
            return false;
        }
        dom.shadow_roots.insert(*location, contents);
        true
    }
}

#[cfg(test)]
mod tests {
    use crate::dom::{NodeId, parse};

    /// The attributes of the first element named `name`, in order.
    fn attributes(html: &str, name: &str) -> Vec<(String, String)> {
        let parsed = parse(html, 512);
        let dom = &parsed.dom;
        let id = dom
            .ids()
            .find(|&id| dom.element(id).is_some_and(|e| &*e.local == name))
            .unwrap_or(NodeId::DOCUMENT);
        dom.element(id)
            .map(|element| {
                element
                    .attrs
                    .iter()
                    .map(|attr| (attr.name.local.to_string(), attr.value.to_string()))
                    .collect()
            })
            .unwrap_or_default()
    }

    fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter()
            .map(|&(name, value)| (name.to_owned(), value.to_owned()))
            .collect()
    }

    #[test]
    fn later_html_and_body_tags_add_only_the_attributes_still_missing() {
        let html = "<html lang=en><body a=1><p>x</p><body a=2 b=3 b=4><html lang=de dir=rtl>\
                    <body d=5 b=6 e=7 d=8><p>y</p>";
        assert_eq!(
            attributes(html, "body"),
            pairs(&[("a", "1"), ("b", "3"), ("d", "5"), ("e", "7")])
        );
        assert_eq!(
            attributes(html, "html"),
            pairs(&[("lang", "en"), ("dir", "rtl")])
        );
    }

    #[test]
    fn a_body_made_by_the_parser_takes_the_attributes_of_a_later_tag() {
        let html = "<p>x</p><body class=late id=b><body class=later>";
        assert_eq!(
            attributes(html, "body"),
            pairs(&[("class", "late"), ("id", "b")])
        );
    }
}
