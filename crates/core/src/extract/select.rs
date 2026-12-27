// Derived from Readability (https://github.com/mozilla/readability): Copyright (c) 2010 Arc90 Inc,
// Copyright (c) 2010-2026 Mozilla and Contributors; licensed under the Apache License, Version
// 2.0 (LICENSE-APACHE; NOTICE). Changed: rewritten in Rust for this crate's DOM, with landmark
// and article candidates tried before the scoring, and safeguards that keep the whole page when
// the choice looks wrong.

//! Main-content selection: the one `main` landmark, then a dominant `article` or microformat
//! entry (or the common ancestor of comparable ones), then Readability-style scoring; with
//! safeguards that keep the whole page when the choice looks wrong.
//!
//! The scoring follows the outline of Mozilla Readability.js (Apache-2.0): which elements are
//! scored, the paragraph score, its propagation to ancestors, the base scores by element, and
//! the sibling threshold.

use std::collections::{HashMap, HashSet};

use crate::dom::{Dom, Element, NodeId, NodeKind, Step};

use super::facts::{Counts, Facts};
use super::tokens;

/// A candidate needs this much visible text, and this share of the page's, to stand.
const MIN_CHARS: u32 = 200;
const MIN_PERCENT: u64 = 30;
/// The one `main` must hold this share of the page's visible text to be the candidate.
const MAIN_PERCENT: u64 = 30;
/// An article holding this share of all articles' text dominates them.
const DOMINANT_PERCENT: u64 = 60;
/// Several comparable articles are the content (a listing, a thread) only when together they
/// hold this share of the region's text; otherwise they are one part of a larger page.
const ARTICLES_PERCENT: u64 = 50;
/// Paragraph-like elements shorter than this are not scored.
const SCORED_MIN_CHARS: u32 = 25;
/// How many ancestors a paragraph's score reaches.
const SCORE_LEVELS: usize = 5;
/// The best candidates compared with the top one, and how close three of them must score for
/// the content to span them.
const TOP_CANDIDATES: usize = 5;
const CLOSE_RATIO: f64 = 0.75;
const MIN_CLOSE: usize = 3;

/// What `llm` mode keeps of the page.
pub(super) struct Selection {
    /// The kept subtrees, in tree order: the candidate, and when scoring chose it, its kept
    /// siblings; or, when the candidate is a post of a thread, the thread's posts with the
    /// kept siblings beside them. Empty: the whole page.
    pub(super) kept: Vec<NodeId>,
    /// The page's first `h1`, kept too when the kept subtrees have none.
    pub(super) heading: Option<NodeId>,
    /// The opening between that `h1` and the kept subtrees, kept too, in tree order.
    pub(super) lead: Vec<NodeId>,
    /// A safeguard discarded the candidate.
    pub(super) fallback: bool,
}

impl Selection {
    fn whole_page(fallback: bool) -> Selection {
        Selection {
            kept: Vec::new(),
            heading: None,
            lead: Vec::new(),
            fallback,
        }
    }
}

/// The elements found in one walk of the visible page.
#[derive(Default)]
struct Found {
    mains: Vec<NodeId>,
    first_h1: Option<NodeId>,
}

