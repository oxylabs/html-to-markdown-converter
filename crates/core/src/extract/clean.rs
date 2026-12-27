//! In-content cleanup: soft boilerplate inside the selected main content. A rule that goes by
//! an element's name keeps it when it holds a large share of the content, so a forum thread
//! inside a `comments` container stays.

use std::collections::{HashMap, HashSet};

use crate::dom::{Dom, Element, NodeId, NodeKind, Step};
use crate::markdown::hidden_by_page;

use super::facts::Facts;
use super::{patterns, tokens};

/// A boilerplate-named element stays when it holds at least this share of the content.
const SHARE_GUARD_PERCENT: u64 = 30;
/// Repeated items are judged together only when at most this share of their text is link
/// text: cards have more than their links, menus and recommendations do not.
const GROUP_LINK_PERCENT: u64 = 70;
/// Names of parts of a component that stay chrome however many components repeat them.
const UNGROUPED_TOKENS: [&str; 4] = ["footer", "header", "masthead", "toolbar"];
/// How many nodes of a block are searched for a heading or a byline.
const HEADING_SEARCH_NODES: usize = 2_000;
/// Repeated items this long on average are cards, links or not: a menu's items are short.
const CARD_CHARS: u64 = 200;
/// Elements with one class, at least this many, are repeated items.
const REPEATED_MIN: usize = 3;
/// Link-dense blocks: at least this many links, more than this link density, less text.
const DENSE_MIN_LINKS: u32 = 3;
const DENSE_DENSITY: f64 = 0.6;
const DENSE_MAX_CHARS: u32 = 600;
/// An element named like navigation is navigation only when at least this share of its text is
/// link text: a list of releases or steps named `menu` reads as text.
const NAVIGATION_LINK_PERCENT: u64 = 50;
/// A form with text inputs and less text than this is a search or sign-up form.
const FORM_MAX_CHARS: u32 = 200;
/// The most visible text of a breadcrumb trail removed whatever its links.
const BREADCRUMB_MAX_CHARS: u32 = 400;

/// A block named only with a short ad word (`ad`, `ads`) and holding this much text or more is
/// not an ad: an ad slot holds a label and an image, and the words also name what a block
/// holds (`feed-with-ads`, `no-ads`, `ad-container` around a news section) or offers
/// (`ad-free`).
const SHORT_AD_MAX_CHARS: u32 = 200;
/// A block named like a share or follow widget and holding this much text or more is not one:
/// the widgets hold a few words, and the words also name comment threads (`follow-ups`),
/// layout (`module--follow-with-border`), prices (`share-price`) and sections of manuals.
const SOCIAL_MAX_CHARS: u32 = 300;

/// Content whose text is at least this share link text is a listing (a front page, a store, a
/// list of posts): its link-dense blocks are the content.
const LISTING_LINK_PERCENT: u64 = 50;

/// The elements to hide inside `roots`, outermost first. The roots are the content, which was
/// chosen, or `panels` of it, which are judged themselves too. `content` is the visible text of
/// the whole selected content; `protected` holds the main content the protection rule chose and
/// its ancestors.
pub(super) fn soft_boilerplate(
    dom: &Dom,
    facts: &Facts,
    roots: &[NodeId],
    panels: bool,
    content: u64,
    listing: bool,
    protected: &HashSet<NodeId>,
) -> Vec<NodeId> {
    let groups = Groups::of(dom, facts, roots);
    let context = Context {
        dom,
        facts,
        groups: &groups,
        protected,
        content,
        listing,
    };
    let mut cleanup = Cleanup::default();
    let mut known = HashMap::new();
    for &root in roots {
        // Content chosen inside a comments container, or the container itself, is the
        // comments: they all stay.
        let around = dom.node(root).parent.filter(|_| panels).unwrap_or(root);
        let start = Start {
            root,
            judged: panels,
            kept_comments: in_comments(dom, around, &mut known).then_some(root),
            kept_modal: None,
            in_pre: None,
        };
        cleanup.walk(&context, start, None);
    }
    // On a listing, a block named `related` or `social` that does not hold enough on its own is
    // set aside while the walk adds up the text of each kind. If the blocks of its kind together
    // hold at least [`SHARE_GUARD_PERCENT`] percent of the content (a front page's teaser cards
    // named `promo`, its modules named `module--follow-…`), they stay and are cleaned like the
    // rest. Otherwise they go.
    let shares = Shares {
        related: cleanup.related * 100 >= content * SHARE_GUARD_PERCENT,
        social: cleanup.social * 100 >= content * SHARE_GUARD_PERCENT,
    };
    for (start, kind) in std::mem::take(&mut cleanup.deferred) {
        if shares.hold(kind) {
            cleanup.walk(&context, start, Some(shares));
        } else {
            cleanup.found.push(start.root);
        }
    }
    cleanup.found
}

