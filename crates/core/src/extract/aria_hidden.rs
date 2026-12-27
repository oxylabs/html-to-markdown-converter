//! `aria-hidden` content in `llm` mode: dropped, as icons, closed menus and copies are, unless it
//! is content the page shows by other means (a slide out of view, the visual copy of a label).

use std::collections::{HashMap, HashSet};

use html5ever::LocalName;

use crate::dom::{Dom, Element, NodeId, NodeKind, Step};

use crate::markdown::Openers;

use super::facts::Facts;
use super::tokens::{self, Tokens};
use super::{patterns, screen_reader_only};

/// How far above an `aria-hidden` element the slide it fills may be: wrappers it alone fills.
const SLIDE_LEVELS: usize = 3;
/// How much of a slide's text tells a copy from another slide.
const SLIDE_TEXT_BYTES: usize = 512;

/// The share of the page's visible text at or above which an `aria-hidden` element stays: a
/// visual copy whose accessible twin is built by script holds the page's text, and icons do
/// not.
const ARIA_HIDDEN_KEEP_PERCENT: u64 = 30;

/// The link density from which what a control opens is a menu.
const MENU_DENSITY: f64 = 0.5;

/// The longest title of a panel: a question or two.
const TITLE_MAX_CHARS: usize = 200;
/// How many panels with one title show that it names none of them.
const TITLE_REPEATS: usize = 3;

/// Those of `marked`, `aria-hidden` elements and open dialogs, that go, and those that are panels
/// of the page: content the reader can turn to. `controlled` are the ones a reader can open.
pub(super) fn removed(
    dom: &Dom,
    facts: &Facts,
    marked: &[NodeId],
    controlled: &HashSet<NodeId>,
) -> (Vec<NodeId>, Vec<NodeId>) {
    let total = u64::from(facts.text(NodeId::DOCUMENT));
    let slides = slides(dom, facts, marked);
    let slide = |id: NodeId| slides.get(&id).copied();
    marked
        .iter()
        .copied()
        .filter(|&id| {
            let dialog = dom
                .element(id)
                .and_then(Element::html_name)
                .is_some_and(|name| &**name == "dialog");
            slide(id) != Some(Slide::Alike)
                && !copies_parent_label(dom, id)
                && !copies_screen_reader_sibling(dom, id)
                && (dialog || u64::from(facts.text(id)) * 100 < total * ARIA_HIDDEN_KEEP_PERCENT)
        })
        .partition(|&id| {
            slide(id).is_none() && !(controlled.contains(&id) && is_panel(dom, facts, id))
        })
}

/// Shows the panels that are inside the content: a panel in a panel is, one in anything else
/// that is hidden is not. Returns the outermost of them, and the panels that stay hidden.
pub(super) fn show_inside(
    dom: &mut Dom,
    roots: &[NodeId],
    panels: Vec<NodeId>,
) -> (Vec<NodeId>, Vec<NodeId>) {
    if panels.is_empty() {
        return (Vec::new(), Vec::new());
    }
    let all: HashSet<NodeId> = panels.iter().copied().collect();
    let mut inside = HashSet::new();
    let mut outermost = Vec::new();
    let mut open = None;
    for &root in roots {
        dom.walk(root, |step| match step {
            Step::Enter(id) => {
                let panel = all.contains(&id);
                if panel {
                    inside.insert(id);
                    if open.is_none() {
                        open = Some(id);
                        outermost.push(id);
                    }
                }
                panel || !dom.node(id).hidden
            }
            Step::Leave(id) => {
                open = open.filter(|&panel| panel != id);
                false
            }
        });
    }
    for &id in &inside {
        dom.unhide(id);
    }
    let outside = panels.into_iter().filter(|id| !inside.contains(id));
    (outermost, outside.collect())
}