/// Chooses the main content: the `main` landmark, a dominant article, or the best-scoring
/// candidate, unless a safeguard keeps the whole page.
pub(super) fn select(dom: &Dom, facts: &Facts) -> Selection {
    let total = facts.text(NodeId::DOCUMENT);
    // A short page is all content, or none: nothing to choose from.
    if total < MIN_CHARS {
        return Selection::whole_page(false);
    }
    let mut found = Found::default();
    walk_visible(dom, NodeId::DOCUMENT, |id, element| {
        let name = element.html_name().map(|name| &**name);
        if name == Some("main") || has_role(element, "main") {
            found.mains.push(id);
        }
        if name == Some("h1") && found.first_h1.is_none() {
            found.first_h1 = Some(id);
        }
        true
    });
    outermost(dom, &mut found.mains);
    let share =
        |id: NodeId, percent: u64| u64::from(facts.text(id)) * 100 >= u64::from(total) * percent;
    let landmark = match found.mains.as_slice() {
        [only] if facts.text(*only) >= MIN_CHARS && share(*only, MAIN_PERCENT) => Some(*only),
        _ => None,
    };
    let region = landmark.unwrap_or(NodeId::DOCUMENT);
    let (kept, top) = match article(dom, facts, region, found.first_h1) {
        Some(article) => (vec![article], None),
        None => match landmark {
            Some(main) => (vec![main], None),
            None => scoring(dom, facts),
        },
    };
    // Part of a table is the whole table: its header and caption belong to its rows.
    let mut kept: Vec<NodeId> = kept.into_iter().map(|id| whole_table(dom, id)).collect();
    kept.dedup();
    let kept_text: u64 = kept.iter().map(|&id| u64::from(facts.text(id))).sum();
    if kept.is_empty() || kept == [NodeId::DOCUMENT] {
        return Selection::whole_page(false);
    }
    if kept_text < u64::from(MIN_CHARS) || kept_text * 100 < u64::from(total) * MIN_PERCENT {
        return Selection::whole_page(true);
    }
    // The content was chosen by its prose; a data table outside it that holds at least half as
    // much text is the page's data too, as on pages that are a table of figures with notes.
    if data_table_outside(dom, facts, &kept, kept_text) {
        return Selection::whole_page(true);
    }
    // A choice the safeguards accept widens to the thread its candidate is a post of, when the
    // thread holds more: the content is the thread, not its longest post.
    let text = |ids: &[NodeId]| ids.iter().map(|&id| u64::from(facts.text(id))).sum::<u64>();
    let kept = match top
        .and_then(|top| repeated_items(dom, facts, top))
        .and_then(|items| with_kept(dom, &kept, &items))
    {
        Some(thread) if text(&thread) > kept_text => thread,
        _ => kept,
    };
    let heading = found.first_h1.filter(|&h1| {
        !kept.iter().any(|&root| is_inside(dom, h1, root))
            && !kept.iter().any(|&root| has_descendant(dom, root, "h1"))
    });
    let lead = match (heading, kept.first()) {
        (Some(h1), Some(&first)) => lead(dom, facts, h1, first),
        _ => Vec::new(),
    };
    Selection {
        kept,
        heading,
        lead,
        fallback: false,
    }
}

/// An opening block with at least this many links, and more than this share of link text, is a
/// menu (as after a logo's `h1`), not part of the opening.
const LEAD_MENU_LINKS: u32 = 3;
const LEAD_MENU_DENSITY: f64 = 0.5;