/// What every walk of the cleanup reads.
struct Context<'a, 'dom> {
    dom: &'dom Dom,
    facts: &'a Facts,
    groups: &'a Groups<'dom>,
    protected: &'a HashSet<NodeId>,
    /// The visible text of the whole selected content.
    content: u64,
    listing: bool,
}

/// Where a walk starts, with what the walk above it had open.
#[derive(Clone, Copy)]
struct Start {
    root: NodeId,
    /// Whether the root itself is judged.
    judged: bool,
    /// The outermost comments container kept: the comments in it are part of what was kept.
    kept_comments: Option<NodeId>,
    /// The outermost modal kept: its parts (`modal-header`) stay with it.
    kept_modal: Option<NodeId>,
    /// The outermost code block.
    in_pre: Option<NodeId>,
}

/// Whether the `related` and the `social` blocks of a listing together hold enough of it to be
/// its sections.
#[derive(Clone, Copy)]
struct Shares {
    related: bool,
    social: bool,
}

impl Shares {
    fn hold(self, kind: &str) -> bool {
        match kind {
            "related" => self.related,
            "social" => self.social,
            _ => false,
        }
    }
}

/// What the cleanup found.
#[derive(Default)]
struct Cleanup {
    /// The elements to hide.
    found: Vec<NodeId>,
    /// Listing blocks whose fate waits for the shares of their kinds.
    deferred: Vec<(Start, &'static str)>,
    /// The visible text of the listing's outermost `related` and `social` blocks the walk met.
    related: u64,
    social: u64,
}

impl Cleanup {
    /// Walks `start.root`; `shares` once known, else listing blocks waiting for them are set
    /// aside.
    fn walk(&mut self, context: &Context<'_, '_>, start: Start, shares: Option<Shares>) {
        let Context { dom, facts, .. } = *context;
        let root = start.root;
        let (mut kept_comments, mut kept_modal, mut in_pre) =
            (start.kept_comments, start.kept_modal, start.in_pre);
        // The open blocks counted toward a kind, so that blocks inside them are not counted
        // again.
        let mut counted: Vec<(NodeId, &'static str)> = Vec::new();
        dom.walk(root, |step| {
            let id = match step {
                Step::Enter(id) => id,
                Step::Leave(id) => {
                    if in_pre == Some(id) {
                        in_pre = None;
                    }
                    if kept_comments == Some(id) {
                        kept_comments = None;
                    }
                    if kept_modal == Some(id) {
                        kept_modal = None;
                    }
                    if counted.last().is_some_and(|&(open, _)| open == id) {
                        counted.pop();
                    }
                    return false;
                }
            };
            let node = dom.node(id);
            if node.hidden {
                return false;
            }
            let NodeKind::Element(element) = &node.kind else {
                return !matches!(node.kind, NodeKind::Text(_));
            };
            // Code is kept as written: a highlighter's classes (`token comment`) name the
            // parts of the code, not boilerplate. Inside a code block only blocks beside the
            // code (a toolbar with the language and a copy button) are judged.
            match element.html_name().map(|name| &**name) {
                Some("code") => return false,
                Some("pre") => {
                    in_pre.get_or_insert(id);
                    return true;
                }
                _ if in_pre.is_some() && !is_block(element) => return false,
                _ => {}
            }
            if (id == root && !start.judged) || context.protected.contains(&id) {
                return true;
            }
            let rules = Rules {
                content: context.content,
                listing: context.listing,
                in_kept_comments: kept_comments.is_some(),
                in_kept_modal: kept_modal.is_some(),
                shares,
            };
            let (verdict, kind) = verdict(dom, facts, id, element, rules, context.groups);
            // A listing's `related` and `social` blocks add up, the outermost of each kind once.
            let kind = kind.filter(|&kind| {
                context.listing
                    && shares.is_none()
                    && matches!(kind, "related" | "social")
                    && !counted.iter().any(|&(_, open)| open == kind)
            });
            if let Some(kind) = kind {
                let text = u64::from(facts.text(id));
                if kind == "related" {
                    self.related += text;
                } else {
                    self.social += text;
                }
            }
            let descend = match verdict {
                Verdict::Remove => {
                    self.found.push(id);
                    false
                }
                Verdict::Deferred(waiting) => {
                    let start = Start {
                        root: id,
                        judged: false,
                        kept_comments,
                        kept_modal,
                        in_pre,
                    };
                    self.deferred.push((start, waiting));
                    false
                }
                Verdict::KeptComments => {
                    kept_comments.get_or_insert(id);
                    true
                }
                Verdict::KeptModal => {
                    kept_modal.get_or_insert(id);
                    true
                }
                Verdict::Keep => true,
            };
            if let Some(kind) = kind.filter(|_| descend) {
                counted.push((id, kind));
            }
            descend
        });
    }
}

/// Whether content made of `roots` is a listing: at least [`LISTING_LINK_PERCENT`] of its text
/// is link text.
pub(super) fn is_listing(facts: &Facts, roots: &[NodeId]) -> bool {
    let content: u64 = roots.iter().map(|&id| u64::from(facts.text(id))).sum();
    let link: u64 = roots.iter().map(|&id| u64::from(facts.get(id).link)).sum();
    link * 100 >= content * LISTING_LINK_PERCENT
}

/// What the rules see of the content around an element.
#[derive(Clone, Copy)]
struct Rules {
    /// The visible text of the whole selected content.
    content: u64,
    /// The content is a listing: its link-dense blocks stay.
    listing: bool,
    /// An enclosing comments container was kept, so the comments inside it stay.
    in_kept_comments: bool,
    /// An enclosing modal was kept, so its parts stay.
    in_kept_modal: bool,
    /// Whether a listing's `related` and `social` blocks hold enough of it, once known.
    shares: Option<Shares>,
}

enum Verdict {
    Keep,
    /// A comments container that stays: the comments inside it stay too.
    KeptComments,
    /// A modal that stays: its parts stay too.
    KeptModal,
    Remove,
    /// A listing block of this kind (`related` or `social`) that stays only if the blocks of
    /// its kind together hold enough of the listing, which the walk has yet to add up.
    Deferred(&'static str),
}

/// Whether an element inside the selected content stays: its boilerplate name, weighed against
/// how much of the content it (or its group of repeated items) holds; link-dense blocks; search
/// and sign-up forms; ads. Also the kind of boilerplate its names say it is.
fn verdict(
    dom: &Dom,
    facts: &Facts,
    id: NodeId,
    element: &Element,
    rules: Rules,
    groups: &Groups,
) -> (Verdict, Option<&'static str>) {
    let kind = groups.names.kind(id);
    (judge(dom, facts, id, element, rules, groups, kind), kind)
}

/// The verdict of [`verdict`], from the element's kind.
fn judge(
    dom: &Dom,
    facts: &Facts,
    id: NodeId,
    element: &Element,
    rules: Rules,
    groups: &Groups,
    kind: Option<&'static str>,
) -> Verdict {
    let counts = facts.get(id);
    let text = u64::from(counts.text);
    // Repeated items (a listing's cards, the comments of a discussion) are judged together:
    // what their class says matters less than how much of the content they hold.
    let together = groups.text(id, element).max(text);
    let name = element.html_name().map(|name| &**name);
    // A figure is self-contained content (an image, a chart, a quote with its caption) whatever
    // its class says; only an ad is not.
    if name == Some("figure") {
        return if is_ad(element, name) {
            Verdict::Remove
        } else {
            Verdict::Keep
        };
    }
    // Inside a modal kept, its parts (`modal-body`) are not modals of their own.
    let group = kind
        .filter(|&group| group != "modals" || !rules.in_kept_modal)
        .filter(|&group| match group {
            "ads" => counts.text < SHORT_AD_MAX_CHARS || has_long_ad_name(element),
            "social" => counts.text < SOCIAL_MAX_CHARS,
            _ => true,
        });
    match group {
        // Comments go only when separate main text outweighs them: on forums and Q&A pages
        // the posts are the content. The outermost comments container decides for all.
        Some("comments") if rules.in_kept_comments => return Verdict::Keep,
        Some("comments") if rules.content.saturating_sub(together) > together => {
            return Verdict::Remove;
        }
        Some("comments") => return Verdict::KeptComments,
        // A modal goes when it is a form to fill in (a review, a log-in); one with only text
        // can be the page's data (install instructions, a size chart). The outermost modal
        // decides for its parts.
        Some("modals")
            if together * 100 < rules.content * SHARE_GUARD_PERCENT && has_input(dom, id, true) =>
        {
            return Verdict::Remove;
        }
        Some("modals") => return Verdict::KeptModal,
        // Ads are never content, however many.
        Some("ads") if text * 100 < rules.content * SHARE_GUARD_PERCENT => return Verdict::Remove,
        // A breadcrumb trail ends with the current page as plain text, so it goes however few
        // links it has. A block with a heading is only named after it (`under-breadcrumbs`),
        // and one with the author or the date is the byline.
        Some("breadcrumbs")
            if is_block(element)
                && counts.text < BREADCRUMB_MAX_CHARS
                && text * 100 < rules.content * SHARE_GUARD_PERCENT
                && !has_heading(dom, id, false)
                && !has_byline(dom, id) =>
        {
            return Verdict::Remove;
        }
        Some("navigation" | "breadcrumbs")
            if u64::from(counts.link) * 100 < text * NAVIGATION_LINK_PERCENT => {}
        // On a listing every block points to other pages, so a name saying that a block does
        // (`related`, `trending`, `popular`) does not make it boilerplate there; promotions
        // still go. Other listing blocks named `related` or `social` stay when the blocks of
        // their kind together hold much of the listing: they are its sections.
        Some("related") if rules.listing && !names_only_a_promotion(element) => {}
        Some(kind @ ("related" | "social"))
            if rules.listing && together * 100 < rules.content * SHARE_GUARD_PERCENT =>
        {
            match rules.shares {
                None => return Verdict::Deferred(kind),
                Some(shares) if shares.hold(kind) => {}
                Some(_) => return Verdict::Remove,
            }
        }
        Some(_) if together * 100 < rules.content * SHARE_GUARD_PERCENT => return Verdict::Remove,
        _ => {}
    }
    let container = matches!(
        name,
        Some("ul" | "ol" | "dl" | "div" | "section" | "aside" | "header" | "footer" | "p" | "span")
    );
    let dense = container
        && !rules.listing
        && counts.links >= DENSE_MIN_LINKS
        && counts.link_density() > DENSE_DENSITY
        && counts.text < DENSE_MAX_CHARS
        && !has_heading(dom, id, true);
    let form = name == Some("form") && counts.text < FORM_MAX_CHARS && has_input(dom, id, false);
    if dense || form || is_ad(element, name) {
        Verdict::Remove
    } else {
        Verdict::Keep
    }
}

/// The visible text of groups of repeated elements inside the selected content: elements with
/// one class and one kind of boilerplate name, counted once for nested elements of the same
/// group, for groups of at least [`REPEATED_MIN`] elements. Built in one walk.
struct Groups<'dom> {
    /// Visible text, link text and the number of elements, by group.
    text: HashMap<GroupKey<'dom>, (u64, u64, u64)>,
    names: Names,
}

/// A group: its elements' class, and the kind of boilerplate their names say they are. Elements
/// that share a generic class but are of different kinds are not one group.
type GroupKey<'dom> = (&'dom str, &'static str);

impl<'dom> Groups<'dom> {
    fn of(dom: &'dom Dom, facts: &Facts, roots: &[NodeId]) -> Groups<'dom> {
        let mut totals: HashMap<GroupKey<'dom>, (usize, u64, u64)> = HashMap::new();
        let mut open: HashMap<GroupKey<'dom>, usize> = HashMap::new();
        let mut names = Names {
            named: vec![None; dom.len()],
            kinds: Vec::new(),
        };
        for &root in roots {
            dom.walk(root, |step| {
                let (id, entering) = match step {
                    Step::Enter(id) => (id, true),
                    Step::Leave(id) => (id, false),
                };
                let node = dom.node(id);
                if node.hidden {
                    return false;
                }
                let NodeKind::Element(element) = &node.kind else {
                    return entering && !matches!(node.kind, NodeKind::Text(_));
                };
                if entering {
                    names.read(id, element);
                }
                let Some(key) = names.key(id, element) else {
                    return entering;
                };
                let depth = open.entry(key).or_insert(0);
                if entering {
                    if *depth == 0 {
                        let total = totals.entry(key).or_insert((0, 0, 0));
                        let counts = facts.get(id);
                        total.0 += 1;
                        total.1 += u64::from(counts.text);
                        total.2 += u64::from(counts.link);
                    }
                    *depth += 1;
                } else {
                    *depth = depth.saturating_sub(1);
                }
                entering
            });
        }
        let text = totals
            .into_iter()
            .filter(|(_, (count, _, _))| *count >= REPEATED_MIN)
            .map(|(key, (count, text, link))| (key, (text, link, count as u64)))
            .collect();
        Groups { text, names }
    }

    /// The visible text of the element's group; 0 when the element has none, or when the
    /// group is almost all links in short items (menus, recommendations).
    fn text(&self, id: NodeId, element: &Element) -> u64 {
        match self
            .names
            .key(id, element)
            .and_then(|key| self.text.get(&key))
        {
            Some(&(text, link, count))
                if link * 100 <= text * GROUP_LINK_PERCENT || text >= count * CARD_CHARS =>
            {
                text
            }
            _ => 0,
        }
    }
}

/// What the names of the elements say, read once for each element.
struct Names {
    /// By the element's place in the page: small, as every node has a place.
    named: Vec<Option<Named>>,
    /// The kinds of boilerplate found, each once.
    kinds: Vec<&'static str>,
}

/// What the names of an element that has a boilerplate name say.
#[derive(Clone, Copy)]
struct Named {
    /// The place of its kind in [`Names::kinds`].
    kind: u8,
    /// Whether it can be one of a group of repeated items.
    repeats: bool,
}

impl Names {
    fn read(&mut self, id: NodeId, element: &Element) {
        let tokens = tokens::of_element(element);
        let Some(kind) = group(element, &tokens) else {
            return;
        };
        let place = self.kinds.iter().position(|&known| known == kind);
        let place = place.unwrap_or_else(|| {
            self.kinds.push(kind);
            self.kinds.len() - 1
        });
        // A component's own footer, header or toolbar is chrome however often it repeats.
        let repeats = element
            .attr("class")
            .is_some_and(|class| !class.trim().is_empty())
            && !UNGROUPED_TOKENS
                .iter()
                .any(|word| tokens::has(&tokens, word));
        if let (Some(named), Ok(kind)) = (self.named.get_mut(id.index()), u8::try_from(place)) {
            *named = Some(Named { kind, repeats });
        }
    }