/// The buttons in the content that are titles of its panels, as a `<summary>` is of its
/// `<details>`: the question above an answer, the name of a tab. By the ARIA patterns for
/// accordions and tabs, such a button says whether its panel is open, or is a `tab`, and its
/// `aria-controls` names the panel, which comes after it (a "show more" button comes after the
/// text it opens). Where controls name no panel, as `controls` do not, the panel is what is right
/// after a control of their kind. Each panel has one title, with a text of its own: a long one is
/// a text to open, and one that [`TITLE_REPEATS`] panels share ("Download") names none of them.
pub(super) fn titles(
    dom: &Dom,
    facts: &Facts,
    roots: &[NodeId],
    controls: &[NodeId],
) -> Vec<NodeId> {
    let class = |id: NodeId| dom.element(id).and_then(|element| element.attr("class"));
    let kinds: HashSet<Option<&str>> = controls.iter().map(|&id| class(id)).collect();
    let mut openers = (!controls.is_empty()).then(|| Openers::new(dom));
    let mut taken = HashSet::new();
    let mut waiting: HashMap<&str, NodeId> = HashMap::new();
    let mut titles: HashMap<String, Vec<NodeId>> = HashMap::new();
    for &root in roots {
        dom.walk(root, |step| {
            let Step::Enter(id) = step else {
                return false;
            };
            if dom.node(id).hidden {
                return false;
            }
            let Some(element) = dom.element(id) else {
                return true;
            };
            let named = if waiting.is_empty() {
                None
            } else {
                element.attr("id").and_then(|name| waiting.remove(name))
            };
            let before = |openers: &mut Openers<'_>| {
                openers.control(id).filter(|&control| {
                    dom.element(control).is_some_and(opens_panel)
                        && kinds.contains(&class(control))
                        && taken.insert(control)
                })
            };
            // An element without text, a style sheet say, is not what the control opens.
            if facts.text(id) > 0
                && let Some(button) = named.or_else(|| openers.as_mut().and_then(before))
                && is_panel(dom, facts, id)
            {
                let text = subtree_text(dom, button, TITLE_MAX_CHARS * 4, Source::Skipped);
                let title = normalized(&text);
                if !title.is_empty() && title.chars().count() <= TITLE_MAX_CHARS {
                    titles.entry(title).or_default().push(button);
                }
            }
            if opens_panel(element)
                && let Some(name) = element.attr("aria-controls")
            {
                waiting.entry(name.trim()).or_insert(id);
            }
            true
        });
    }
    titles
        .into_values()
        .filter(|buttons| buttons.len() < TITLE_REPEATS)
        .flatten()
        .collect()
}

/// Whether an element is a button of the ARIA pattern for accordions or tabs.
fn opens_panel(element: &Element) -> bool {
    element.html_name().is_some_and(|name| &**name == "button")
        && (element.attr("aria-expanded").is_some()
            || super::role(element).is_some_and(|role| role == "tab"))
}

/// Whether an element that a control opens is a panel of the page (an answer, a tab), not a
/// menu or an overlay.
pub(super) fn is_panel(dom: &Dom, facts: &Facts, id: NodeId) -> bool {
    dom.element(id)
        .is_some_and(|element| !is_overlay(element) && facts.get(id).link_density() < MENU_DENSITY)
}

/// Whether an element is named as something that opens over the page.
fn is_overlay(element: &Element) -> bool {
    tokens::of_element(element)
        .iter()
        .any(|token| tokens::is_one_of(token, &patterns::OVERLAY_TOKENS))
}

/// The slides among the `aria-hidden` elements: members of a set of like siblings that the page
/// shows one or a few of at a time (a carousel, tabs). The slide is the element, or a wrapper it
/// alone fills, up to [`SLIDE_LEVELS`] up. A copy of another slide (a looping carousel has
/// clones) is not among them.
fn slides(dom: &Dom, facts: &Facts, marked: &[NodeId]) -> HashMap<NodeId, Slide> {
    let hidden: HashSet<NodeId> = marked.iter().copied().collect();
    let mut sets = Sets::default();
    let mut slides = HashMap::new();
    for &id in marked {
        let mut at = id;
        for _ in 0..SLIDE_LEVELS {
            let Some(parent) = dom.node(at).parent else {
                break;
            };
            // Climb only out of a wrapper the element alone fills.
            if sets.has_siblings(dom, &hidden, parent) {
                if let Some(slide) = sets.slide(dom, facts, &hidden, parent, at) {
                    slides.insert(id, slide);
                }
                break;
            }
            at = parent;
        }
    }
    slides
}

