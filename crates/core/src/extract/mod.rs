//! `llm` mode: what it leaves out besides what no browser shows. Content hidden from assistive
//! technology, and boilerplate that is never a page's main content: navigation, page headers
//! and footers, complementary asides, landmark roles, screen-reader-only text and cookie
//! banners. Judged from the markup alone; nothing site-specific.

mod aria_hidden;
mod clean;
mod facts;
mod patterns;
mod select;
mod tokens;

use std::collections::{HashMap, HashSet};

use html5ever::LocalName;

use crate::dom::{Dom, Element, NodeId, NodeKind, Step};
use crate::markdown::Hidden;

use facts::Facts;
use tokens::Tokens;

/// What main-content selection did, so that it can be undone.
pub(crate) struct Extraction {
    /// What selection hid.
    selected: Vec<NodeId>,
    /// A safeguard kept the whole page.
    pub(crate) fallback: bool,
    /// Whether the page shows text after boilerplate removal.
    pub(crate) has_text: bool,
}

impl Extraction {
    /// Shows again what selection hid: the safeguard for an empty result.
    pub(crate) fn undo(&mut self, dom: &mut Dom) {
        for &id in &self.selected {
            dom.unhide(id);
        }
        self.selected.clear();
        self.fallback = true;
    }
}

/// Hides what `llm` mode leaves out: boilerplate, then everything outside the main content.
/// `hidden` holds what the visibility rules found: what a reader can open, `aria-hidden`
/// subtrees, open dialogs and elements the stylesheets hide.
pub(crate) fn extract(dom: &mut Dom, hidden: &Hidden) -> Extraction {
    let (protected, panels) = hide_boilerplate(dom, hidden);
    let mut facts = Facts::new(dom);
    let selection = select::select(dom, &facts);
    let mut selected = select::hide_outside(dom, &selection);
    // What is kept: the selection, or the whole page.
    let whole = [NodeId::DOCUMENT];
    let whole_page = selection.kept.is_empty();
    let (roots, listing) = if whole_page {
        (whole.to_vec(), clean::is_listing(&facts, &whole))
    } else {
        // The opening is cleaned with the content, but whether the content is a listing is
        // the content's own.
        let listing = clean::is_listing(&facts, &selection.kept);
        let mut roots = selection.kept.clone();
        roots.extend(selection.lead.iter().copied());
        (roots, listing)
    };
    let content = |facts: &Facts| roots.iter().map(|&id| u64::from(facts.text(id))).sum();
    // Soft removal inside it, but not in a whole page that no safeguard kept: it had nothing to
    // choose from, so it is all content.
    let cleaned = if whole_page && !selection.fallback {
        &[]
    } else {
        roots.as_slice()
    };
    let soft = clean::soft_boilerplate(
        dom,
        &facts,
        cleaned,
        false,
        content(&facts),
        listing,
        &protected,
    );
    for &id in &soft {
        dom.hide(id);
    }
    selected.extend(soft);
    // The panels join the content they are in: what the page shows decided what it is.
    let (shown, outside) = aria_hidden::show_inside(dom, &roots, panels);
    selected.extend(outside);
    if !shown.is_empty() {
        facts = Facts::new(dom);
        let soft = clean::soft_boilerplate(
            dom,
            &facts,
            &shown,
            true,
            content(&facts),
            listing,
            &protected,
        );
        for &id in &soft {
            dom.hide(id);
        }
        selected.extend(soft);
    }
    for id in aria_hidden::titles(dom, &facts, &roots, &hidden.controls) {
        dom.show(id);
    }
    Extraction {
        selected,
        fallback: selection.fallback,
        has_text: facts.text(NodeId::DOCUMENT) > 0,
    }
}