    fn get(&self, id: NodeId) -> Option<Named> {
        self.named.get(id.index()).copied().flatten()
    }

    /// The kind of boilerplate the element's names say it is.
    fn kind(&self, id: NodeId) -> Option<&'static str> {
        self.kinds.get(usize::from(self.get(id)?.kind)).copied()
    }

    /// The group of the element, if it can be one of repeated items.
    fn key<'dom>(&self, id: NodeId, element: &'dom Element) -> Option<GroupKey<'dom>> {
        self.get(id).filter(|named| named.repeats)?;
        Some((element.attr("class")?, self.kind(id)?))
    }
}

/// The kind of boilerplate an element's names say it is: a group of
/// [`patterns::NEGATIVE_TOKENS`], or else a modal (a block named so).
fn group(element: &Element, tokens: &[&str]) -> Option<&'static str> {
    tokens::negative_group(tokens)
        .or_else(|| (is_block(element) && tokens::is_modal(element)).then_some("modals"))
}

/// Whether an element is a block that can be a breadcrumb trail or a modal: an inline element
/// named after one (a link that opens a modal, the last item of a trail written in a paragraph)
/// is part of the text around it.
fn is_block(element: &Element) -> bool {
    matches!(
        element.html_name().map(|name| &**name),
        Some("div" | "section" | "aside" | "article" | "form" | "ul" | "ol" | "li" | "p")
    )
}

