//! What a browser never shows: marked before conversion, so that every later step skips it.
//!
//! Judged from attributes and inline styles. Of the style sheets, two kinds of rule are read:
//! those that hide one id (`llm` mode only) and those that show a class as a block. Content the
//! reader can reveal stays: a panel named in an `aria-controls` (accordions, tabs), a text that a
//! control right before it opens, a tab panel, and `hidden="until-found"`.

use std::collections::HashSet;

use crate::detect::{collapsed_chars, is_raw};
use crate::dom::{Dom, Element, NodeId, NodeKind, Step};

use super::openers::Openers;
use super::{css, stylesheet};

/// What the page hides that needs more than a mark: what a reader can open, and what only `llm`
/// mode leaves out.
#[derive(Default)]
pub(crate) struct Hidden {
    /// Marked as hidden, but a reader can open them, by other signs than an `aria-controls`:
    /// both modes show them once the rest of the page has decided what it is.
    pub(crate) opened: Vec<NodeId>,
    /// Open dialogs and everything `aria-hidden="true"`, unmarked.
    pub(crate) marked: Vec<NodeId>,
    /// Those of `marked` that a reader can open.
    pub(crate) controlled: HashSet<NodeId>,
    /// The controls of those that a reader can open and no `aria-controls` names.
    pub(crate) controls: Vec<NodeId>,
    /// Elements the page's stylesheets hide by their id, unmarked.
    pub(crate) styled: Vec<NodeId>,
}

/// Marks the elements that are never shown: those with `hidden` (but `until-found`), or an
/// inline style with `display: none` or `visibility: hidden`, unless an `aria-controls` names
/// them; and closed dialogs. Returns those of them that a reader can open, and what `llm` mode
/// also leaves out.
pub(crate) fn mark_hidden(dom: &mut Dom) -> Hidden {
    let sheets = style_sheets(dom);
    mark_blocks(dom, &sheets.block_classes);
    let styled_ids = sheets.hidden_ids;
    // One look at each element's attributes finds the few that can be hidden.
    let candidate = |element: &Element| {
        is_dialog(element)
            || element
                .attrs
                .iter()
                .any(|attr| matches!(&*attr.name.local, "hidden" | "style" | "aria-hidden"))
    };
    let styled = |element: &Element| {
        element
            .attr("id")
            .is_some_and(|name| styled_ids.contains(name))
    };
    let ids: Vec<_> = dom
        .ids()
        .filter(|&id| dom.element(id).is_some_and(|e| candidate(e) || styled(e)))
        .collect();
    if ids.is_empty() {
        return Hidden::default();
    }
    let mut openers = Openers::new(dom);
    let (mut hidden, mut found) = (Vec::new(), Hidden::default());
    let mut by_style = HashSet::new();
    // Nested elements are each looked at: together, no more than a few times the page.
    let mut budget = dom.len().saturating_mul(2);
    for id in ids {
        let Some(element) = dom.element(id) else {
            continue;
        };
        let dialog = is_dialog(element);
        let closed_dialog = dialog && element.attr("open").is_none();
        let by_page = hidden_by_page(element);
        let aria_hidden = element
            .attr("aria-hidden")
            .is_some_and(|value| value.trim().eq_ignore_ascii_case("true"));
        let named = openers.named(element);
        // What no `aria-controls` names is told from a menu or a form by what it holds.
        let opened = !named
            && !closed_dialog
            && (by_page || aria_hidden)
            && openers.opens(id)
            && (!by_page || reads_as_text(dom, id, &mut budget));
        if opened {
            found.controls.extend(openers.control(id));
        }
        if closed_dialog || (by_page && !named) {
            // Only its own style hides it, so the main-content rule may show it again; a closed
            // dialog stays hidden whatever its style.
            if !named && !closed_dialog && !hidden_attribute(element) {
                by_style.insert(id);
            }
            hidden.push(id);
            if opened {
                found.opened.push(id);
            }
        } else if dialog || aria_hidden {
            found.marked.push(id);
            if named || opened {
                found.controlled.insert(id);
            }
        } else if !named && styled(element) && style_value(element, "display").is_none() {
            found.styled.push(id);
        }
    }
    let all: HashSet<NodeId> = hidden.iter().copied().collect();
    let shown = main_content_hidden_by_style(dom, &by_style, &all);
    for id in hidden.into_iter().filter(|id| !shown.contains(id)) {
        dom.hide(id);
    }
    found.opened.retain(|id| !shown.contains(id));
    found
}