/// The page's opening when its `h1` comes before the kept content: the visible elements after
/// the `h1` and before `first` (the first kept subtree) in tree order, as whole subtrees, such as
/// a standfirst, a date line or a listing's introduction. Menus are left out. Empty when the
/// `h1` comes after `first`.
fn lead(dom: &Dom, facts: &Facts, h1: NodeId, first: NodeId) -> Vec<NodeId> {
    // The paths from the root down to each node; they part below their deepest common ancestor.
    let path = |id: NodeId| {
        let mut path: Vec<NodeId> =
            std::iter::successors(Some(id), |&at| dom.node(at).parent).collect();
        path.reverse();
        path
    };
    let (to_h1, to_first) = (path(h1), path(first));
    let split = to_h1
        .iter()
        .zip(&to_first)
        .take_while(|(a, b)| a == b)
        .count();
    let (Some(&h1_branch), Some(&first_branch)) = (to_h1.get(split), to_first.get(split)) else {
        // One holds the other.
        return Vec::new();
    };
    if split == 0 {
        return Vec::new();
    }
    // The branches' siblings between them, if the `h1`'s branch comes first.
    let mut between = Vec::new();
    let mut at = dom.node(h1_branch).next_sibling;
    loop {
        match at {
            Some(id) if id == first_branch => break,
            Some(id) => {
                between.push(id);
                at = dom.node(id).next_sibling;
            }
            None => return Vec::new(),
        }
    }
    let mut opening = Vec::new();
    // After the `h1`: the later siblings at each level up to its branch, deepest first.
    for &node in to_h1.get(split + 1..).unwrap_or_default().iter().rev() {
        opening.extend(std::iter::successors(dom.node(node).next_sibling, |&id| {
            dom.node(id).next_sibling
        }));
    }
    opening.extend(between);
    // Before `first`: the earlier siblings at each level down from its branch.
    for &node in to_first.get(split + 1..).unwrap_or_default() {
        let mut before: Vec<NodeId> =
            std::iter::successors(dom.node(node).prev_sibling, |&id| dom.node(id).prev_sibling)
                .collect();
        before.reverse();
        opening.extend(before);
    }
    opening.retain(|&id| {
        let counts = facts.get(id);
        dom.element(id).is_some()
            && !dom.node(id).hidden
            && counts.text > 0
            && !(counts.links >= LEAD_MENU_LINKS && counts.link_density() > LEAD_MENU_DENSITY)
    });
    opening
}

/// The data table (one with header cells) `id` is part of, when it is a row group, a row or a
/// cell; else `id`. A layout table may hold the whole page.
fn whole_table(dom: &Dom, id: NodeId) -> NodeId {
    let part = |at: NodeId| {
        dom.element(at)
            .and_then(Element::html_name)
            .is_some_and(|name| matches!(&**name, "thead" | "tbody" | "tfoot" | "tr" | "td" | "th"))
    };
    let mut at = id;
    while part(at) {
        let Some(parent) = dom.node(at).parent else {
            return id;
        };
        at = parent;
    }
    let table = dom
        .element(at)
        .and_then(Element::html_name)
        .is_some_and(|name| &**name == "table");
    if table && has_descendant(dom, at, "th") {
        at
    } else {
        id
    }
}

/// A data table has header cells and at least this many rows.
const DATA_TABLE_ROWS: u32 = 3;

/// Whether a visible data table apart from the kept subtrees (neither inside nor around them)
/// holds at least half as much text as they do.
fn data_table_outside(dom: &Dom, facts: &Facts, kept: &[NodeId], kept_text: u64) -> bool {
    // Each table's header cells and rows, found from the cell or row up: a row's table is at
    // most two levels up (through its row group), a cell's three.
    let mut tables: HashMap<NodeId, (bool, u32)> = HashMap::new();
    let table_of = |id: NodeId, levels: usize| {
        let mut at = dom.node(id).parent;
        for _ in 0..levels {
            let parent = at?;
            if dom
                .element(parent)?
                .html_name()
                .is_some_and(|name| &**name == "table")
            {
                return Some(parent);
            }
            at = dom.node(parent).parent;
        }
        None
    };
    walk_visible(dom, NodeId::DOCUMENT, |id, element| {
        match element.html_name().map(|name| &**name) {
            Some("tr") => {
                if let Some(table) = table_of(id, 2) {
                    tables.entry(table).or_default().1 += 1;
                }
            }
            Some("th") => {
                if let Some(table) = table_of(id, 3) {
                    tables.entry(table).or_default().0 = true;
                }
            }
            _ => {}
        }
        true
    });
    tables.into_iter().any(|(table, (headed, rows))| {
        headed
            && rows >= DATA_TABLE_ROWS
            && u64::from(facts.text(table)) * 2 >= kept_text
            && !kept
                .iter()
                .any(|&root| is_inside(dom, table, root) || is_inside(dom, root, table))
    })
}

