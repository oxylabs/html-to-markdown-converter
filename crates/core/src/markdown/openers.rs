//! Which content a control of the page opens: an answer, a tab.
//!
//! An `aria-controls` names what a control opens, but the ARIA patterns for disclosures and
//! accordions leave it out as often as not. What they always have is a control that says whether
//! its panel is open (`aria-expanded`), or a `<summary>`, right before the panel. A tab panel says
//! what it is by its role.

use std::collections::HashSet;

use crate::dom::{Dom, Element, NodeId};

/// How many wrappers that hold nothing else a control or its panel may be in: a heading around
/// the control, a box that slides open around the panel.
const WRAPPER_LEVELS: usize = 3;

/// The controls of a page and what they open.
pub(crate) struct Openers<'dom> {
    dom: &'dom Dom,
    /// The names in every `aria-controls`.
    controlled: HashSet<&'dom str>,
    /// The `id` of every element, read when first needed.
    ids: Option<HashSet<&'dom str>>,
}

impl<'dom> Openers<'dom> {
    pub(crate) fn new(dom: &'dom Dom) -> Openers<'dom> {
        let controlled = dom
            .ids()
            .filter_map(|id| dom.element(id)?.attr("aria-controls"))
            .flat_map(str::split_ascii_whitespace)
            .collect();
        Openers {
            dom,
            controlled,
            ids: None,
        }
    }

    /// Whether an `aria-controls` names the element.
    pub(crate) fn named(&self, element: &Element) -> bool {
        element
            .attr("id")
            .is_some_and(|name| self.controlled.contains(name))
    }

    /// Whether the page has another sign that a reader can open the element: it is a tab panel, or
    /// its control is right before it.
    pub(crate) fn opens(&mut self, id: NodeId) -> bool {
        self.dom
            .element(id)
            .is_some_and(|element| has_role(element, "tabpanel"))
            || self.control(id).is_some()
    }

    /// The control right before an element that opens it.
    pub(crate) fn control(&mut self, id: NodeId) -> Option<NodeId> {
        // Each step looks back past scripts and styles, so none may start at one: a long row of
        // them would be read again and again.
        if self.dom.element(id)?.is_script_or_style() {
            return None;
        }
        let mut at = id;
        for _ in 0..=WRAPPER_LEVELS {
            if let Some(before) = beside(self.dom, at, Side::Before) {
                return self.control_in(before);
            }
            if beside(self.dom, at, Side::After).is_some() {
                return None;
            }
            at = self.dom.node(at).parent?;
        }
        None
    }

    /// The control that an element is, or alone holds, if it names nothing else that it opens.
    fn control_in(&mut self, id: NodeId) -> Option<NodeId> {
        let mut at = id;
        for _ in 0..=WRAPPER_LEVELS {
            if let Some(element) = self.dom.element(at)
                && is_control(element)
            {
                return (!self.names_another(element)).then_some(at);
            }
            let mut children = self
                .dom
                .ids_of_children(at)
                .filter(|&child| self.dom.element(child).is_some());
            match (children.next(), children.next()) {
                (Some(only), None) => at = only,
                _ => return None,
            }
        }
        None
    }

    /// Whether a control's `aria-controls` names an element that the page has.
    fn names_another(&mut self, control: &Element) -> bool {
        let dom = self.dom;
        control.attr("aria-controls").is_some_and(|names| {
            let ids = self.ids.get_or_insert_with(|| {
                dom.ids()
                    .filter_map(|id| dom.element(id)?.attr("id"))
                    .collect()
            });
            names
                .split_ascii_whitespace()
                .any(|name| ids.contains(name))
        })
    }
}

/// Whether an element is a `<summary>`, or a control that says whether what it opens is open and
/// that this is no popup (a menu, a list of choices, a dialog).
fn is_control(element: &Element) -> bool {
    let named = |name: &str| element.html_name().is_some_and(|own| &**own == name);
    let popup = element
        .attr("aria-haspopup")
        .is_some_and(|kind| !matches!(kind.trim(), "" | "false"));
    named("summary")
        || (element.attr("aria-expanded").is_some()
            && !popup
            && (named("button") || has_role(element, "button") || has_role(element, "tab")))
}

fn has_role(element: &Element, role: &str) -> bool {
    element
        .attr("role")
        .and_then(|value| value.split_ascii_whitespace().next())
        .is_some_and(|value| value.eq_ignore_ascii_case(role))
}

#[derive(Clone, Copy)]
enum Side {
    Before,
    After,
}

/// The element next to a node, past scripts and styles.
fn beside(dom: &Dom, id: NodeId, side: Side) -> Option<NodeId> {
    let step = |id: NodeId| match side {
        Side::Before => dom.node(id).prev_sibling,
        Side::After => dom.node(id).next_sibling,
    };
    let mut at = step(id);
    while let Some(sibling) = at {
        if dom
            .element(sibling)
            .is_some_and(|element| !element.is_script_or_style())
        {
            return Some(sibling);
        }
        at = step(sibling);
    }
    None
}