/// Whether a subtree has a heading, or with `in_link_only`, a heading inside a link: cards whose
/// link is a headline are content, not a menu (a column of links under its own heading is still
/// a menu).
fn has_heading(dom: &Dom, id: NodeId, in_link_only: bool) -> bool {
    let (mut found, mut in_link, mut visited) = (false, 0usize, 0usize);
    dom.walk(id, |step| {
        let (at, entering) = match step {
            Step::Enter(at) => (at, true),
            Step::Leave(at) => (at, false),
        };
        let name = dom
            .element(at)
            .and_then(Element::html_name)
            .map(|name| &**name);
        if !entering {
            if name == Some("a") {
                in_link = in_link.saturating_sub(1);
            }
            return false;
        }
        visited += 1;
        if found || visited > HEADING_SEARCH_NODES {
            return false;
        }
        match name {
            Some("a") => in_link += 1,
            Some("h1" | "h2" | "h3" | "h4" | "h5" | "h6") if in_link > 0 || !in_link_only => {
                found = true;
            }
            _ => {}
        }
        !found
    });
    found
}

/// Whether a subtree holds an author's name or a date: a `<time>`, or an element with a
/// [`patterns::BYLINE_TOKENS`] name, within the first [`HEADING_SEARCH_NODES`] nodes.
fn has_byline(dom: &Dom, id: NodeId) -> bool {
    let (mut found, mut visited) = (false, 0usize);
    dom.walk(id, |step| {
        let Step::Enter(at) = step else {
            return false;
        };
        visited += 1;
        if found || visited > HEADING_SEARCH_NODES {
            return false;
        }
        if let Some(element) = dom.element(at) {
            found = element.html_name().is_some_and(|name| &**name == "time")
                || tokens::of_element(element)
                    .iter()
                    .any(|token| tokens::is_one_of(token, &patterns::BYLINE_TOKENS));
        }
        !found
    });
    found
}