/// How a slide is known.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Slide {
    /// One with the same name and class is shown: nothing but `aria-hidden` sets it apart, so it
    /// is content like the one shown.
    Alike,
    /// By its set: a panel of the page.
    Panel,
}

/// What makes siblings a set.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Like<'dom> {
    /// The same name and class.
    Class(&'dom LocalName, &'dom str),
    /// The same name and first word of the class, one of them marked as the active one
    /// (`slide` beside `slide is-active`).
    Base(&'dom LocalName, &'dom str),
    /// The same `aria-roledescription` ("slide", in the page's language).
    Described(&'dom str),
}

/// A set of like siblings: their parent, and what makes them one.
type Key<'dom> = (NodeId, Like<'dom>);

#[derive(Default)]
struct Set {
    members: usize,
    /// One that is shown is marked as the active one.
    active: bool,
}

/// The sets of like siblings. Each parent's children are counted once, and their texts, which
/// cost more, are read once, for a parent with a set that may have slides.
#[derive(Default)]
struct Sets<'dom> {
    /// The parents counted, and whether each has more than one element in it.
    counted: HashMap<NodeId, bool>,
    /// The parents whose children's texts are read.
    read: HashSet<NodeId>,
    sets: HashMap<Key<'dom>, Set>,
    /// The texts of those of each set that are shown.
    shown: HashMap<Key<'dom>, HashSet<SlideText>>,
    /// The texts of the hidden ones of each set found to be slides.
    slides: HashMap<Key<'dom>, HashSet<SlideText>>,
}

impl<'dom> Sets<'dom> {
    /// Whether a child of `parent` that is, or alone holds, an `aria-hidden` element is a slide.
    fn slide(
        &mut self,
        dom: &'dom Dom,
        facts: &Facts,
        hidden: &HashSet<NodeId>,
        parent: NodeId,
        id: NodeId,
    ) -> Option<Slide> {
        let element = dom.element(id)?;
        let (mut known, mut classed) = (false, None);
        for key in keys(&self.sets, parent, element) {
            match key.1 {
                Like::Class(..) => classed = Some(key),
                Like::Base(..) => {
                    known |=
                        self.sets.get(&key).is_some_and(|set| set.active) && !has_state(element);
                }
                Like::Described(_) => known = true,
            }
        }
        known &= !is_overlay(element);
        if !known && classed.is_none() {
            return None;
        }
        self.read(dom, facts, hidden, parent);
        let alike = classed.and_then(|key| self.shown.get(&key));
        if !known && alike.is_none() {
            return None;
        }
        let text = slide_text(dom, facts, id);
        let slide = if alike.is_some_and(|shown| !shown.contains(&text)) {
            Slide::Alike
        } else {
            let copy = keys(&self.sets, parent, element).any(|key| {
                let has = |texts: Option<&HashSet<SlideText>>| {
                    texts.is_some_and(|texts| texts.contains(&text))
                };
                has(self.shown.get(&key)) || (text.1 > 0 && has(self.slides.get(&key)))
            });
            if copy {
                return None;
            }
            Slide::Panel
        };
        for key in keys(&self.sets, parent, element) {
            self.slides.entry(key).or_default().insert(text.clone());
        }
        Some(slide)
    }

    /// Whether a parent has more than one element in it, which are then counted.
    fn has_siblings(&mut self, dom: &'dom Dom, hidden: &HashSet<NodeId>, parent: NodeId) -> bool {
        if let Some(&counted) = self.counted.get(&parent) {
            return counted;
        }
        let siblings = elements_in(dom, parent).nth(1).is_some();
        self.counted.insert(parent, siblings);
        if siblings {
            for (child, element) in elements_in(dom, parent) {
                for like in likes(element) {
                    let set = self.sets.entry((parent, like)).or_default();
                    set.members += 1;
                    set.active |= matches!(like, Like::Base(..))
                        && has_state(element)
                        && is_shown(dom, hidden, child);
                }
            }
        }
        siblings
    }

    /// Reads the texts of a parent's children that are shown.
    fn read(&mut self, dom: &'dom Dom, facts: &Facts, hidden: &HashSet<NodeId>, parent: NodeId) {
        if !self.read.insert(parent) {
            return;
        }
        for (child, element) in elements_in(dom, parent) {
            if !is_shown(dom, hidden, child) {
                continue;
            }
            let text = slide_text(dom, facts, child);
            for key in keys(&self.sets, parent, element) {
                self.shown.entry(key).or_default().insert(text.clone());
            }
        }
    }
}