/// Hides the boilerplate: what `llm` mode always drops, and the elements that are never main
/// content. Returns the protected main content and its ancestors, and the panels, hidden too,
/// that a reader can turn to.
fn hide_boilerplate(dom: &mut Dom, hidden: &Hidden) -> (HashSet<NodeId>, Vec<NodeId>) {
    let inside = subtrees(dom, &hidden.opened);
    let (later, marked): (Vec<_>, Vec<_>) =
        (hidden.marked.iter().copied()).partition(|id| inside.contains(id));
    let facts = Facts::new(dom);
    let total = u64::from(facts.text(NodeId::DOCUMENT));
    let (mut hide, mut panels) = aria_hidden::removed(dom, &facts, &marked, &hidden.controlled);
    // What the stylesheets hide, unless it is most of the page: a page that a script shows
    // once loaded hides its whole content this way.
    hide.extend(
        hidden
            .styled
            .iter()
            .copied()
            .filter(|&id| u64::from(facts.text(id)) * 2 < total),
    );
    let (chosen, protected) = protected(dom);
    let removed = boilerplate(
        dom,
        &facts,
        chosen,
        &with_landmarks(dom, &protected, &panels),
    );
    hide.extend(consent_panels(dom, &facts, &removed, &protected));
    hide.extend(removed);
    for &id in &hide {
        dom.hide(id);
    }
    if !hidden.opened.is_empty() {
        // What the page hides and a reader can open is judged by the same rules, but after all of
        // this: it decides nothing about what the page shows.
        for &id in &hidden.opened {
            dom.unhide(id);
        }
        let facts = Facts::new(dom);
        let (mut hide, more) = aria_hidden::removed(dom, &facts, &later, &hidden.controlled);
        panels.extend(more);
        let (opened, other): (Vec<_>, Vec<_>) =
            (hidden.opened.iter().copied()).partition(|&id| aria_hidden::is_panel(dom, &facts, id));
        panels.extend(opened);
        hide.extend(other);
        let removed = boilerplate(
            dom,
            &facts,
            chosen,
            &with_landmarks(dom, &protected, &panels),
        );
        hide.extend(removed.into_iter().filter(|id| inside.contains(id)));
        for &id in &hide {
            dom.hide(id);
        }
    }
    // What another rule removes is no panel.
    panels.retain(|&id| !dom.node(id).hidden);
    for &id in &panels {
        dom.hide(id);
    }
    (protected, panels)
}

/// The nodes of the subtrees of `roots`, themselves included.
fn subtrees(dom: &Dom, roots: &[NodeId]) -> HashSet<NodeId> {
    let mut inside = HashSet::new();
    for &root in roots {
        dom.walk(
            root,
            |step| matches!(step, Step::Enter(id) if inside.insert(id)),
        );
    }
    inside
}

/// What [`boilerplate`] never takes: the protected main content, and the panels whose role says
/// that they are the page's header or footer. No control opens those: the role is a mistake.
fn with_landmarks(dom: &Dom, protected: &HashSet<NodeId>, panels: &[NodeId]) -> HashSet<NodeId> {
    let landmarks = panels.iter().copied().filter(|&id| {
        let role = dom.element(id).and_then(role);
        role.is_some_and(|role| matches!(role.as_str(), "banner" | "contentinfo"))
    });
    protected.iter().copied().chain(landmarks).collect()
}

/// How many levels above a cookie switch its consent panel may start.
const PANEL_LEVELS: usize = 6;

/// The most text a consent panel holds for each of its switches: the name and description of
/// one kind of cookie, not an article's paragraphs.
const PANEL_TEXT_PER_SWITCH: u64 = 1_500;

/// Consent panels: the smallest element within [`PANEL_LEVELS`] above three or more cookie
/// switches (cookie-named elements that hold a checkbox and no text, which the cookie rule
/// removes) that is not the page, the protected main content or half of the page's text, and
/// holds at most [`PANEL_TEXT_PER_SWITCH`] characters per switch. The switches alone go with
/// the cookie rule; the panel's descriptions of each kind of cookie read like prose and can
/// outscore the page's content.
fn consent_panels(
    dom: &Dom,
    facts: &Facts,
    removed: &[NodeId],
    protected: &HashSet<NodeId>,
) -> Vec<NodeId> {
    let switches: Vec<NodeId> = removed
        .iter()
        .copied()
        .filter(|&id| {
            facts.text(id) == 0
                && facts.get(id).checkboxes > 0
                && dom.element(id).is_some_and(cookie_named)
        })
        .collect();
    if switches.len() < 3 {
        return Vec::new();
    }
    let ancestors = |id: NodeId| {
        std::iter::successors(dom.node(id).parent, |&at| dom.node(at).parent).take(PANEL_LEVELS)
    };
    let mut counts: HashMap<NodeId, u64> = HashMap::new();
    for &switch in &switches {
        for ancestor in ancestors(switch) {
            *counts.entry(ancestor).or_default() += 1;
        }
    }
    let total = u64::from(facts.text(NodeId::DOCUMENT));
    let (mut panels, mut seen) = (Vec::new(), HashSet::new());
    for &switch in &switches {
        let Some((panel, held)) = ancestors(switch)
            .map(|id| (id, counts.get(&id).copied().unwrap_or_default()))
            .find(|&(_, held)| held >= 3)
        else {
            continue;
        };
        let text = u64::from(facts.text(panel));
        if panel != NodeId::DOCUMENT
            && !select::is_page_root(dom, panel)
            && !protected.contains(&panel)
            && text * 2 < total
            && text <= held * PANEL_TEXT_PER_SWITCH
            && seen.insert(panel)
        {
            panels.push(panel);
        }
    }
    panels
}