/// Whether `id` or one of its ancestors is a comments container. `known` holds the answers so
/// far, so that many elements deep in one place cost one climb.
fn in_comments(dom: &Dom, id: NodeId, known: &mut HashMap<NodeId, bool>) -> bool {
    let mut climbed = Vec::new();
    let mut at = Some(id);
    let mut found = false;
    while let Some(current) = at {
        if let Some(&answer) = known.get(&current) {
            found = answer;
            break;
        }
        climbed.push(current);
        if dom.element(current).is_some_and(|element| {
            tokens::negative_group(&tokens::of_element(element)) == Some("comments")
        }) {
            found = true;
            break;
        }
        at = dom.node(current).parent;
    }
    known.extend(climbed.into_iter().map(|id| (id, found)));
    found
}

/// Whether a subtree has a field to fill in: a search box, an e-mail field, and with `choices`,
/// also a checkbox or a radio button. A field the page hides (a spam trap, a value a script
/// fills in, a stand-in behind a custom list box marked `aria-hidden`) is none.
fn has_input(dom: &Dom, root: NodeId, choices: bool) -> bool {
    let mut found = false;
    dom.walk(root, |step| {
        let Step::Enter(id) = step else {
            return false;
        };
        let Some(element) = dom.element(id) else {
            return !found;
        };
        // A field the page hides inside the block (the block itself may be hidden until it
        // opens). Not one this pass hid as boilerplate, such as a search form.
        let aria_hidden = element
            .attr("aria-hidden")
            .is_some_and(|value| value.trim().eq_ignore_ascii_case("true"));
        if id != root && (hidden_by_page(element) || aria_hidden) {
            return false;
        }
        found |= match element.html_name().map(|name| &**name) {
            Some("select" | "textarea") => true,
            Some("input") => !element.attr("type").is_some_and(|kind| {
                let kind = kind.trim();
                let choice = ["checkbox", "radio"]
                    .iter()
                    .any(|other| kind.eq_ignore_ascii_case(other));
                (choice && !choices)
                    || ["hidden", "submit", "button", "image", "reset"]
                        .iter()
                        .any(|other| kind.eq_ignore_ascii_case(other))
            }),
            _ => false,
        };
        !found
    });
    found
}

