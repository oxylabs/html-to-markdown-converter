//! Headings, lists, definition lists, quotes and code blocks.

use std::ops::Range;

use crate::WarningCode;
use crate::dom::{Dom, Element, NodeId, NodeKind, Step};
use crate::markdown::container::{self, MAX_NESTING};
use crate::markdown::{Block, Inline, Style, Styles, code, table, visibility};

use super::links::Wrap;
use super::role::{Role, role};
use super::{Builder, Leave};

/// A code block being read.
pub(super) struct Pre {
    pub(super) text: String,
    pub(super) info: Option<String>,
    /// How many code elements are open inside it.
    depth: u32,
    /// In a cell, where the code is HTML: the links in it, by where their text is in `text`.
    pub(super) links: Option<Vec<(Range<usize>, String)>>,
    /// A link in it is open.
    link_open: bool,
}

/// Whether a list item starts with a checkbox, before any text, and whether it is checked.
fn task_checkbox(dom: &Dom, item: NodeId) -> Option<bool> {
    let mut next = dom.next_in(item, item, true);
    while let Some(id) = next {
        let mut descend = true;
        match &dom.node(id).kind {
            NodeKind::Text(text) if !text.chars().all(|ch| ch.is_ascii_whitespace()) => {
                return None;
            }
            NodeKind::Element(element) => {
                if element.html_name().is_some_and(|name| &**name == "input")
                    && element
                        .attr("type")
                        .is_some_and(|kind| kind.trim().eq_ignore_ascii_case("checkbox"))
                {
                    return Some(element.attr("checked").is_some());
                }
                match role(dom, id) {
                    Role::Dropped => descend = false,
                    Role::Image | Role::Media | Role::Svg | Role::List(_) | Role::Item => {
                        return None;
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        next = dom.next_in(item, id, descend);
    }
    None
}

/// Whether the code block `pre` has lines: a line break (a newline, a `<br>` or the edge of a
/// block) between two pieces of its text. Dropped content, graphics and line numbers, which its
/// code leaves out, count for nothing.
fn has_lines(dom: &Dom, pre: NodeId) -> bool {
    // Whether text was found, a line break after it, and text after that.
    let (mut text, mut broken, mut lines) = (false, false, false);
    let breaks = |id: NodeId| {
        id != pre
            && dom
                .element(id)
                .is_some_and(|element| !code::is_gutter(element))
            && role(dom, id).is_block()
    };
    dom.walk(pre, |step| {
        if lines {
            return false;
        }
        match step {
            Step::Enter(id) => match &dom.node(id).kind {
                NodeKind::Text(t) => {
                    for ch in t.chars() {
                        if ch == '\n' {
                            broken |= text;
                        } else if !ch.is_whitespace() {
                            lines |= broken;
                            text = true;
                        }
                    }
                    false
                }
                NodeKind::Element(element) if id != pre => {
                    let role = role(dom, id);
                    if matches!(role, Role::Dropped | Role::Image | Role::Media | Role::Svg)
                        || code::is_gutter(element)
                    {
                        return false;
                    }
                    broken |= text && (role == Role::LineBreak || breaks(id));
                    true
                }
                NodeKind::Element(_) => true,
                _ => false,
            },
            Step::Leave(id) => {
                broken |= text && breaks(id);
                false
            }
        }
    });
    lines
}

/// Whether the next element after `id`, past whitespace and comments, is an `<li>`.
fn next_is_item(dom: &Dom, id: NodeId) -> bool {
    let mut next = dom.node(id).next_sibling;
    while let Some(sibling) = next {
        match &dom.node(sibling).kind {
            NodeKind::Text(text) if text.chars().all(|ch| ch.is_ascii_whitespace()) => {}
            NodeKind::Comment(_) => {}
            _ => return role(dom, sibling) == Role::Item,
        }
        next = dom.node(sibling).next_sibling;
    }
    false
}

impl Builder {
    /// Enters a list, or flattens it into the deepest list when lists already nest too deeply.
    pub(super) fn enter_list(&mut self, element: &Element, ordered: bool) -> Leave {
        self.end_block();
        if self.containers.nesting() >= MAX_NESTING {
            self.warn(WarningCode::DepthLimitFlattened);
            return Leave::Block;
        }
        let start = element.attr("start").and_then(container::parse_integer);
        let reversed = element.attr("reversed").is_some();
        self.containers.open_list(ordered, reversed, start);
        Leave::List
    }

    pub(super) fn leave_list(&mut self) {
        self.end_block();
        if self.containers.close_list() {
            self.warn(WarningCode::ListNumberOutOfRange);
        }
    }

    /// Enters a list item; outside any list, it is an item of an implied one.
    pub(super) fn enter_item(&mut self, dom: &Dom, id: NodeId, element: &Element) -> Leave {
        self.end_block();
        if !self.containers.in_list() && self.containers.nesting() >= MAX_NESTING {
            return Leave::Block;
        }
        let value = element.attr("value").and_then(container::parse_integer);
        self.containers.open_item(value, task_checkbox(dom, id));
        Leave::Item(id)
    }

    /// Leaves a list item. An implied list ends with its last item in a row.
    pub(super) fn leave_item(&mut self, dom: &Dom, id: NodeId) {
        self.end_block();
        self.containers.close_item();
        if self.containers.in_implied_list() && !next_is_item(dom, id) {
            self.containers.close_list();
        }
    }

    pub(super) fn enter_definitions(&mut self) -> Leave {
        self.end_block();
        if self.containers.nesting() >= MAX_NESTING {
            self.warn(WarningCode::DepthLimitFlattened);
            return Leave::Block;
        }
        self.containers.open_definitions();
        Leave::Definitions
    }

    /// Enters a term: one bold line. Outside a definition list it is a paragraph.
    pub(super) fn enter_term(&mut self) -> Leave {
        self.end_block();
        if !self.containers.in_definitions() {
            return Leave::Block;
        }
        self.term = true;
        self.open(Style::Strong);
        Leave::Term
    }

    pub(super) fn leave_term(&mut self) {
        self.end_block();
        self.close(Style::Strong);
        self.term = false;
    }

    pub(super) fn enter_definition(&mut self) -> Leave {
        self.end_block();
        if !self.containers.in_definitions() {
            return Leave::Block;
        }
        self.containers.open_definition();
        Leave::Definition
    }

    /// Enters a code block; one inside another is part of its text, on lines of its own.
    pub(super) fn enter_pre(&mut self, dom: &Dom, id: NodeId) -> Leave {
        self.end_block();
        match &mut self.pre {
            Some(pre) => pre.depth = pre.depth.saturating_add(1),
            None => {
                self.pre = Some(Pre {
                    text: String::new(),
                    info: code::info_string(dom, id),
                    depth: 0,
                    links: None,
                    link_open: false,
                });
            }
        }
        Leave::Pre
    }

    /// Enters a text area in `full` mode: its text is a code block with no language.
    pub(super) fn enter_textarea(&mut self, dom: &Dom, id: NodeId) -> Leave {
        let leave = self.enter_pre(dom, id);
        if let Some(pre) = &mut self.pre {
            pre.info = None;
        }
        leave
    }

    /// Enters a `<code>` element whose own style keeps its line breaks (`white-space: pre` and
    /// the like) as a code block where one may stand, when it has lines and no code span is open;
    /// `None` otherwise, for a code span.
    pub(super) fn enter_styled_code_block(
        &mut self,
        dom: &Dom,
        id: NodeId,
        element: &Element,
    ) -> Option<Leave> {
        if self.code.is_some() || !visibility::keeps_line_breaks(element) {
            return None;
        }
        match self.role_here(Role::Pre) {
            Role::Pre if has_lines(dom, id) => Some(self.enter_pre(dom, id)),
            Role::InlinePre if has_lines(dom, id) => Some(self.enter_inline_pre(dom, id, element)),
            _ => None,
        }
    }

    /// Enters a code block where a line is being written: in a code span, or in a data table's
    /// cell. Its text is read as it is, and any code block inside it is part of it. One of one
    /// line is part of the line, as code. One of more lines keeps them: in a cell as a `<pre>`
    /// there, which makes the table HTML; in a code span as a code block, the span ending before
    /// it and going on after it.
    pub(super) fn enter_inline_pre(&mut self, dom: &Dom, id: NodeId, element: &Element) -> Leave {
        let lines = has_lines(dom, id);
        // The code span around it ends here.
        let around = self.code.take().map(|(code, styles)| {
            if !code.is_empty() {
                self.push_code(code, styles);
            }
            styles
        });
        // A text area's text names no language.
        let info = match element.html_name() {
            Some(name) if &**name == "textarea" => None,
            _ => code::info_string(dom, id),
        };
        let mut pre = Pre {
            text: String::new(),
            info,
            depth: 0,
            links: None,
            link_open: false,
        };
        if self.cell.is_some() {
            pre.links = Some(Vec::new());
            self.pre = Some(pre);
            return Leave::CellPre(around);
        }
        if !lines {
            self.pre = Some(pre);
            return Leave::OneLinePre(around);
        }
        self.end_block();
        self.pre = Some(pre);
        Leave::SpanPre(around)
    }

    /// Leaves a code block of more lines in a cell: it goes on lines of its own there, as a
    /// `<pre>`, and the table is HTML. Code that shows one line after all is code in the line.
    /// A code span around it goes on.
    pub(super) fn leave_cell_pre(&mut self, around: Option<Styles>) {
        let Some(Pre {
            text, info, links, ..
        }) = self.pre.take()
        else {
            return;
        };
        let code = text.trim_end_matches('\n');
        let lines = code.trim().contains('\n');
        if lines {
            self.pending_space = None;
            self.end_run();
            if !matches!(self.items.last(), None | Some(Inline::HardBreak)) {
                self.items.push(Inline::HardBreak);
            }
            // A link around the code is kept around it.
            let around_link = self
                .styles
                .link()
                .and_then(|id| usize::try_from(id.get() - 1).ok())
                .and_then(|index| self.targets.get(index))
                .map(|(destination, _)| destination.as_str());
            let html = table::pre_html(
                code,
                info.as_deref(),
                links.as_deref().unwrap_or_default(),
                around_link,
            );
            self.items.push(Inline::Html(html));
            self.items.push(Inline::HardBreak);
            self.containers.require_html();
            self.started = true;
        }
        match around {
            Some(styles) => self.code = Some((String::new(), styles)),
            None if lines => return,
            None => self.enter_code(),
        }
        if !lines {
            self.push_code_line(code, around.is_some());
        }
    }

    /// Leaves a code block of one line in a code span, outside cells: it is part of the span,
    /// which goes on after it.
    pub(super) fn leave_one_line_pre(&mut self, around: Option<Styles>) {
        let Some(Pre { text, .. }) = self.pre.take() else {
            return;
        };
        match around {
            Some(styles) => self.code = Some((String::new(), styles)),
            None => self.enter_code(),
        }
        self.push_code_line(&text, around.is_some());
    }

    /// Writes a code block of one line in the code span being written, its spaces and tabs
    /// kept but for those at its ends. Inside a code span that goes on (`within`) it stands apart
    /// from the code around it; otherwise the span ends after it.
    fn push_code_line(&mut self, code: &str, within: bool) {
        let line = code.trim().replace('\n', " ");
        if within {
            self.space();
        }
        if line.is_empty() {
            self.space();
        } else {
            self.push_kept(&line);
        }
        if within {
            self.space();
        } else {
            self.leave_code();
        }
    }

    /// Enters a link in a cell's code, which is HTML and keeps it. Inside another link it is
    /// text, as links in links are.
    pub(super) fn enter_pre_link(
        &mut self,
        dom: &Dom,
        id: NodeId,
        element: &Element,
    ) -> Option<Leave> {
        let href = element.attr("href")?;
        if self.active.is_some() || self.pre.as_ref().is_some_and(|pre| pre.link_open) {
            self.warn(WarningCode::NestedLinkFlattened);
            return None;
        }
        let destination = self.destination(dom, id, href)?;
        let pre = self.pre.as_mut()?;
        pre.link_open = true;
        Some(Leave::PreLink(pre.text.len(), destination))
    }

    /// Leaves a link in a cell's code: the text it holds, if any, is linked.
    pub(super) fn leave_pre_link(&mut self, start: usize, destination: String) {
        if let Some(pre) = &mut self.pre {
            pre.link_open = false;
            let end = pre.text.len();
            if let Some(links) = &mut pre.links
                && end > start
            {
                links.push((start..end, destination));
            }
        }
    }

    /// Leaves a code block of more lines inside a code span, outside cells: the span goes on
    /// after it.
    pub(super) fn leave_span_pre(&mut self, around: Option<Styles>) {
        self.leave_pre();
        if let Some(styles) = around {
            self.code = Some((String::new(), styles));
        }
    }

    /// Leaves a code block. One with nothing but whitespace is dropped; the code of the others
    /// ends with a newline.
    pub(super) fn leave_pre(&mut self) {
        if let Some(pre) = &mut self.pre
            && pre.depth > 0
        {
            pre.depth -= 1;
            self.end_block();
            return;
        }
        let Some(Pre { mut text, info, .. }) = self.pre.take() else {
            return;
        };
        if text.trim().is_empty() {
            return;
        }
        if !text.ends_with('\n') {
            text.push('\n');
        }
        self.started = true;
        self.containers.push(Block::Code(info, text));
    }

    pub(super) fn enter_quote(&mut self) -> Leave {
        self.end_block();
        if self.containers.nesting() >= MAX_NESTING {
            self.warn(WarningCode::DepthLimitFlattened);
            return Leave::Block;
        }
        self.containers.open_quote();
        Leave::Quote
    }

    /// Enters a heading, which the open link may wrap.
    pub(super) fn enter_heading(&mut self, id: NodeId, level: u8) {
        self.end_block();
        self.heading = Some(level);
        if let Some(active) = &self.active
            && active.wrap == Wrap::Heading(id)
        {
            self.set_link(Some(active.id));
        }
    }

    pub(super) fn leave_heading(&mut self) {
        self.end_block();
        self.heading = None;
        if let Some(active) = &mut self.active
            && matches!(active.wrap, Wrap::Heading(_))
            && self.styles.link().is_some()
        {
            active.wrap = Wrap::Done;
            self.styles = self.styles.with_link(None);
        }
    }
}