/// Whether an element's class marks text meant only for screen readers.
fn screen_reader_only(element: &Element) -> bool {
    element
        .attr("class")
        .unwrap_or_default()
        .split_ascii_whitespace()
        .any(|class| {
            patterns::SCREEN_READER_CLASSES
                .iter()
                .any(|known| class.eq_ignore_ascii_case(known))
        })
}

/// The protection rule: the only visible `main` (or `role="main"`) element, else the only
/// visible `article`; returned with its ancestors, which nothing here removes.
fn protected(dom: &Dom) -> (Option<NodeId>, HashSet<NodeId>) {
    let (mut mains, mut articles) = (Vec::new(), Vec::new());
    dom.walk(NodeId::DOCUMENT, |step| {
        let Step::Enter(id) = step else {
            return false;
        };
        let node = dom.node(id);
        if node.hidden {
            return false;
        }
        if let NodeKind::Element(element) = &node.kind {
            let name = element.html_name().map(|name| &**name);
            if name == Some("main") || role(element).as_deref() == Some("main") {
                mains.push(id);
            } else if name == Some("article") {
                articles.push(id);
            }
        }
        true
    });
    select::outermost(dom, &mut mains);
    select::outermost(dom, &mut articles);
    let chosen = match (mains.as_slice(), articles.as_slice()) {
        ([only], _) | ([], [only]) => Some(*only),
        _ => None,
    };
    let mut protected = HashSet::new();
    let mut at = chosen;
    while let Some(id) = at {
        protected.insert(id);
        at = dom.node(id).parent;
    }
    (chosen, protected)
}

/// The elements that are never main content, outermost first; none of them is
/// protected, and nothing inside an element found is looked at.
fn boilerplate(
    dom: &Dom,
    facts: &Facts,
    chosen: Option<NodeId>,
    protected: &HashSet<NodeId>,
) -> Vec<NodeId> {
    // How many open ancestors are sectioning elements that make a `header`, `footer` or
    // `aside` belong to them rather than to the page; and whether the walk is inside the
    // protected main content.
    let (mut sectioning, mut sectioning_or_main) = (0usize, 0usize);
    let mut in_chosen = false;
    let mut found = Vec::new();
    dom.walk(NodeId::DOCUMENT, |step| {
        let (id, entering) = match step {
            Step::Enter(id) => (id, true),
            Step::Leave(id) => (id, false),
        };
        let node = dom.node(id);
        let Some(element) = dom.element(id) else {
            return entering && !node.hidden;
        };
        let name = element.html_name().map(|name| &**name);
        let (section, owner) = match name {
            Some("article" | "aside" | "nav" | "section") => (true, true),
            Some("main") => (false, true),
            _ => (false, false),
        };
        let is_chosen = chosen == Some(id);
        if !entering {
            sectioning -= usize::from(section);
            sectioning_or_main -= usize::from(owner);
            in_chosen &= !is_chosen;
            return false;
        }
        if node.hidden {
            // Left without a matching count: undo it on leave.
            sectioning += usize::from(section);
            sectioning_or_main += usize::from(owner);
            return false;
        }
        let remove = !protected.contains(&id)
            && is_boilerplate(element, name, sectioning, sectioning_or_main, || {
                (facts.has_control(id) && !facts.is_checklist(id))
                    || (chosen.is_some() && !in_chosen)
            });
        sectioning += usize::from(section);
        sectioning_or_main += usize::from(owner);
        in_chosen |= is_chosen;
        if remove {
            found.push(id);
        }
        !remove
    });
    found
}