/// The least text an element hidden by its own style holds to be shown as the page's main
/// content: as much as a page that is not `thin`. A short notice that a script shows (the
/// result of a verification) stays hidden.
const MAIN_CONTENT_CHARS: u64 = 500;

/// The elements hidden by their own style that would show nearly all the page's visible text
/// (more than 90%), and at least [`MAIN_CONTENT_CHARS`], as with a style sheet: a page that a
/// script shows once loaded can hide its whole content this way. The content is text, not
/// mostly links (a menu, a footer) or a form to fill in (a popup). Only the outermost such
/// elements count, without what stays hidden inside them, measured in one walk.
fn main_content_hidden_by_style(
    dom: &Dom,
    by_style: &HashSet<NodeId>,
    hidden: &HashSet<NodeId>,
) -> HashSet<NodeId> {
    // Most hidden elements are small: the page is measured only when one of them holds enough
    // text to be the content. The look is bounded, so nested hidden elements cost no more than
    // the walk below.
    let mut budget = dom.len().saturating_mul(2);
    if !by_style
        .iter()
        .any(|&id| holds_text(dom, id, MAIN_CONTENT_CHARS, &mut budget))
    {
        return HashSet::new();
    }
    let mut total = 0u64;
    // The outermost hidden element being measured, and the links open inside it.
    let (mut open, mut links) = (None, 0usize);
    let mut sizes: Vec<HiddenByStyle> = Vec::new();
    dom.walk(NodeId::DOCUMENT, |step| match step {
        Step::Enter(id) => match &dom.node(id).kind {
            NodeKind::Text(text) => {
                let chars = collapsed_chars(text.as_bytes());
                total += chars;
                if open.is_some()
                    && let Some(size) = sizes.last_mut()
                {
                    size.text += chars;
                    if links > 0 {
                        size.link_text += chars;
                    }
                }
                false
            }
            NodeKind::Element(element) => {
                // Style and script source is no text, in SVG as in HTML.
                let raw = element.html_name().is_some_and(is_raw) || element.is_script_or_style();
                if raw && !dom.node(id).shown {
                    return false;
                }
                // Only text that would be shown counts: what stays hidden inside, or apart
                // from, the outermost elements is not looked at.
                if hidden.contains(&id) {
                    if open.is_some() || !by_style.contains(&id) {
                        return false;
                    }
                    open = Some(id);
                    sizes.push(HiddenByStyle {
                        id,
                        text: 0,
                        link_text: 0,
                        field: false,
                    });
                }
                if open.is_some() {
                    links += usize::from(is_link(element));
                    if is_field(element)
                        && let Some(size) = sizes.last_mut()
                    {
                        size.field = true;
                    }
                }
                true
            }
            _ => true,
        },
        Step::Leave(id) => {
            if open.is_some() && dom.element(id).is_some_and(is_link) {
                links = links.saturating_sub(1);
            }
            if open == Some(id) {
                open = None;
            }
            false
        }
    });
    sizes
        .into_iter()
        .filter(|size| {
            size.text >= MAIN_CONTENT_CHARS
                && size.text * 10 > total * 9
                && size.link_text * 2 < size.text
                && !size.field
        })
        .map(|size| size.id)
        .collect()
}

/// Whether an element holds text to read: some text, less than half of it in links (a menu), and
/// no field to fill in (a search box, a sign-up form). Once `budget` nodes have been looked at,
/// in all, nothing more is.
fn reads_as_text(dom: &Dom, root: NodeId, budget: &mut usize) -> bool {
    if *budget == 0 {
        return false;
    }
    let (mut text, mut link_text, mut links, mut field) = (0u64, 0u64, 0usize, false);
    dom.walk(root, |step| match step {
        Step::Enter(id) => {
            *budget = budget.saturating_sub(1);
            match &dom.node(id).kind {
                NodeKind::Text(value) => {
                    let chars = collapsed_chars(value.as_bytes());
                    text += chars;
                    if links > 0 {
                        link_text += chars;
                    }
                    false
                }
                NodeKind::Element(element) => {
                    field |= is_field(element);
                    links += usize::from(is_link(element));
                    !(element.html_name().is_some_and(is_raw) || element.is_script_or_style())
                }
                _ => true,
            }
        }
        Step::Leave(id) => {
            if dom.element(id).is_some_and(is_link) {
                links = links.saturating_sub(1);
            }
            false
        }
    });
    link_text * 2 < text && !field
}