/// Whether an element is named with an ad token other than the short ones, which mark an ad at
/// any size (`advert`, `sponsored`).
fn has_long_ad_name(element: &Element) -> bool {
    let ads = patterns::NEGATIVE_TOKENS
        .iter()
        .find(|(group, _)| *group == "ads")
        .map_or(&[][..], |(_, words)| *words);
    tokens::of_element(element).iter().any(|token| {
        tokens::is_one_of(token, ads) && !tokens::is_one_of(token, &patterns::SHORT_AD_TOKENS)
    })
}

/// Whether the `related` name of an element is only a promotion's (`promo-banner`): no other
/// word of the group, and not `more stories`.
fn names_only_a_promotion(element: &Element) -> bool {
    let tokens = tokens::of_element(element);
    let has = |word: &str| tokens::has(&tokens, word);
    let related = patterns::NEGATIVE_TOKENS
        .iter()
        .find(|(group, _)| *group == "related")
        .map_or(&[][..], |(_, words)| *words);
    !related
        .iter()
        .any(|&word| !patterns::PROMOTION_TOKENS.contains(&word) && has(word))
        && !(has("more") && has("stories"))
}

/// Ad markers: `data-ad` attributes, AdSense's `ins.adsbygoogle`, frames from ad servers.
fn is_ad(element: &Element, name: Option<&str>) -> bool {
    let marked = element.attrs.iter().any(|attr| {
        let attr = &*attr.name.local;
        attr == "data-ad" || attr.starts_with("data-ad-") || attr.starts_with("data-ads")
    });
    let adsense = name == Some("ins")
        && element
            .attr("class")
            .is_some_and(|class| class.split_ascii_whitespace().any(|c| c == "adsbygoogle"));
    let ad_frame = name == Some("iframe")
        && element.attr("src").is_some_and(|src| {
            let host = src
                .split_once("//")
                .map_or(src, |(_, rest)| rest)
                .split(['/', '?', '#', ':'])
                .next()
                .unwrap_or_default()
                .to_ascii_lowercase();
            patterns::AD_HOSTS
                .iter()
                .any(|ad| host == *ad || host.ends_with(&format!(".{ad}")))
        });
    marked || adsense || ad_frame
}