/// The sets an element is in with at least one of its siblings.
fn keys<'dom>(
    sets: &HashMap<Key<'dom>, Set>,
    parent: NodeId,
    element: &'dom Element,
) -> impl Iterator<Item = Key<'dom>> {
    likes(element)
        .map(move |like| (parent, like))
        .filter(|key| sets.get(key).is_some_and(|set| set.members > 1))
}

/// The sets an element can belong to.
fn likes(element: &Element) -> impl Iterator<Item = Like<'_>> {
    let class = element
        .attr("class")
        .filter(|class| !class.trim().is_empty());
    let base = class.and_then(|class| {
        class
            .split_ascii_whitespace()
            .find(|word| !names_state(word))
    });
    let described = element
        .attr("aria-roledescription")
        .map(str::trim)
        .filter(|value| !value.is_empty());
    [
        class.map(|class| Like::Class(&element.local, class)),
        base.map(|base| Like::Base(&element.local, base)),
        described.map(Like::Described),
    ]
    .into_iter()
    .flatten()
}

/// Whether the class marks the element as the one that is shown.
fn has_state(element: &Element) -> bool {
    element
        .attr("class")
        .unwrap_or_default()
        .split_ascii_whitespace()
        .any(names_state)
}

/// Whether a class name says that the element is shown now: it ends with such a word (`active`,
/// `slide--current`, `is-visible`, `slideActive`) or starts with one that says nothing else
/// (`active-panel`). A name for a style in a state (`open:block`) does not.
fn names_state(name: &str) -> bool {
    let mut words = Tokens::of(name);
    let first = words.next().unwrap_or_default();
    !name.contains([':', '[', '('])
        && (tokens::is_one_of(first, &patterns::ACTIVE_FIRST_TOKENS)
            || ends_with_state(words.last().unwrap_or(first)))
}

/// Whether a word is a state (`active`) or ends with one after a small letter (`slideActive`).
fn ends_with_state(word: &str) -> bool {
    patterns::ACTIVE_TOKENS.iter().any(|state| {
        word.len()
            .checked_sub(state.len())
            .and_then(|start| word.split_at_checked(start))
            .is_some_and(|(before, end)| {
                end.eq_ignore_ascii_case(state)
                    && (before.is_empty()
                        || (before.ends_with(|c: char| c.is_ascii_lowercase())
                            && end.starts_with(|c: char| c.is_ascii_uppercase())))
            })
    })
}

/// A slide's text: its start, and its length.
type SlideText = (String, u32);

fn slide_text(dom: &Dom, facts: &Facts, id: NodeId) -> SlideText {
    let start = subtree_text(dom, id, SLIDE_TEXT_BYTES, Source::Kept);
    (normalized(&start), facts.text(id))
}

/// The elements directly in a node.
fn elements_in(dom: &Dom, id: NodeId) -> impl Iterator<Item = (NodeId, &Element)> {
    dom.ids_of_children(id)
        .filter_map(|child| Some((child, dom.element(child)?)))
}

/// Whether a slide is shown: neither it nor the chain of elements that alone fill it holds an
/// `aria-hidden` element.
fn is_shown(dom: &Dom, hidden: &HashSet<NodeId>, slide: NodeId) -> bool {
    let mut at = slide;
    for _ in 0..SLIDE_LEVELS {
        if hidden.contains(&at) {
            return false;
        }
        let mut elements = elements_in(dom, at);
        match (elements.next(), elements.next()) {
            (Some((only, _)), None) => at = only,
            _ => break,
        }
    }
    !dom.node(slide).hidden && !hidden.contains(&at)
}

/// The most bytes of one text node that [`subtree_text`] reads: far more than any comparison
/// needs, so that nested elements around one long text do not each copy all of it.
const TEXT_NODE_BYTES: usize = 64 * 1024;