/// Inside `region`, an article that dominates the others and holds the page's first
/// `h1` (or the region has no heading outside it), or the common ancestor of several.
fn article(dom: &Dom, facts: &Facts, region: NodeId, first_h1: Option<NodeId>) -> Option<NodeId> {
    let mut articles = Vec::new();
    walk_visible(dom, region, |id, element| {
        let is_article = element.html_name().is_some_and(|name| &**name == "article")
            || has_role(element, "article")
            || is_entry(element);
        if is_article {
            articles.push(id);
        }
        // Articles inside an article belong to it.
        !is_article
    });
    let all: u64 = articles.iter().map(|&id| u64::from(facts.text(id))).sum();
    if all == 0 {
        return None;
    }
    let dominant = articles
        .iter()
        .copied()
        .find(|&id| u64::from(facts.text(id)) * 100 >= all * DOMINANT_PERCENT);
    match dominant {
        Some(article) => {
            let holds_h1 = first_h1.is_some_and(|h1| is_inside(dom, h1, article));
            (holds_h1 || !heading_outside(dom, region, article)).then_some(article)
        }
        None if all * 100 >= u64::from(facts.text(region)) * ARTICLES_PERCENT => {
            common_ancestor(dom, &articles).filter(|&ancestor| ancestor != region)
        }
        None => None,
    }
}

/// Whether an element is marked as an entry by the hAtom or h-entry microformat (`hentry`,
/// `h-entry`), as blog engines mark their posts: an article in all but its element name.
fn is_entry(element: &Element) -> bool {
    element.attr("class").is_some_and(|class| {
        class
            .split_ascii_whitespace()
            .any(|word| word == "hentry" || word == "h-entry")
    })
}

/// Whether `region` has a visible heading outside `inner`.
fn heading_outside(dom: &Dom, region: NodeId, inner: NodeId) -> bool {
    let mut outside = false;
    walk_visible(dom, region, |id, element| {
        if id == inner {
            return false;
        }
        if element
            .html_name()
            .is_some_and(|name| matches!(&**name, "h1" | "h2" | "h3" | "h4" | "h5" | "h6"))
        {
            outside = true;
        }
        !outside
    });
    outside
}

/// Scores the page's elements. Returns the best candidate with its kept siblings, and the
/// candidate itself; both are empty when no element scored.
fn scoring(dom: &Dom, facts: &Facts) -> (Vec<NodeId>, Option<NodeId>) {
    let scores = Scores::of(dom, facts);
    let Some(top) = scores.best(dom) else {
        return (Vec::new(), None);
    };
    // Refinements: move up to what spans the close candidates, then climb while
    // the parents keep up, then add the siblings that belong to the content.
    let top = scores.spanning_close(dom, top);
    let top = scores.climb(dom, top);
    (scores.with_siblings(dom, top), Some(top))
}

/// How many levels above the top candidate a repeated item may be.
const ITEM_LEVELS: usize = 4;

/// The other items must hold at least this share of the chosen item's text.
const ITEMS_PERCENT: u64 = 25;

/// The items must average at least this much text: posts, not the short cards of a front page.
const ITEM_CHARS: u64 = 400;

/// Class words that place an element in the page's layout rather than say what it is:
/// siblings that share only these are not items of one kind.
const LAYOUT_WORDS: [&str; 12] = [
    "row",
    "rows",
    "col",
    "cols",
    "column",
    "columns",
    "container",
    "grid",
    "wrapper",
    "wrap",
    "inner",
    "clearfix",
];

/// Starts of layout words that carry a size or a breakpoint, such as `col-md-6`.
const LAYOUT_PREFIXES: [&str; 4] = ["col-", "row-", "grid-", "container-"];

/// The words of a `class` attribute that say what kind of element it is: all but layout words.
fn kind_words(class: &str) -> impl Iterator<Item = &str> {
    class.split_ascii_whitespace().filter(|word| {
        !LAYOUT_WORDS
            .iter()
            .any(|layout| word.eq_ignore_ascii_case(layout))
            && !LAYOUT_PREFIXES.iter().any(|prefix| {
                word.get(..prefix.len())
                    .is_some_and(|start| start.eq_ignore_ascii_case(prefix))
            })
    })
}