/// Whether `root` holds at least `chars` characters of text, hidden or not, looking at no more
/// than `budget` nodes in all; true when the budget runs out, so the caller measures.
fn holds_text(dom: &Dom, root: NodeId, chars: u64, budget: &mut usize) -> bool {
    let mut found = 0u64;
    let mut next = Some(root);
    while let Some(id) = next {
        let Some(left) = budget.checked_sub(1) else {
            return true;
        };
        *budget = left;
        let descend = match &dom.node(id).kind {
            NodeKind::Text(text) => {
                found += collapsed_chars(text.as_bytes());
                if found >= chars {
                    return true;
                }
                false
            }
            NodeKind::Element(element) => {
                !(element.html_name().is_some_and(is_raw) || element.is_script_or_style())
            }
            _ => true,
        };
        next = dom.next_in(root, id, descend);
    }
    false
}

/// What an outermost element hidden by its own style would show.
struct HiddenByStyle {
    id: NodeId,
    /// Its visible text, in characters.
    text: u64,
    /// Of that, the text inside links.
    link_text: u64,
    /// It holds a field to fill in: a popup form, not the content.
    field: bool,
}

fn is_link(element: &Element) -> bool {
    element.html_name().is_some_and(|name| &**name == "a") && element.attr("href").is_some()
}

/// Whether an element is a field to fill in: a text box, a choice list, a text area.
fn is_field(element: &Element) -> bool {
    match element.html_name().map(|name| &**name) {
        Some("textarea" | "select") => true,
        Some("input") => !element.attr("type").is_some_and(|kind| {
            ["hidden", "submit", "button", "image", "reset"]
                .iter()
                .any(|other| kind.trim().eq_ignore_ascii_case(other))
        }),
        _ => false,
    }
}

/// Marks the elements with a class the style sheets show as a block.
fn mark_blocks(dom: &mut Dom, classes: &HashSet<String>) {
    if classes.is_empty() {
        return;
    }
    let blocks: Vec<NodeId> = dom
        .ids()
        .filter(|&id| {
            dom.element(id).is_some_and(|element| {
                element.attr("class").is_some_and(|names| {
                    names
                        .split_ascii_whitespace()
                        .any(|name| classes.contains(name))
                })
            })
        })
        .collect();
    for id in blocks {
        dom.show_as_block(id);
    }
}

/// What the page's `<style>` elements say about display; a style sheet for other media
/// (`media="print"`) does not count.
fn style_sheets(dom: &Dom) -> stylesheet::Sheets {
    let mut sheets: Vec<String> = Vec::new();
    for id in dom.ids() {
        let Some(element) = dom.element(id) else {
            continue;
        };
        if !element.html_name().is_some_and(|name| &**name == "style") {
            continue;
        }
        let for_screens = element.attr("media").is_none_or(|media| {
            let media = media.trim();
            media.is_empty()
                || media.eq_ignore_ascii_case("all")
                || media.eq_ignore_ascii_case("screen")
        });
        // A style sheet in a template or a shadow root applies only there.
        let mut root = id;
        while let Some(parent) = dom.node(root).parent {
            root = parent;
        }
        if !for_screens || root != NodeId::DOCUMENT {
            continue;
        }
        let mut sheet = String::new();
        for child in dom.ids_of_children(id) {
            if let NodeKind::Text(text) = &dom.node(child).kind {
                sheet.push_str(text);
            }
        }
        sheets.push(sheet);
    }
    if sheets.is_empty() {
        return stylesheet::Sheets::default();
    }
    stylesheet::read(sheets.iter().map(String::as_str))
}

fn is_dialog(element: &Element) -> bool {
    element.html_name().is_some_and(|name| &**name == "dialog")
}