/// Whether an `id` or class name is a consent manager's: it starts with its name, as a word of
/// its own (`truste-banner`, `CybotCookiebotDialog`, but not `trusted-by`).
fn names_consent_manager(name: &str) -> bool {
    patterns::CONSENT_MANAGER_PREFIXES.iter().any(|prefix| {
        name.get(..prefix.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(prefix))
            && ends_a_word(name, prefix.len())
    })
}

/// Whether a word of `name` ends at the byte `end`: no letter follows, or a capital after a small
/// one.
fn ends_a_word(name: &str, end: usize) -> bool {
    let bytes = name.as_bytes();
    let before = end.checked_sub(1).and_then(|at| bytes.get(at));
    bytes.get(end).is_none_or(|next| {
        !next.is_ascii_alphabetic()
            || (next.is_ascii_uppercase() && before.is_some_and(u8::is_ascii_lowercase))
    })
}

/// Whether an element is never main content. `sectioning` counts the open `article`,
/// `aside`, `nav` and `section` ancestors, `sectioning_or_main` those and `main`.
/// `cookie_banner` says whether a cookie-named element acts as a banner: it holds a control
/// (other than a checklist's checkboxes), or lies outside the protected main content.
fn is_boilerplate(
    element: &Element,
    name: Option<&str>,
    sectioning: usize,
    sectioning_or_main: usize,
    cookie_banner: impl FnOnce() -> bool,
) -> bool {
    let named = element.attr("aria-label").is_some() || element.attr("aria-labelledby").is_some();
    let by_name = match name {
        Some(name) if patterns::REMOVED_ELEMENTS.contains(&name) => true,
        Some("aside") => sectioning == 0 || named,
        Some("header" | "footer") => sectioning_or_main == 0,
        _ => false,
    };
    if by_name || role(element).is_some_and(|role| patterns::REMOVED_ROLES.contains(&role.as_str()))
    {
        return true;
    }
    let classes = element.attr("class").unwrap_or_default();
    if screen_reader_only(element) {
        return true;
    }
    let id = element.attr("id").unwrap_or_default();
    let consent_manager = |value: &str| value.split_ascii_whitespace().any(names_consent_manager);
    if consent_manager(classes) || consent_manager(id) {
        return true;
    }
    cookie_named(element) && cookie_banner()
}

/// Whether an element's naming classes or `id` name cookies or consent.
fn cookie_named(element: &Element) -> bool {
    tokens::naming_classes(element)
        .flat_map(Tokens::of)
        .chain(Tokens::of(element.attr("id").unwrap_or_default()))
        .any(|token| tokens::is_one_of(token, &patterns::COOKIE_TOKENS))
}

/// The element's role: the first word of its `role` attribute, lowercased.
fn role(element: &Element) -> Option<String> {
    element
        .attr("role")?
        .split_ascii_whitespace()
        .next()
        .map(str::to_ascii_lowercase)
}

/// Whether an element is a form control, which a cookie banner has and a recipe does not.
fn is_control(name: &LocalName) -> bool {
    matches!(&**name, "button" | "input" | "select" | "textarea")
}

/// Whether a control is a checkbox (`<input type="checkbox">`).
fn is_checkbox(element: &Element) -> bool {
    element.html_name().is_some_and(|name| &**name == "input")
        && element
            .attr("type")
            .is_some_and(|kind| kind.trim().eq_ignore_ascii_case("checkbox"))
}

#[cfg(test)]
mod tests {
    use crate::{Mode, Options, convert};

    fn llm(html: &str) -> String {
        convert(html, &Options::new().with_mode(Mode::Llm))
            .map(|c| c.markdown().to_owned())
            .unwrap_or_default()
    }

    #[test]
    fn a_page_whose_selection_shows_nothing_falls_back_to_the_whole_page() {
        // Its only text is a control that `llm` mode drops: the selection is undone, the page
        // is converted whole, and the warning says so.
        let conversion = convert(
            "<body><form><button>Log in</button></form></body>",
            &Options::new().with_mode(Mode::Llm),
        )
        .expect("converts");
        assert_eq!(conversion.markdown(), "");
        assert!(
            conversion
                .warnings()
                .iter()
                .any(|warning| warning.code() == crate::WarningCode::ExtractionFallback),
            "{:?}",
            conversion.warnings()
        );
    }