/// The thread the top candidate is a post of. The candidate lies inside an item that its
/// parent repeats: at least two more siblings have the same element name and share a class
/// word that is not a layout word (the posts of a thread, also when their classes alternate as
/// in `post odd` and `post even`; the comments of a page). The other items must hold at least
/// [`ITEMS_PERCENT`] percent of the chosen item's text, and the items must average at least
/// [`ITEM_CHARS`] characters. Returns all the items: the content is the thread, not its longest
/// post. Short teasers of the same kind after an article hold too little to count, and layout
/// rows are no kind.
fn repeated_items(dom: &Dom, facts: &Facts, top: NodeId) -> Option<Vec<NodeId>> {
    let mut at = top;
    for _ in 0..=ITEM_LEVELS {
        let element = dom.element(at)?;
        // A set: each sibling's words are looked up in it, however long the class lists.
        let words: HashSet<&str> = element
            .attr("class")
            .map(kind_words)
            .into_iter()
            .flatten()
            .collect();
        let parent = dom.node(at).parent?;
        if !words.is_empty() && !is_page_root(dom, at) {
            let items: Vec<NodeId> = dom
                .ids_of_children(parent)
                .filter(|&sibling| {
                    !dom.node(sibling).hidden
                        && dom.element(sibling).is_some_and(|other| {
                            other.local == element.local
                                && other.attr("class").is_some_and(|class| {
                                    kind_words(class).any(|word| words.contains(word))
                                })
                        })
                })
                .collect();
            let others: u64 = items
                .iter()
                .filter(|&&item| item != at)
                .map(|&item| u64::from(facts.text(item)))
                .sum();
            let total = others + u64::from(facts.text(at));
            let count = u64::try_from(items.len()).unwrap_or(u64::MAX);
            if items.len() >= 3
                && others * 100 >= u64::from(facts.text(at)) * ITEMS_PERCENT
                && total >= ITEM_CHARS.saturating_mul(count)
            {
                return Some(items);
            }
        }
        at = parent;
    }
    None
}

/// The scores of the ancestors of scored paragraphs.
struct Scores<'a> {
    facts: &'a Facts,
    /// The scored elements in the order they were first reached, so ties go to the earliest.
    order: Vec<NodeId>,
    scores: HashMap<NodeId, f64>,
}

