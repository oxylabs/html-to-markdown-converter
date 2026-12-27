//! Per-node facts for `llm` mode, computed in one walk: the visible text under each node, how
//! much of it is link text, its commas, and whether a form control is under it.

use crate::detect::{collapsed_chars, is_raw};
use crate::dom::{Dom, NodeId, NodeKind, Step};

use super::{is_checkbox, is_control};

/// The counts under one node.
#[derive(Clone, Copy, Default)]
pub(super) struct Counts {
    /// Visible characters, whitespace runs counted once.
    pub(super) text: u32,
    /// Of those, characters inside links.
    pub(super) link: u32,
    /// Of the link characters, those inside links to a place on the same page (`#…`).
    pub(super) hash_link: u32,
    /// Commas, in the forms several scripts use.
    pub(super) commas: u32,
    /// Form controls (the node itself included).
    pub(super) controls: u32,
    /// Links (`<a href>`, the node itself included).
    pub(super) links: u32,
    /// Checkboxes (the node itself included).
    pub(super) checkboxes: u32,
    /// List items holding a checkbox (the node itself included).
    pub(super) checked_items: u32,
}

impl Counts {
    fn minus(self, before: Counts) -> Counts {
        Counts {
            text: self.text.saturating_sub(before.text),
            link: self.link.saturating_sub(before.link),
            hash_link: self.hash_link.saturating_sub(before.hash_link),
            commas: self.commas.saturating_sub(before.commas),
            controls: self.controls.saturating_sub(before.controls),
            links: self.links.saturating_sub(before.links),
            checkboxes: self.checkboxes.saturating_sub(before.checkboxes),
            checked_items: self.checked_items.saturating_sub(before.checked_items),
        }
    }

    /// Link characters over text characters, with links to the same page counting 0.3 of
    /// their length: a value from 0 to 1.
    pub(super) fn link_density(self) -> f64 {
        if self.text == 0 {
            return 0.0;
        }
        let weighted = f64::from(self.link) - 0.7 * f64::from(self.hash_link);
        (weighted / f64::from(self.text)).clamp(0.0, 1.0)
    }
}

pub(super) struct Facts {
    counts: Vec<Counts>,
}

/// The comma forms of several scripts: Latin, Arabic, small and vertical forms, and CJK.
fn is_comma(c: char) -> bool {
    matches!(c, ',' | '،' | '﹐' | '︐' | '︑' | '⹁' | '⸴' | '⸲' | '，')
}

impl Facts {
    /// Counts every node's visible text, link text, links, commas and form controls, in one
    /// walk.
    pub(super) fn new(dom: &Dom) -> Facts {
        let mut facts = Facts {
            counts: vec![Counts::default(); dom.len()],
        };
        // Running totals, their values when each open node was entered, and the open links
        // (with whether each points to the same page).
        let mut total = Counts::default();
        let mut entered: Vec<Counts> = Vec::new();
        let mut links: Vec<bool> = Vec::new();
        dom.walk(NodeId::DOCUMENT, |step| match step {
            Step::Enter(id) => {
                entered.push(total);
                let node = dom.node(id);
                if node.hidden {
                    return false;
                }
                match &node.kind {
                    NodeKind::Text(text) => {
                        let chars =
                            u32::try_from(collapsed_chars(text.as_bytes())).unwrap_or(u32::MAX);
                        total.text = total.text.saturating_add(chars);
                        if let Some(&hash) = links.last() {
                            total.link = total.link.saturating_add(chars);
                            if hash {
                                total.hash_link = total.hash_link.saturating_add(chars);
                            }
                        }
                        if text.contains(is_comma) {
                            let commas = text.chars().filter(|&c| is_comma(c)).count();
                            total.commas = total
                                .commas
                                .saturating_add(u32::try_from(commas).unwrap_or(u32::MAX));
                        }
                        false
                    }
                    NodeKind::Element(element) => {
                        let name = element.html_name();
                        if name.is_some_and(is_control) {
                            total.controls = total.controls.saturating_add(1);
                            if is_checkbox(element) {
                                total.checkboxes = total.checkboxes.saturating_add(1);
                            }
                        }
                        if name.is_some_and(|name| &**name == "a")
                            && let Some(href) = element.attr("href")
                        {
                            links.push(href.trim_start().starts_with('#'));
                            total.links = total.links.saturating_add(1);
                        }
                        let shown_noscript =
                            node.shown && name.is_some_and(|name| &**name == "noscript");
                        !name.is_some_and(is_raw) || shown_noscript
                    }
                    _ => true,
                }
            }
            Step::Leave(id) => {
                let before = entered.pop().unwrap_or_default();
                let node = dom.node(id);
                let list_item = dom
                    .element(id)
                    .and_then(|element| element.html_name())
                    .is_some_and(|name| &**name == "li");
                if list_item && !node.hidden && total.checkboxes > before.checkboxes {
                    total.checked_items = total.checked_items.saturating_add(1);
                }
                if let Some(slot) = facts.counts.get_mut(id.index()) {
                    *slot = total.minus(before);
                }
                if !node.hidden
                    && let Some(element) = dom.element(id)
                    && element.html_name().is_some_and(|name| &**name == "a")
                    && element.attr("href").is_some()
                {
                    links.pop();
                }
                false
            }
        });
        facts
    }

    /// The counts under `id`.
    pub(super) fn get(&self, id: NodeId) -> Counts {
        self.counts.get(id.index()).copied().unwrap_or_default()
    }

    /// The visible characters under `id`.
    pub(super) fn text(&self, id: NodeId) -> u32 {
        self.get(id).text
    }

    /// Whether the controls under `id` are a checklist: two or more checkboxes, each in a list
    /// item of its own, and no other control.
    pub(super) fn is_checklist(&self, id: NodeId) -> bool {
        let counts = self.get(id);
        counts.checkboxes >= 2
            && counts.controls == counts.checkboxes
            && counts.checked_items >= counts.checkboxes
    }

    /// Whether a form control is under `id`.
    pub(super) fn has_control(&self, id: NodeId) -> bool {
        self.get(id).controls > 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_to_the_same_page_weigh_less_in_the_link_density() {
        let counts = |link, hash_link| Counts {
            text: 100,
            link,
            hash_link,
            ..Counts::default()
        };
        assert!((counts(50, 0).link_density() - 0.5).abs() < 1e-9);
        assert!((counts(50, 50).link_density() - 0.15).abs() < 1e-9);
        assert!((Counts::default().link_density()).abs() < 1e-9);
    }
}