    #[test]
    fn a_consent_managers_name_ends_where_the_word_does() {
        for name in [
            "onetrust-banner-sdk",
            "OneTrust",
            "CybotCookiebotDialog",
            "didomi-host",
            "truste_overlay",
            "trustecm",
            "qc-cmp2-container",
        ] {
            assert!(super::names_consent_manager(name), "{name}");
        }
        for name in [
            "trusted-by",
            "trustees",
            "TRUSTEDBY",
            "trustedSource",
            "trust",
            "",
        ] {
            assert!(!super::names_consent_manager(name), "{name}");
        }
    }

    #[test]
    fn a_visual_copy_of_a_label_or_screen_reader_text_stays() {
        // The copy agrees with the label when one holds the other and the shorter is at least
        // half the longer, however deep its text is; with a screen-reader twin, when at least
        // four in five of the shorter one's words are in the other.
        let deep = |text: &str| format!("{}{text}{}", "<span>".repeat(8), "</span>".repeat(8));
        let html = format!(
            r#"<main><h2 aria-label="Title"><span aria-hidden="true">{}</span></h2>{ARTICLE}<p><a href="/c"><span class="sr-only">Museum: 4 comments</span><span aria-hidden="true">Museum 4</span></a></p><p><a href="/d"><span class="sr-only">Museum: 5 comments</span><span aria-hidden="true">Gallery hours today</span></a></p></main>"#,
            deep("Title")
        );
        let out = llm(&html);
        assert!(out.contains("## Title"), "{out}");
        assert!(out.contains("Museum 4"), "{out}");
        assert!(!out.contains("comments"), "{out}");
        assert!(!out.contains("hours today"), "{out}");
    }

    #[test]
    fn a_cookie_notice_outside_the_only_main_or_article_goes_without_a_control() {
        for content in ["main", "article"] {
            let html = format!(
                r#"<body><div class="cookie-notice"><p>We use cookies to improve your experience on this site.</p></div><{content}><h1>Museum</h1>{ARTICLE}</{content}></body>"#
            );
            let out = llm(&html);
            assert!(
                out.contains("Curators spent four years"),
                "{content}: {out}"
            );
            assert!(!out.contains("We use cookies"), "{content}: {out}");
        }
    }

    #[test]
    fn the_only_main_or_article_stays_inside_an_element_that_is_never_content() {
        for content in ["main", "article"] {
            let html = format!(
                r#"<body><aside><{content}><h1>Museum</h1>{ARTICLE}</{content}></aside></body>"#
            );
            let out = llm(&html);
            assert!(
                out.contains("Curators spent four years"),
                "{content}: {out}"
            );
        }
    }