fn hidden_attribute(element: &Element) -> bool {
    element
        .attr("hidden")
        .is_some_and(|value| !value.trim().eq_ignore_ascii_case("until-found"))
}

/// Whether the page hides the element itself: a `hidden` attribute, or its inline style.
pub(crate) fn hidden_by_page(element: &Element) -> bool {
    hidden_attribute(element) || hidden_by_style(element)
}

/// Whether the last `display` declaration of the inline style is `none`, or the last
/// `visibility` one is `hidden`.
fn hidden_by_style(element: &Element) -> bool {
    style_value(element, "display").as_deref() == Some("none")
        || style_value(element, "visibility").as_deref() == Some("hidden")
}

/// Whether the inline style's last `display` declaration makes the element a block: `block`,
/// `flex`, `grid`, `list-item`, `table` or `flow-root` (not `inline-block` or `inline-flex`,
/// which stay in the line).
pub(crate) fn displayed_as_block(element: &Element) -> bool {
    style_value(element, "display").is_some_and(|value| {
        matches!(
            value.split_whitespace().next(),
            Some("block" | "flex" | "grid" | "list-item" | "table" | "flow-root")
        )
    })
}

/// Whether the inline style's last `white-space` declaration keeps line breaks: `pre`,
/// `pre-wrap`, `pre-line` or `break-spaces`.
pub(crate) fn keeps_line_breaks(element: &Element) -> bool {
    style_value(element, "white-space").is_some_and(|value| {
        matches!(
            value.as_str(),
            "pre" | "pre-wrap" | "pre-line" | "break-spaces"
        )
    })
}

/// Whether the inline style's last `display` declaration keeps the element in the line while
/// it lays out what it holds: `inline-block`, `inline-flex`, `inline-grid` or `inline-table`.
pub(crate) fn displayed_inline_box(element: &Element) -> bool {
    style_value(element, "display").is_some_and(|value| {
        matches!(
            value.as_str(),
            "inline-block" | "inline-flex" | "inline-grid" | "inline-table"
        )
    })
}

/// The value of the inline style's last declaration of `property`, lowercase, without
/// `!important`. Names are compared without case.
fn style_value(element: &Element, property: &str) -> Option<String> {
    css::last_value(element.attr("style")?, property)
}

#[cfg(test)]
mod tests {
    use crate::{Mode, Options, convert};

    #[test]
    fn a_long_block_hidden_by_its_style_stays_hidden_beside_much_visible_text() {
        // Shown only when it holds more than nine tenths of the page's text: here about two
        // thirds.
        let paragraph = "<p>The museum opens its new wing on Saturday, with three galleries of early photographs and a reading room.</p>";
        let html = format!(
            r#"<div style="display:none">{}</div>{}"#,
            paragraph.repeat(6),
            paragraph.repeat(3)
        );
        for mode in [Mode::Full, Mode::Llm] {
            let markdown = convert(&html, &Options::new().with_mode(mode))
                .unwrap()
                .into_markdown();
            assert_eq!(markdown.matches("The museum").count(), 3, "{markdown}");
        }
    }

    #[test]
    fn a_semicolon_in_a_comment_string_or_function_of_a_style_does_not_end_a_declaration() {
        let shown = [
            "/* ;display:none */ color: red",
            "font-family: 'A;display:none'",
            "font-family: \"A\\\";display:none\"",
            "background: url(a.png;display:none)",
            "background: url(\"a.png\") ;/* display:none */",
            "display: none /* ; */ ; display: block",
        ];
        let hidden = [
            "/* hi */ display:none",
            "color: red; /* a; b */ display: none",
            "display/* x */: none",
            "display: none /* ; */",
            "font-family: 'A;B'; DISPLAY: None !Important",
            "visibility: hidden ! important",
        ];
        let text = |style: &str| {
            let html = format!(
                "<p>Before.</p><p style=\"{}\">Styled text.</p><p>After.</p>",
                style.replace('"', "&quot;")
            );
            convert(&html, &Options::new().with_mode(Mode::Full))
                .unwrap()
                .into_markdown()
        };
        for style in shown {
            assert!(text(style).contains("Styled text."), "{style}");
        }
        for style in hidden {
            assert!(!text(style).contains("Styled text."), "{style}");
        }
    }
}