/// The start of a subtree's text, its text nodes separated by spaces: about `limit` bytes,
/// read from at most `limit` nodes, so that comparing texts costs little whatever the page.
/// Each text node counts with at most its first [`TEXT_NODE_BYTES`]. With `Source::Skipped`,
/// script and style source (in HTML, SVG or MathML) is left out: it is not text a reader sees.
fn subtree_text(dom: &Dom, id: NodeId, limit: usize, source: Source) -> String {
    let mut text = String::new();
    let mut visited = 0usize;
    dom.walk(id, |step| {
        let Step::Enter(at) = step else {
            return false;
        };
        visited += 1;
        if text.len() > limit || visited > limit {
            return false;
        }
        if source == Source::Skipped
            && dom
                .element(at)
                .is_some_and(|element| matches!(&*element.local, "script" | "style"))
        {
            return false;
        }
        if let NodeKind::Text(t) = &dom.node(at).kind {
            let mut end = t.len().min(TEXT_NODE_BYTES);
            while !t.is_char_boundary(end) {
                end -= 1;
            }
            text.push(' ');
            text.push_str(t.get(..end).unwrap_or_default());
        }
        true
    });
    text
}

/// Whether [`subtree_text`] reads script and style source.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Source {
    /// Read as text: slides of image banners differ only in it, and an empty text would make
    /// every such slide look like a copy of the shown one.
    Kept,
    /// Left out, as a reader sees the text: a copy of a label or of screen-reader text compared
    /// with its source.
    Skipped,
}

/// Whether an `aria-hidden` element is the visual copy of its parent's `aria-label`
/// (`<h2 aria-label="Title"><span aria-hidden="true">Title</span></h2>`): the label is what
/// assistive technology reads, the copy what the page shows, so the copy stays. The two
/// agree when one contains the other and the shorter is at least half the longer.
fn copies_parent_label(dom: &Dom, id: NodeId) -> bool {
    let Some(label) = dom
        .node(id)
        .parent
        .and_then(|parent| dom.element(parent))
        .and_then(|parent| parent.attr("aria-label"))
    else {
        return false;
    };
    let label = normalized(label);
    if label.is_empty() {
        return false;
    }
    // Enough of the copy to compare: a copy more than twice the label's length cannot agree.
    let text = normalized(&subtree_text(dom, id, label.len() * 2 + 1, Source::Skipped));
    let (short, long) = if text.len() <= label.len() {
        (&text, &label)
    } else {
        (&label, &text)
    };
    !short.is_empty() && long.contains(short.as_str()) && short.len() * 2 >= long.len()
}

/// How many siblings on each side of an `aria-hidden` element are looked at for its
/// screen-reader-only twin.
const SCREEN_READER_SIBLINGS: usize = 3;

/// The most characters of an element's text read to compare it with its twin.
const TWIN_TEXT_CHARS: usize = 600;

/// Whether an `aria-hidden` element is the visual copy of a nearby screen-reader-only sibling
/// (`<a><span class="sr-only">Title: 4 comments</span><span aria-hidden="true">Title
/// 4</span></a>`): the sibling is what assistive technology reads, the copy what the page shows,
/// so the copy stays, as the screen-reader text goes. The two agree when the shorter has at
/// least two words, at least four in five of them are in the longer one, and it has at least
/// half as many words as the longer.
fn copies_screen_reader_sibling(dom: &Dom, id: NodeId) -> bool {
    let node = dom.node(id);
    let near = |mut at: Option<NodeId>, step: fn(&crate::dom::Node) -> Option<NodeId>| {
        let mut found = Vec::new();
        while let Some(sibling) = at {
            if found.len() == SCREEN_READER_SIBLINGS {
                break;
            }
            if dom.element(sibling).is_some() {
                found.push(sibling);
            }
            at = step(dom.node(sibling));
        }
        found
    };
    let mut siblings = near(node.prev_sibling, |n| n.prev_sibling);
    siblings.extend(near(node.next_sibling, |n| n.next_sibling));
    let reader: Vec<NodeId> = siblings
        .into_iter()
        .filter(|&sibling| dom.element(sibling).is_some_and(screen_reader_only))
        .collect();
    if reader.is_empty() {
        return false;
    }
    let copy = words(&subtree_text(dom, id, TWIN_TEXT_CHARS, Source::Skipped));
    reader.into_iter().any(|sibling| {
        let twin = words(&subtree_text(
            dom,
            sibling,
            TWIN_TEXT_CHARS,
            Source::Skipped,
        ));
        let (short, long) = if copy.len() <= twin.len() {
            (&copy, &twin)
        } else {
            (&twin, &copy)
        };
        // A set, so each word is looked up once: comparing lists word by word would take time
        // that grows with the product of their lengths. Only membership is asked, never order.
        let in_long: HashSet<&str> = long.iter().map(String::as_str).collect();
        let shared = short
            .iter()
            .filter(|word| in_long.contains(word.as_str()))
            .count();
        short.len() >= 2 && shared * 5 >= short.len() * 4 && short.len() * 2 >= long.len()
    })
}