    #[test]
    fn repeated_short_links_named_as_boilerplate_go_however_much_they_hold() {
        // Together they hold a third of the content, but as a group of short link items they
        // are a menu, so each is judged alone.
        let items: String = (0..6)
            .map(|i| format!(r#"<div class="related-link"><a href="/r/{i}">Another story number {i} from the museum</a></div>"#))
            .collect();
        let out = llm(&format!("<main><h1>Museum</h1>{ARTICLE}{items}</main>"));
        assert!(out.contains("Curators spent four years"), "{out}");
        assert!(!out.contains("Another story"), "{out}");
    }

    #[test]
    fn comments_kept_as_the_content_keep_their_parts() {
        let posts: String = (0..3)
            .map(|i| format!("<div class=\"post\"><p>Post {i}: the museum opens its new wing on Saturday, with three galleries of early photographs, a reading room and a café overlooking the river.</p></div>"))
            .collect();
        let html = format!(
            r#"<main><h1>Thread</h1><div id="comments">{posts}<div class="comment-count">Twelve replies so far</div></div></main>"#
        );
        let out = llm(&html);
        assert!(out.contains("Post 2:"), "{out}");
        assert!(out.contains("Twelve replies so far"), "{out}");
    }

    #[test]
    fn a_block_named_related_that_holds_much_of_an_article_stays() {
        let html = format!(
            r#"<main><h1>Museum</h1>{ARTICLE}<div class="related-stories"><p>The library next door extends its opening hours through the summer, with evening lectures, a children's corner and a new café on the ground floor, and its reading rooms stay open on Sundays.</p><p>Its archive of maps and city plans, closed for two years, opens to visitors again in the autumn, the city said.</p></div></main>"#
        );
        let out = llm(&html);
        assert!(out.contains("The library next door"), "{out}");
    }

    #[test]
    fn link_cards_with_a_headline_inside_the_link_stay() {
        let cards: String = [
            "Museum opens a new wing",
            "Gallery reopens",
            "Library extends its hours",
        ]
        .iter()
        .enumerate()
        .map(|(i, title)| format!(r#"<a href="/c/{i}"><span>News</span><h3>{title}</h3></a>"#))
        .collect();
        let out = llm(&format!(
            "<main><h1>Museum</h1>{ARTICLE}<div>{cards}</div></main>"
        ));
        assert!(out.contains("Library extends its hours"), "{out}");
    }

    #[test]
    fn a_listing_keeps_a_small_block_named_related_but_not_a_promotion() {
        // `promo-stories` names a promotion: only `more` with `stories` names more content.
        let html = format!(
            r#"<main><h1>News</h1>{}<div class="related"><a href="/r/1">Related: the city budget</a> <a href="/r/2">Related: the new bridge</a></div><div class="promo-stories"><a href="/p/1">Subscribe to read more</a></div></main>"#,
            teasers("news", 12)
        );
        let out = llm(&html);
        assert!(out.contains("news story number 11"), "{out}");
        assert!(out.contains("Related: the new bridge"), "{out}");
        assert!(!out.contains("Subscribe to read more"), "{out}");
    }

    /// Sentences of one story, each a paragraph of 100 to 199 characters without commas.
    const SENTENCES: [&str; 5] = [
        "The museum opens its new wing on Saturday with three galleries of early photographs and a reading room over the river.",
        "Curators spent four years restoring the prints and many of them have never been shown in public before this autumn.",
        "Admission to the new galleries is included in the regular ticket and members can book evening visits all summer long.",
        "The library next door extends its opening hours through the summer with evening lectures and a new corner for children.",
        "Its archive of maps and city plans closed for two years opens to visitors again in the autumn as the city has said.",
    ];

    /// The first `count` sentences, each in a `tag` element.
    fn sentences(count: usize, tag: &str) -> String {
        SENTENCES
            .iter()
            .take(count)
            .map(|sentence| format!("<{tag}>{sentence}</{tag}>"))
            .collect()
    }

    /// The `llm` Markdown and whether the selection fell back to the whole page.
    fn llm_and_fallback(html: &str) -> (String, bool) {
        let conversion = convert(html, &Options::new().with_mode(Mode::Llm)).expect("converts");
        let fallback = conversion
            .warnings()
            .iter()
            .any(|warning| warning.code() == crate::WarningCode::ExtractionFallback);
        (conversion.into_markdown(), fallback)
    }

    #[test]
    fn an_opening_without_text_is_not_part_of_the_lead() {
        let html = format!(
            r#"<body><div class="top"><h1>Museum</h1></div><img src="/hero.jpg" alt="The new wing"><div class="content">{}</div></body>"#,
            sentences(3, "p")
        );
        let out = llm(&html);
        assert!(out.contains("# Museum"), "{out}");
        assert!(!out.contains("The new wing"), "{out}");
    }

    #[test]
    fn a_data_table_beside_the_content_holding_as_much_text_keeps_the_whole_page() {
        let rows: String = (0..8)
            .map(|i| {
                format!(
                    "<tr><td>Gallery {i}</td><td>{} visitors on the opening day</td></tr>",
                    100 + i * 7
                )
            })
            .collect();
        let html = format!(
            "<body><article><h1>Report</h1>{}</article><table><tr><th>Room</th><th>Visitors</th></tr>{rows}</table></body>",
            sentences(3, "p")
        );
        let (out, fallback) = llm_and_fallback(&html);
        assert!(out.contains("| Gallery 7 |"), "{out}");
        assert!(fallback, "{out}");
    }

    #[test]
    fn a_dominant_article_holding_the_h1_is_the_content_beside_other_headings() {
        let html = format!(
            r#"<body><main><article><h1>Museum</h1>{}</article><div class="more"><h2>Elsewhere</h2>{}</div></main></body>"#,
            sentences(3, "p"),
            format_args!("<p>{}</p>", SENTENCES[3])
        );
        let out = llm(&html);
        assert!(out.contains("Curators spent four years"), "{out}");
        assert!(!out.contains("Elsewhere"), "{out}");
    }

    #[test]
    fn three_paragraphs_outscore_one_with_a_few_commas() {
        // One paragraph scores one point per comma, and each paragraph two points of its own.
        let html = format!(
            r#"<body><div class="x"><div class="a"><p>The wing, with its galleries, reading room, café, shop and garden, opens on Saturday after four years of work.</p></div></div><div class="y"><div class="b">{}</div></div></body>"#,
            sentences(3, "p")
        );
        let (out, fallback) = llm_and_fallback(&html);
        assert!(out.contains("Curators spent four years"), "{out}");
        assert!(!out.contains("The wing, with its galleries"), "{out}");
        assert!(!fallback, "{out}");
    }

    #[test]
    fn content_spanning_several_close_candidates_is_their_common_ancestor() {
        let sections: String = (0..4)
            .map(|i| {
                format!(
                    r#"<div class="s{i}"><div class="c{i}">{}</div></div>"#,
                    sentences(3, "p")
                )
            })
            .collect();
        let html = format!(
            r#"<body><section class="wrap"><ul><li>Opening hours: ten to six</li><li>Tickets: twelve euros</li></ul>{sections}</section></body>"#
        );
        let (out, fallback) = llm_and_fallback(&html);
        assert!(out.contains("Tickets: twelve euros"), "{out}");
        assert_eq!(out.matches("Curators spent four years").count(), 4, "{out}");
        assert!(!fallback, "{out}");
    }

    #[test]
    fn a_sibling_with_the_classes_of_the_content_belongs_to_it() {
        let html = format!(
            r#"<body><div class="section">{}</div><div class="section"><p>A short closing section of the story.</p></div><div class="note"><p>A note that is not part of it at all.</p></div></body>"#,
            sentences(5, "p")
        );
        let out = llm(&html);
        assert!(out.contains("A short closing section"), "{out}");
        assert!(!out.contains("A note that is not part"), "{out}");
    }

    #[test]
    fn divs_of_text_without_paragraphs_are_scored_as_paragraphs() {
        let html = format!(
            r#"<body><div class="content">{}</div><div class="side"><p>Sidebar: our partners and other things to see in the city this week.</p></div></body>"#,
            sentences(5, "div")
        );
        let (out, fallback) = llm_and_fallback(&html);
        assert!(out.contains("Curators spent four years"), "{out}");
        assert!(!out.contains("Sidebar"), "{out}");
        assert!(!fallback, "{out}");
    }

    #[test]
    fn a_page_of_nested_headers_is_linear_and_removed_once() {
        let html = format!("{}<p>text</p>", "<header>".repeat(10_000));
        assert_eq!(llm(&html), "");
    }

    /// A page of headline teasers: each a link with its own short text.
    fn teasers(prefix: &str, count: usize) -> String {
        (0..count)
            .map(|i| format!(r#"<h3><a href="/{prefix}/{i}">{prefix} story number {i} about the city council and its budget</a></h3>"#))
            .collect()
    }

    /// Teaser cards: a headline link and a line of text each, as a front page's sections have.
    fn cards(prefix: &str, count: usize) -> String {
        (0..count)
            .map(|i| format!(r#"<div><h3><a href="/{prefix}/{i}">{prefix} story number {i}</a></h3><p>What the council decided about the budget, and what it means for the city.</p></div>"#))
            .collect()
    }

    const ARTICLE: &str = "<p>The museum opens its new wing on Saturday, with three galleries of early photographs, a reading room and a café overlooking the river, and guided tours every hour.</p><p>Curators spent four years restoring the prints, many of which have never been shown in public before, and the catalogue lists more than two hundred works by forty photographers.</p><p>Admission to the new galleries is included in the regular ticket, and members can book evening visits, lectures and workshops through the summer, the museum said.</p>";

    #[test]
    fn a_section_named_after_the_ads_it_holds_is_kept() {
        let html = format!(
            r#"<main><h1>Front page</h1>{ARTICLE}<section class="template wide no-ads">{}</section><div class="ad-slot"><p>Advertisement</p></div><div class="sponsored-stories"><p>Brands we work with tell their own stories here, in paid pieces that our newsroom did not write or edit.</p></div></main>"#,
            cards("weather", 4)
        );
        let out = llm(&html);
        assert!(out.contains("weather story number 3"), "{out}");
        assert!(!out.contains("Advertisement"), "{out}");
        assert!(!out.contains("Brands we work with"), "{out}");
    }

    #[test]
    fn a_long_block_named_like_a_share_widget_is_kept() {
        let html = format!(
            r#"<main><h1>Front page</h1>{ARTICLE}{ARTICLE}<div class="module module--follow-with-border">{}</div><div class="share-bar"><a href="/s/x">Share on X</a> <a href="/s/f">Share on Facebook</a></div></main>"#,
            cards("sport", 4)
        );
        let out = llm(&html);
        assert!(out.contains("sport story number 3"), "{out}");
        assert!(!out.contains("Share on X"), "{out}");
    }

    #[test]
    fn short_sections_named_like_share_widgets_stay_on_a_listing() {
        let modules: String = (0..6)
            .map(|i| {
                format!(
                    r#"<div class="module module--follow">{}</div>"#,
                    teasers(&format!("m{i}"), 1)
                )
            })
            .collect();
        let html = format!(
            "<main><h1>Front page</h1>{}{modules}</main>",
            teasers("lead", 4)
        );
        let out = llm(&html);
        assert!(out.contains("m5 story number 0"), "{out}");
    }

    #[test]
    fn trending_sections_of_a_listing_are_kept() {
        let html = format!(
            r#"<main><h1>Front page</h1>{}<section class="trending"><h2>Trending</h2>{}</section></main>"#,
            teasers("lead", 8),
            teasers("trend", 3)
        );
        let out = llm(&html);
        assert!(out.contains("trend story number 2"), "{out}");
    }

    #[test]
    fn related_stories_after_an_article_are_removed() {
        let html = format!(
            r#"<main><h1>New wing opens</h1>{ARTICLE}<section class="related"><h2>Related</h2>{}</section></main>"#,
            teasers("rel", 2)
        );
        let out = llm(&html);
        assert!(out.contains("Curators spent four years"), "{out}");
        assert!(!out.contains("rel story number 1"), "{out}");
    }

    #[test]
    fn a_promotion_on_a_listing_goes() {
        let html = format!(
            r#"<main><h1>Front page</h1>{}<div class="promo-banner"><a href="/app">Get the app</a></div></main>"#,
            teasers("lead", 6)
        );
        let out = llm(&html);
        assert!(out.contains("lead story number 5"), "{out}");
        assert!(!out.contains("Get the app"), "{out}");
    }

    #[test]
    fn promo_cards_that_are_most_of_a_listing_stay() {
        let cards: String = (0..6)
            .map(|i| {
                format!(
                    r#"<div class="promo-card">{}</div>"#,
                    teasers(&format!("p{i}"), 1)
                )
            })
            .collect();
        let html = format!(
            "<main><h1>Front page</h1>{}{cards}</main>",
            teasers("lead", 4)
        );
        let out = llm(&html);
        assert!(out.contains("p5 story number 0"), "{out}");
    }

    #[test]
    fn the_standfirst_between_the_title_and_the_text_is_kept() {
        let html = format!(
            r#"<div class="page"><div class="head"><h1>New wing opens</h1><p class="dek">Three galleries of early photographs open on Saturday.</p></div><div class="body">{ARTICLE}</div></div>"#
        );
        let out = llm(&html);
        assert!(out.contains("# New wing opens"), "{out}");
        assert!(
            out.contains("Three galleries of early photographs open"),
            "{out}"
        );
        assert!(out.contains("Curators spent four years"), "{out}");
    }

    #[test]
    fn a_menu_between_the_title_and_the_text_is_not_kept() {
        let html = format!(
            r#"<div class="page"><div class="logo"><h1>City Museum</h1></div><div class="links"><a href="/a">Visit</a> <a href="/b">Exhibitions</a> <a href="/c">Shop</a> <a href="/d">Donate</a></div><div class="body">{ARTICLE}</div></div>"#
        );
        let out = llm(&html);
        assert!(out.contains("Curators spent four years"), "{out}");
        assert!(!out.contains("Exhibitions"), "{out}");
    }

    #[test]
    fn two_mains_protect_nothing() {
        let html = "<div role=navigation><main><p>a</p></main></div><main><p>b</p></main>";
        assert_eq!(llm(html), "b\n");
    }
}