impl<'a> Scores<'a> {
    /// Each paragraph-like element adds its score to its ancestors, less with each level.
    fn of(dom: &Dom, facts: &'a Facts) -> Scores<'a> {
        let mut order: Vec<NodeId> = Vec::new();
        let mut scores: HashMap<NodeId, f64> = HashMap::new();
        walk_visible(dom, NodeId::DOCUMENT, |id, element| {
            let counts = facts.get(id);
            if counts.text < SCORED_MIN_CHARS || !is_scored(dom, id, element) {
                return true;
            }
            let score =
                1.0 + f64::from(counts.commas) + 1.0 + f64::from((counts.text / 100).min(3));
            let mut ancestor = dom.node(id).parent;
            for level in 0..SCORE_LEVELS {
                let Some(at) = ancestor else {
                    break;
                };
                let Some(element) = dom.element(at) else {
                    break;
                };
                let divider = match level {
                    0 => 1.0,
                    1 => 2.0,
                    _ => level as f64 * 3.0,
                };
                let entry = scores.entry(at).or_insert_with(|| {
                    order.push(at);
                    base_score(element)
                });
                *entry += score / divider;
                ancestor = dom.node(at).parent;
            }
            true
        });
        Scores {
            facts,
            order,
            scores,
        }
    }

    /// The score an element got from its paragraphs.
    fn raw(&self, id: NodeId) -> f64 {
        self.scores.get(&id).copied().unwrap_or(0.0)
    }

    /// The score, less the share of it that is link text.
    fn final_score(&self, id: NodeId) -> f64 {
        self.raw(id) * (1.0 - self.facts.get(id).link_density())
    }

    /// The best-scoring candidate below the page's root elements; the earliest of equals.
    fn best(&self, dom: &Dom) -> Option<NodeId> {
        self.order
            .iter()
            .copied()
            .filter(|&id| !is_page_root(dom, id))
            .fold(None, |best: Option<(NodeId, f64)>, id| {
                let score = self.final_score(id);
                match best {
                    Some((_, best_score)) if best_score >= score => best,
                    _ => Some((id, score)),
                }
            })
            .map(|(id, _)| id)
    }

    /// When three of the next best candidates score close to the best, the content spans
    /// them: the nearest ancestor of `top` that holds three of them.
    fn spanning_close(&self, dom: &Dom, top: NodeId) -> NodeId {
        let top_score = self.final_score(top);
        let mut ranked: Vec<(NodeId, f64)> = self
            .order
            .iter()
            .copied()
            .filter(|&id| id != top && !is_page_root(dom, id))
            .map(|id| (id, self.final_score(id)))
            .collect();
        ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
        let close: Vec<NodeId> = ranked
            .iter()
            .take(TOP_CANDIDATES - 1)
            .filter(|(_, score)| *score >= top_score * CLOSE_RATIO)
            .map(|(id, _)| *id)
            .collect();
        if close.len() < MIN_CLOSE {
            return top;
        }
        let mut at = dom.node(top).parent;
        while let Some(ancestor) = at.filter(|&id| !is_page_root(dom, id)) {
            let held = close
                .iter()
                .filter(|&&id| is_inside(dom, id, ancestor))
                .count();
            if held >= MIN_CLOSE {
                return ancestor;
            }
            at = dom.node(ancestor).parent;
        }
        top
    }

    /// Climbs while a parent's score keeps up with the child's, and takes the first parent
    /// that scores higher.
    fn climb(&self, dom: &Dom, top: NodeId) -> NodeId {
        let mut last = self.raw(top);
        let threshold = last / 3.0;
        let mut at = dom.node(top).parent;
        while let Some(parent) = at.filter(|&id| !is_page_root(dom, id)) {
            if let Some(&score) = self.scores.get(&parent) {
                if score < threshold {
                    break;
                }
                if score > last {
                    return parent;
                }
                last = score;
            }
            at = dom.node(parent).parent;
        }
        top
    }

    /// `top` and the siblings that belong with it: those that score well enough, with a
    /// bonus for sharing its class, and paragraphs of text.
    fn with_siblings(&self, dom: &Dom, top: NodeId) -> Vec<NodeId> {
        let Some(parent) = dom.node(top).parent else {
            return vec![top];
        };
        let top_score = self.final_score(top);
        let threshold = (top_score * 0.2).max(10.0);
        let top_class = dom.element(top).and_then(|element| element.attr("class"));
        dom.ids_of_children(parent)
            .filter(|&sibling| {
                if sibling == top {
                    return true;
                }
                let node = dom.node(sibling);
                let Some(element) = dom.element(sibling).filter(|_| !node.hidden) else {
                    return false;
                };
                // A bonus for a sibling with the top candidate's class: sections of the same
                // kind belong together.
                let bonus = match (top_class, element.attr("class")) {
                    (Some(top_class), Some(class))
                        if !top_class.trim().is_empty() && class == top_class =>
                    {
                        top_score * 0.2
                    }
                    _ => 0.0,
                };
                if self.scores.contains_key(&sibling)
                    && self.final_score(sibling) + bonus >= threshold
                {
                    return true;
                }
                let counts: Counts = self.facts.get(sibling);
                element.html_name().is_some_and(|name| &**name == "p")
                    && counts.text > 80
                    && counts.link_density() < 0.25
            })
            .collect()
    }
}

/// Whether an element is scored: paragraph-like elements, and `div`s without block children
/// (which count as paragraphs).
fn is_scored(dom: &Dom, id: NodeId, element: &Element) -> bool {
    match element.html_name().map(|name| &**name) {
        Some("p" | "pre" | "td" | "section" | "h2" | "h3" | "h4" | "h5" | "h6") => true,
        Some("div") => !dom.ids_of_children(id).any(|child| {
            dom.element(child)
                .and_then(Element::html_name)
                .is_some_and(|name| {
                    matches!(
                        &**name,
                        "blockquote" | "dl" | "div" | "img" | "ol" | "p" | "pre" | "table" | "ul"
                    )
                })
        }),
        _ => false,
    }
}

/// A candidate's starting score: by element, plus 25 for main-content tokens and minus 25 for
/// boilerplate ones.
fn base_score(element: &Element) -> f64 {
    let by_name = match element.html_name().map(|name| &**name) {
        Some("div") => 5.0,
        Some("pre" | "td" | "blockquote") => 3.0,
        Some("address" | "ol" | "ul" | "dl" | "dd" | "dt" | "li" | "form") => -3.0,
        Some("h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "th") => -5.0,
        _ => 0.0,
    };
    let tokens = tokens::of_element(element);
    let mut weight = 0.0;
    if tokens::negative_group(&tokens).is_some() {
        weight -= 25.0;
    }
    if tokens::is_positive(&tokens) {
        weight += 25.0;
    }
    by_name + weight
}

/// The items of a thread with the kept subtrees beside them (the siblings scoring kept next to
/// the post, such as the thread's introduction), in tree order; `None` when something kept lies
/// neither inside an item nor beside the items, and the thread would leave it out.
fn with_kept(dom: &Dom, kept: &[NodeId], items: &[NodeId]) -> Option<Vec<NodeId>> {
    let parent = dom.node(*items.first()?).parent?;
    let items: HashSet<NodeId> = items.iter().copied().collect();
    let inside_item = |id: NodeId| {
        let mut at = Some(id);
        while let Some(node) = at {
            if items.contains(&node) {
                return true;
            }
            at = dom.node(node).parent;
        }
        false
    };
    let mut beside = HashSet::new();
    for &id in kept {
        if inside_item(id) {
            continue;
        }
        if dom.node(id).parent != Some(parent) {
            return None;
        }
        beside.insert(id);
    }
    Some(
        dom.ids_of_children(parent)
            .filter(|id| items.contains(id) || beside.contains(id))
            .collect(),
    )
}

/// `<html>` and `<body>`: choosing them chooses nothing.
pub(super) fn is_page_root(dom: &Dom, id: NodeId) -> bool {
    dom.element(id)
        .and_then(Element::html_name)
        .is_some_and(|name| matches!(&**name, "html" | "body"))
}

fn has_role(element: &Element, role: &str) -> bool {
    element
        .attr("role")
        .and_then(|value| value.split_ascii_whitespace().next())
        .is_some_and(|first| first.eq_ignore_ascii_case(role))
}

/// Calls `visit` on each visible element under `root` (not `root` itself) in tree order; it
/// returns whether to look inside the element.
fn walk_visible(dom: &Dom, root: NodeId, mut visit: impl FnMut(NodeId, &Element) -> bool) {
    dom.walk(root, |step| {
        let Step::Enter(id) = step else {
            return false;
        };
        let node = dom.node(id);
        if node.hidden {
            return false;
        }
        match &node.kind {
            NodeKind::Element(element) if id != root => visit(id, element),
            NodeKind::Text(_) => false,
            _ => true,
        }
    });
}

/// Keeps only the elements of `ids` that are inside none of the others: a `role="main"` inside
/// `<main>` is the same landmark.
pub(super) fn outermost(dom: &Dom, ids: &mut Vec<NodeId>) {
    let all: HashSet<NodeId> = ids.iter().copied().collect();
    // Whether a node is in `all` or inside one of them, for every node climbed so far: each
    // node is climbed once, so many ids deep in the page take time linear in the page.
    let mut covered: HashMap<NodeId, bool> = HashMap::new();
    let mut climbed: Vec<NodeId> = Vec::new();
    ids.retain(|&id| {
        climbed.clear();
        let mut at = dom.node(id).parent;
        let answer = loop {
            let Some(node) = at else { break false };
            if let Some(&known) = covered.get(&node) {
                break known;
            }
            if all.contains(&node) {
                covered.insert(node, true);
                break true;
            }
            climbed.push(node);
            at = dom.node(node).parent;
        };
        for &node in &climbed {
            covered.insert(node, answer);
        }
        !answer
    });
}

/// Whether `id` is `ancestor` or inside it.
fn is_inside(dom: &Dom, id: NodeId, ancestor: NodeId) -> bool {
    let mut at = Some(id);
    while let Some(node) = at {
        if node == ancestor {
            return true;
        }
        at = dom.node(node).parent;
    }
    false
}

fn has_descendant(dom: &Dom, root: NodeId, name: &str) -> bool {
    let mut found = false;
    walk_visible(dom, root, |_, element| {
        found |= element.html_name().is_some_and(|n| &**n == name);
        !found
    });
    found
}

/// The deepest node that holds all of `ids`.
fn common_ancestor(dom: &Dom, ids: &[NodeId]) -> Option<NodeId> {
    let (&first, rest) = ids.split_first()?;
    let mut path: Vec<NodeId> = Vec::new();
    let mut at = Some(first);
    while let Some(node) = at {
        path.push(node);
        at = dom.node(node).parent;
    }
    path.reverse();
    // `path` runs from the root down to `first`; cut it at each other node's branch point: the
    // deepest node of `path` it is inside, found by climbing until a node of `path`. A node
    // climbed once remembers where it met `path`, so each node is climbed once.
    let on_path: HashMap<NodeId, usize> = path.iter().enumerate().map(|(i, &n)| (n, i)).collect();
    let mut meets: HashMap<NodeId, Option<usize>> = HashMap::new();
    let mut climbed: Vec<NodeId> = Vec::new();
    let mut depth = path.len();
    for &id in rest {
        climbed.clear();
        let mut at = Some(id);
        let meet = loop {
            let Some(node) = at else { break None };
            if let Some(&index) = on_path.get(&node) {
                break Some(index);
            }
            if let Some(&known) = meets.get(&node) {
                break known;
            }
            climbed.push(node);
            at = dom.node(node).parent;
        };
        for &node in &climbed {
            meets.insert(node, meet);
        }
        depth = depth.min(meet.map_or(0, |index| index + 1));
    }
    path.get(depth.checked_sub(1)?).copied()
}

/// Hides everything outside the selection: at each level from the kept subtrees up to the
/// document, the siblings that hold nothing kept. Returns what it hid, for an undo.
pub(super) fn hide_outside(dom: &mut Dom, selection: &Selection) -> Vec<NodeId> {
    let targets: Vec<NodeId> = selection
        .kept
        .iter()
        .copied()
        .chain(selection.heading)
        .chain(selection.lead.iter().copied())
        .collect();
    let mut path: HashSet<NodeId> = HashSet::new();
    for &target in &targets {
        let mut at = dom.node(target).parent;
        while let Some(node) = at {
            if !path.insert(node) {
                break;
            }
            at = dom.node(node).parent;
        }
    }
    let keep: HashSet<NodeId> = targets.iter().copied().collect();
    let mut hidden = Vec::new();
    for &node in &path {
        for child in dom.ids_of_children(node).collect::<Vec<_>>() {
            if !path.contains(&child) && !keep.contains(&child) && !dom.node(child).hidden {
                hidden.push(child);
            }
        }
    }
    hidden.sort_by_key(|id| id.index());
    for &id in &hidden {
        dom.hide(id);
    }
    hidden
}