/// The words of a text: runs of letters and digits, lowercased.
fn words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// Lowercased, whitespace runs as one space, trimmed.
fn normalized(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::names_state;
    use crate::{Mode, Options, convert};

    #[test]
    fn a_state_is_the_last_word_of_a_class_name_or_a_plain_first_one() {
        for name in [
            "active",
            "is-active",
            "slide--current",
            "tab_selected",
            "slideActive",
            "isOpen",
            "active-panel",
            "Current-Slide",
        ] {
            assert!(names_state(name), "{name}");
        }
        for name in [
            "",
            "slide",
            "inactive",
            "interactive",
            "show-more",
            "visible-xs",
            "open:block",
            "[&.active]",
            "activeSlideWrapper",
            "unopen",
            "slideshow",
        ] {
            assert!(!names_state(name), "{name}");
        }
    }

    #[test]
    fn a_panel_is_cleaned_like_the_content_and_stays_hidden_in_what_is_hidden() {
        let text = "<p>The mill by the river grinds flour again, and visitors can watch it at \
                    work, buy a bag, and walk along the old canal.</p>";
        let html = format!(
            r#"<main><h1>The mill</h1>{text}{text}<button aria-expanded="false" aria-controls="a">Who runs it?</button><div id="a" aria-hidden="true"><p>Two families.</p><div class="share-buttons"><a href="/x">Post</a> <a href="/y">Send</a></div></div><aside hidden><div id="b" aria-hidden="true"><p>Never shown.</p></div></aside><button aria-expanded="false" aria-controls="b">Staff</button></main>"#
        );
        let conversion = convert(&html, &Options::new().with_mode(Mode::Llm)).expect("converts");
        let markdown = conversion.markdown();
        assert!(
            markdown.ends_with("**Who runs it?**\n\nTwo families.\n"),
            "{markdown}"
        );
    }

    #[test]
    fn a_panel_that_another_rule_removes_stays_out() {
        let text = "<p>The mill by the river grinds flour again, and visitors can watch it at \
                    work, buy a bag, and walk along the old canal.</p>";
        let letter = "<p>A letter every week, with <a href=\"/p\">prices</a> and news.</p>";
        let page = |panel: &str| {
            let html = format!(
                r#"<main><h1>The mill</h1>{text}{text}<button aria-expanded="false" aria-controls="x">Open</button>{panel}</main>"#
            );
            convert(&html, &Options::new().with_mode(Mode::Llm))
                .map(|conversion| conversion.markdown().to_owned())
                .expect("converts")
        };
        for role in ["region", "contentinfo"] {
            let panel = format!(r#"<div id="x" role="{role}" aria-hidden="true">{letter}</div>"#);
            assert!(page(&panel).contains("letter"), "{panel}");
        }
        for panel in [
            format!(r#"<dialog open id="x">{letter}</dialog>"#),
            format!(r#"<nav id="x" aria-hidden="true">{letter}</nav>"#),
            format!(r#"<div id="x" class="newsletter" aria-hidden="true">{letter}</div>"#),
            format!(r#"<div id="x" class="share-buttons" aria-hidden="true">{letter}</div>"#),
            r#"<div id="x" class="cookie-banner" aria-hidden="true"><p>We use cookies for this letter. <button>Accept</button></p></div>"#.to_owned(),
            format!(r#"<div id="x" role="dialog" aria-hidden="true">{letter}</div>"#),
        ] {
            let markdown = page(&panel);
            assert!(!markdown.contains("letter"), "{panel}\n{markdown}");
            assert!(!markdown.contains("Open"), "{panel}\n{markdown}");
        }
    }
}
