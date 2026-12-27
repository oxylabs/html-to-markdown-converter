//! Shadow DOM: a host's shadow root and the slots that take its children.

use std::collections::{HashMap, HashSet};

use crate::dom::{Dom, Element, NodeId, NodeKind};

use super::Builder;

/// A shadow host being written.
pub(super) struct Host {
    id: NodeId,
    /// The slot names that have taken the host's children: each name takes them once, as a
    /// browser assigns each child to the first slot that matches.
    taken: HashSet<String>,
    /// The host's children by the slot name they ask for, in document order: made when the
    /// first slot is met, so each child is looked at once however many slots there are.
    slotted: Option<HashMap<String, Vec<NodeId>>>,
}

impl Host {
    pub(super) fn new(id: NodeId) -> Host {
        Host {
            id,
            taken: HashSet::new(),
            slotted: None,
        }
    }
}

/// The children of `host` by slot name: an element by its `slot` attribute (none: the default
/// slot, named ""), and text that is not only white space by the default slot.
fn slotted(dom: &Dom, host: NodeId) -> HashMap<String, Vec<NodeId>> {
    let mut slotted: HashMap<String, Vec<NodeId>> = HashMap::new();
    for child in dom.ids_of_children(host) {
        let name = match (&dom.node(child).kind, dom.element(child)) {
            (_, Some(element)) => element.attr("slot").unwrap_or_default(),
            (NodeKind::Text(text), None) if !text.trim().is_empty() => "",
            _ => continue,
        };
        slotted.entry(name.to_owned()).or_default().push(child);
    }
    slotted
}

impl Builder {
    /// For a `<slot>` in a shadow root: the host's children it takes, those whose `slot`
    /// attribute names it (for the default slot, those with none), if no slot of that name has
    /// taken them yet. `None` when it takes none and shows its own content.
    pub(super) fn slot(&mut self, dom: &Dom, element: &Element) -> Option<Vec<NodeId>> {
        if element.html_name().is_none_or(|name| &**name != "slot") {
            return None;
        }
        let host = self.hosts.last_mut()?;
        let name = element.attr("name").unwrap_or_default();
        if !host.taken.insert(name.to_owned()) {
            return None;
        }
        let id = host.id;
        let assigned = host
            .slotted
            .get_or_insert_with(|| slotted(dom, id))
            .remove(name)
            .unwrap_or_default();
        (!assigned.is_empty()).then_some(assigned)
    }
}
