//! Walks the DOM, without recursion, and builds the Markdown blocks.
//!
//! Every block boundary (entering or leaving a block element) ends the current block. That one
//! rule gives both anonymous paragraphs (`<div>a<p>b</p>c</div>` is three paragraphs) and the
//! split of an inline element around a block child (`<span>a<div>b</div>c</span>`); styles
//! carry into each piece. A heading is one line, so inside it block boundaries and line breaks
//! only separate words. Inside a code element everything is text.
//!
//! Content inside a link carries the link's id in its styles; when the block ends, each run of
//! content with one id becomes a link. A link around blocks wraps the content of its first
//! heading, or else its content in the first block that has some.

mod blocks;
#[cfg(test)]
mod code_tests;
mod links;
mod objects;
mod role;
mod shadow;
mod tables;
mod text;

use std::collections::HashSet;

use crate::dom::{Dom, Element, NodeId, NodeKind};
use crate::urls::Resolver;
use crate::{Images, Links, Mode, WarningCode};

use super::container::{self, Containers};
use super::media;
use super::render::{Count, Output};
use super::{Cell, Inline, Style, Styles, code};
use blocks::Pre;
use links::{ActiveLink, Entry};
use role::{Role, role};
use shadow::Host;
use text::Space;

/// A step of the walk: enter a node; enter a node and then its following siblings, one at a
/// time, so that a node with many children takes one step of the stack, not one per child; or
/// finish an element whose content has been written.
enum Step {
    Enter(NodeId),
    EnterWithSiblings(NodeId),
    Leave(Leave),
}

/// What is left to do once an element's content has been written.
enum Leave {
    Block,
    Summary,
    /// Leaving a shadow host.
    Host,
    /// Done with a slot's content: its host is current again.
    ReturnToHost(Host),
    Table,
    /// Leaving a data table written in a cell of another.
    NestedTable,
    /// Leaving a table laid out in parts, written as one data table.
    TableInParts,
    Cell,
    /// Leaving a block in a cell: a new line follows.
    CellBreak,
    /// Leaving a list in a cell: its numbering ends, and a new line follows.
    CellList,
    Pre,
    Quote,
    List,
    /// Leaving this `<li>`.
    Item(NodeId),
    Definitions,
    Term,
    Definition,
    Heading,
    Link,
    Style(Style),
    Code,
    Space,
    /// Leaving a code block of one line outside cells, in a code span in these styles.
    OneLinePre(Option<Styles>),
    /// Leaving a code block of more lines in a cell, inside a code span in these styles if
    /// there is one.
    CellPre(Option<Styles>),
    /// Leaving a code block of more lines inside a code span in these styles, outside cells.
    SpanPre(Option<Styles>),
    /// Leaving a link in a cell's code: where its text starts in the code, and its URL.
    PreLink(usize, String),
    /// Leaving an element whose content ends with this mark.
    Marked(&'static str),
}

/// The numbering of an ordered list written in a cell: its next number, and the step between
/// numbers (-1 in a reversed list).
struct CellCounter {
    next: i64,
    step: i64,
}

impl CellCounter {
    /// The numbering of `list`: from its `start`, or 1 (a reversed list: its number of items).
    fn new(dom: &Dom, list: NodeId, element: &Element) -> CellCounter {
        let reversed = element.attr("reversed").is_some();
        let start = element.attr("start").and_then(container::parse_integer);
        let next = start.unwrap_or_else(|| {
            if reversed {
                let items = dom
                    .ids_of_children(list)
                    .filter(|&child| role(dom, child) == Role::Item)
                    .count();
                i64::try_from(items).unwrap_or(i64::MAX)
            } else {
                1
            }
        });
        CellCounter {
            next,
            step: if reversed { -1 } else { 1 },
        }
    }

    /// The number of the next item, which its `value` sets when it has one.
    fn take(&mut self, value: Option<i64>) -> i64 {
        let number = value.unwrap_or(self.next);
        self.next = number.saturating_add(self.step);
        number
    }
}

/// A data table's cell set aside while a table inside it is written: the cell, its content so
/// far, and the whitespace pending after it.
struct OuterCell {
    cell: Cell,
    items: Vec<Inline>,
    pending_space: Option<Space>,
}

/// What happens to an element's content once the element is entered.
enum Visit {
    /// Its content is written, then this is done (if anything).
    Content(Option<Leave>),
    /// Its content is not written: the element was dropped, or written in full already.
    Skip,
}

/// The Markdown, and the warnings raised while building it.
pub(crate) struct Built {
    pub(crate) markdown: String,
    /// The token count, under a budget.
    pub(crate) count: Option<Count>,
    /// Each warning with its count, in the order each first occurred.
    pub(crate) warnings: Vec<(WarningCode, u64)>,
}

/// The blocks, and the one being built, with HTML whitespace collapsed as text arrives.
struct Builder {
    mode: Mode,
    links: Links,
    images: Images,
    resolver: Resolver,
    /// The destination and title of each link, the first for link id 1.
    targets: Vec<(String, Option<String>)>,
    /// The open link; links inside it are text.
    active: Option<ActiveLink>,
    warnings: Vec<(WarningCode, u64)>,
    containers: Containers,
    /// The content of the current block, up to the run.
    items: Vec<Inline>,
    /// The text being added to, and its styles. Words go into it one after another; it joins
    /// `items` when the styles change, before a code span or a hard break, and at the end of
    /// the block.
    run: String,
    run_styles: Styles,
    /// The level of the current block, if it is a heading.
    heading: Option<u8>,
    /// The current block is a definition list's term.
    term: bool,
    /// The code block being read.
    pre: Option<Pre>,
    /// The open tables, innermost last: whether each is a data table.
    tables: Vec<bool>,
    /// For each data table being written in a cell, innermost last: the cell around it.
    outer_cells: Vec<OuterCell>,
    /// For each list being written in a cell, innermost last: the next number of an ordered
    /// one.
    cell_lists: Vec<Option<CellCounter>>,
    /// While a table laid out in parts is written: its first part with rows, once there is one.
    parts: Option<Option<NodeId>>,
    /// The elements that only hold the parts of tables laid out in parts: they add nothing.
    holders: HashSet<NodeId>,
    /// The data table cell being read.
    cell: Option<Cell>,
    /// The shadow hosts being written, innermost last, each with the slot names that have
    /// taken its children (the empty name for the default slot).
    hosts: Vec<Host>,
    /// How many elements of each style are open, in the order of [`Style::ALL`].
    style_depth: [u32; 5],
    /// The styles of the open style elements.
    styles: Styles,
    /// The text of the code element being read, and the styles around it.
    code: Option<(String, Styles)>,
    /// How many code elements are open.
    code_depth: u32,
    /// Whitespace was seen after content; it becomes one space if more content follows.
    pending_space: Option<Space>,
    /// The last content was an image's alt text ending in a letter or digit: text that starts
    /// with one is a word of its own.
    after_alt_word: bool,
    /// The document has content. Until then, U+FEFF is dropped as well: a renderer takes one at
    /// the very start for a byte-order mark and drops it, and what follows would start a line
    /// unseen by the escaping.
    started: bool,
}

impl Builder {
    fn new(settings: Settings, resolver: Resolver) -> Builder {
        let Settings {
            mode,
            links,
            images,
            header,
            max_tokens,
        } = settings;
        Builder {
            mode,
            links,
            images,
            resolver,
            targets: Vec::new(),
            active: None,
            warnings: Vec::new(),
            // Tokens are counted here only to keep to a budget (only `llm` mode has one); the
            // result counts its Markdown when asked.
            containers: Containers::new(Output::new(header, max_tokens)),
            term: false,
            pre: None,
            tables: Vec::new(),
            outer_cells: Vec::new(),
            cell_lists: Vec::new(),
            parts: None,
            holders: HashSet::new(),
            cell: None,
            hosts: Vec::new(),
            items: Vec::new(),
            run: String::new(),
            run_styles: Styles::default(),
            heading: None,
            style_depth: [0; 5],
            styles: Styles::default(),
            code: None,
            code_depth: 0,
            pending_space: None,
            after_alt_word: false,
            started: false,
        }
    }

    fn warn(&mut self, code: WarningCode) {
        match self.warnings.iter_mut().find(|(seen, _)| *seen == code) {
            Some((_, count)) => *count = count.saturating_add(1),
            None => self.warnings.push((code, 1)),
        }
    }
}

/// What the Markdown is built with.
pub(crate) struct Settings {
    pub(crate) mode: Mode,
    pub(crate) links: Links,
    pub(crate) images: Images,
    /// What goes before the content: the metadata header, or nothing.
    pub(crate) header: String,
    /// The token budget (`llm` mode only).
    pub(crate) max_tokens: Option<u64>,
}

/// Builds and renders the Markdown of the document; `resolver` resolves its URLs.
pub(crate) fn build(dom: &Dom, settings: Settings, resolver: Resolver) -> Built {
    let mut builder = Builder::new(settings, resolver);
    let mut stack = vec![Step::Enter(NodeId::DOCUMENT)];
    while let Some(step) = stack.pop() {
        match step {
            Step::Enter(id) => builder.enter(dom, id, &mut stack),
            Step::EnterWithSiblings(id) => {
                // The next sibling waits below everything this node queues.
                if let Some(next) = dom.node(id).next_sibling {
                    stack.push(Step::EnterWithSiblings(next));
                }
                builder.enter(dom, id, &mut stack);
            }
            Step::Leave(leave) => builder.leave(dom, leave),
        }
    }
    builder.finish()
}

impl Builder {
    /// Enters a node: writes text, or starts an element and queues its content and what
    /// finishes it.
    fn enter(&mut self, dom: &Dom, id: NodeId, stack: &mut Vec<Step>) {
        match &dom.node(id).kind {
            NodeKind::Text(text) => self.push_text(text),
            NodeKind::Document => push_children(dom, id, stack),
            NodeKind::Element(element) => {
                let Visit::Content(leave) = self.enter_element(dom, id, element) else {
                    return;
                };
                stack.extend(leave.map(Step::Leave));
                self.push_content(dom, id, element, stack);
            }
            // Comments, processing instructions, doctypes and fragments produce nothing.
            NodeKind::Comment(_)
            | NodeKind::ProcessingInstruction
            | NodeKind::Doctype
            | NodeKind::Fragment => {}
        }
    }

    /// The role of an element as this builder writes it: its own role, unless a code block's
    /// line numbers drop it, it holds a table's cells, or it is a reference marker in `llm` mode.
    fn role_of(&self, dom: &Dom, id: NodeId, element: &Element) -> Role {
        // Line numbers in a code block are not code.
        if self.pre.is_some() && code::is_gutter(element) {
            return Role::Dropped;
        }
        if self.holders.contains(&id) {
            return Role::Inline;
        }
        match role(dom, id) {
            // A reference marker needs no superscript to read as one, and costs tokens.
            Role::Style(Style::Superscript)
                if self.mode == Mode::Llm && role::is_reference_marker(dom, id) =>
            {
                Role::Inline
            }
            // A text area is nothing in `llm` mode, wherever it is.
            Role::Textarea if self.mode == Mode::Llm => Role::Dropped,
            role => role,
        }
    }

    /// Starts an element by its role where it stands.
    fn enter_element(&mut self, dom: &Dom, id: NodeId, element: &Element) -> Visit {
        let role = self.role_of(dom, id, element);
        let leave = match self.role_here(role) {
            Role::Dropped => return Visit::Skip,
            Role::Block => {
                self.end_block();
                Some(Leave::Block)
            }
            Role::Heading(level) => {
                self.enter_heading(id, level);
                Some(Leave::Heading)
            }
            Role::Link if self.pre.is_some() => self.enter_pre_link(dom, id, element),
            Role::Link => match self.enter_link(dom, id, element) {
                Entry::Link => Some(Leave::Link),
                Entry::Text => None,
                Entry::Dropped | Entry::Named => return Visit::Skip,
            },
            Role::Inline => None,
            Role::Style(style) => {
                self.open(style);
                Some(Leave::Style(style))
            }
            Role::Code => self.enter_styled_code_block(dom, id, element).or_else(|| {
                self.enter_code();
                Some(Leave::Code)
            }),
            Role::Marked(open, close) => {
                self.push_kept(open);
                Some(Leave::Marked(close))
            }
            Role::Space => {
                self.space();
                Some(Leave::Space)
            }
            Role::LineBreak => {
                self.hard_break();
                None
            }
            Role::ThematicBreak => {
                self.thematic_break();
                None
            }
            Role::Pre => Some(self.enter_pre(dom, id)),
            Role::InlinePre => Some(self.enter_inline_pre(dom, id, element)),
            Role::Table => Some(self.enter_table(dom, id, element)),
            Role::Row => Some(self.enter_row(dom, id)),
            Role::Cell(header) => Some(self.enter_cell(element, header)),
            Role::RowGroup | Role::Caption => Some(Leave::Block),
            Role::CellBreak => {
                self.hard_break();
                Some(Leave::CellBreak)
            }
            Role::CellList(ordered) => Some(self.enter_cell_list(dom, id, element, ordered)),
            Role::CellItem => Some(self.enter_cell_item(element)),
            Role::CellJoin => Some(self.enter_cell_join()),
            Role::Quote => Some(self.enter_quote()),
            Role::List(ordered) => Some(self.enter_list(element, ordered)),
            Role::Item => Some(self.enter_item(dom, id, element)),
            Role::Definitions => Some(self.enter_definitions()),
            Role::Term => Some(self.enter_term()),
            Role::Definition => Some(self.enter_definition()),
            Role::Image => {
                self.image(dom, id, element);
                return Visit::Skip;
            }
            Role::Media => {
                self.media(dom, id, element);
                return Visit::Skip;
            }
            Role::Svg => {
                if let Some(name) = media::svg_name(dom, id, element) {
                    self.push_text(&name);
                }
                return Visit::Skip;
            }
            Role::Summary => {
                self.end_block();
                self.open(Style::Strong);
                Some(Leave::Summary)
            }
            Role::Button if self.mode == Mode::Llm && self.heading.is_none() => {
                return Visit::Skip;
            }
            Role::Button => None,
            Role::Textarea => Some(self.enter_textarea(dom, id)),
            Role::Math => {
                if self.math(dom, id, element) {
                    return Visit::Skip;
                }
                None
            }
        };
        Visit::Content(leave)
    }

    /// Enters a list inside a table cell: its items go on lines of their own, numbered when
    /// it is ordered.
    fn enter_cell_list(
        &mut self,
        dom: &Dom,
        id: NodeId,
        element: &Element,
        ordered: bool,
    ) -> Leave {
        self.hard_break();
        let counter = ordered.then(|| CellCounter::new(dom, id, element));
        self.cell_lists.push(counter);
        Leave::CellList
    }

    /// Enters an item of a list inside a table cell, on a line of its own after its number or
    /// a dash.
    fn enter_cell_item(&mut self, element: &Element) -> Leave {
        self.hard_break();
        let value = element.attr("value").and_then(container::parse_integer);
        match self.cell_lists.last_mut() {
            Some(Some(counter)) => {
                let number = counter.take(value);
                self.push_kept(&format!("{number}. "));
            }
            _ => self.push_kept("- "),
        }
        Leave::CellBreak
    }

    /// Enters a cell of a table nested in a data table's cell: after the row's other cells on
    /// the same line, joined by `; `.
    fn enter_cell_join(&mut self) -> Leave {
        self.pending_space = None;
        if self.line_has_content() {
            self.push_kept(";");
            self.space();
        }
        Leave::Space
    }

    /// Queues an element's content: its shadow root in place of its children, a slot's
    /// assigned children, a figure's children with the captions last, or its children.
    fn push_content(&mut self, dom: &Dom, id: NodeId, element: &Element, stack: &mut Vec<Step>) {
        if let Some(root) = dom.shadow_root(id) {
            // A shadow root shows in place of its host's children.
            self.hosts.push(Host::new(id));
            stack.push(Step::Leave(Leave::Host));
            push_children(dom, root, stack);
        } else if let Some(assigned) = self.slot(dom, element) {
            // The host's children belong to the context around the host, so while they are
            // written the host is not current; a slot among them is not its own.
            if let Some(host) = self.hosts.pop() {
                stack.push(Step::Leave(Leave::ReturnToHost(host)));
            }
            for child in assigned.into_iter().rev() {
                stack.push(Step::Enter(child));
            }
        } else if element.html_name().is_some_and(|name| &**name == "figure") {
            push_figure_children(dom, id, stack);
        } else {
            push_children(dom, id, stack);
        }
    }

    /// Finishes an element whose content has been written.
    fn leave(&mut self, dom: &Dom, leave: Leave) {
        match leave {
            Leave::Block => self.end_block(),
            Leave::Heading => self.leave_heading(),
            Leave::Link => self.leave_link(),
            Leave::Summary => {
                self.end_block();
                self.close(Style::Strong);
            }
            Leave::Host => {
                self.hosts.pop();
            }
            Leave::ReturnToHost(host) => self.hosts.push(host),
            Leave::Table => self.leave_table(),
            Leave::NestedTable => self.leave_nested_table(),
            Leave::TableInParts => self.leave_table_in_parts(),
            Leave::Cell => self.leave_cell(),
            Leave::CellBreak => self.hard_break(),
            Leave::CellList => {
                self.cell_lists.pop();
                self.hard_break();
            }
            Leave::Pre => self.leave_pre(),
            Leave::Quote => {
                self.end_block();
                self.containers.close_quote();
            }
            Leave::List => self.leave_list(),
            Leave::Item(item) => self.leave_item(dom, item),
            Leave::Definitions => {
                self.end_block();
                self.containers.close_definitions();
            }
            Leave::Term => self.leave_term(),
            Leave::Definition => {
                self.end_block();
                self.containers.close_definition();
            }
            Leave::Style(style) => self.close(style),
            Leave::Code => self.leave_code(),
            Leave::Space => self.space(),
            Leave::OneLinePre(around) => self.leave_one_line_pre(around),
            Leave::CellPre(around) => self.leave_cell_pre(around),
            Leave::SpanPre(styles) => self.leave_span_pre(styles),
            Leave::PreLink(start, destination) => self.leave_pre_link(start, destination),
            Leave::Marked(mark) => self.push_kept(mark),
        }
    }

    /// Ends the last block and renders the Markdown.
    fn finish(mut self) -> Built {
        self.end_block();
        let (markdown, count, out_of_range) = std::mem::take(&mut self.containers).finish();
        for _ in 0..out_of_range {
            self.warn(WarningCode::ListNumberOutOfRange);
        }
        Built {
            markdown,
            count,
            warnings: self.warnings,
        }
    }
}

/// Pushes the children of a `<figure>` so that they are visited in order, but its captions
/// last.
fn push_figure_children(dom: &Dom, id: NodeId, stack: &mut Vec<Step>) {
    let is_caption = |c: NodeId| {
        dom.element(c)
            .and_then(Element::html_name)
            .is_some_and(|name| &**name == "figcaption")
    };
    for captions in [true, false] {
        let mut child = dom.node(id).last_child;
        while let Some(c) = child {
            if is_caption(c) == captions {
                stack.push(Step::Enter(c));
            }
            child = dom.node(c).prev_sibling;
        }
    }
}

/// Queues the children of `id`, in order: one step, which enters each child in turn.
fn push_children(dom: &Dom, id: NodeId, stack: &mut Vec<Step>) {
    if let Some(first) = dom.node(id).first_child {
        stack.push(Step::EnterWithSiblings(first));
    }
}

#[cfg(test)]
mod tests {
    use crate::{Mode, Options, convert};

    #[test]
    fn white_space_between_children_leaves_the_default_slot_to_its_fallback() {
        let html = concat!(
            r#"<div><template shadowrootmode="open"><p><slot>Fallback text</slot></p>"#,
            r#"<p><slot name="other"></slot></p></template>"#,
            "\n  <span slot=\"other\">Named</span>\n</div>",
        );
        let markdown = convert(html, &Options::new().with_mode(Mode::Full))
            .unwrap()
            .into_markdown();
        assert_eq!(markdown, "Fallback text\n\nNamed\n");
    }

    #[test]
    fn link_titles_are_kept_in_full_mode_only() {
        let html = r#"<p><a href="https://ex.com/" title="Home">x</a></p>"#;
        let markdown = |mode| {
            convert(html, &Options::new().with_mode(mode))
                .unwrap()
                .into_markdown()
        };
        assert_eq!(markdown(Mode::Full), "[x](https://ex.com/ \"Home\")\n");
        assert_eq!(markdown(Mode::Llm), "[x](https://ex.com/)\n");
    }

    #[test]
    fn llm_mode_drops_controls_dialogs_and_aria_hidden_content() {
        let html = concat!(
            "<h2>Question <button>+</button></h2><p>a <button>Buy</button> b</p>",
            "<textarea>typed</textarea><dialog open><p>Modal</p></dialog>",
            r#"<p>c <span aria-hidden="true">icon</span></p>"#,
        );
        let markdown = |mode| {
            convert(html, &Options::new().with_mode(mode))
                .unwrap()
                .into_markdown()
        };
        assert_eq!(
            markdown(Mode::Full),
            "## Question +\n\na Buy b\n\n```\ntyped\n```\n\nModal\n\nc icon\n"
        );
        assert_eq!(markdown(Mode::Llm), "## Question +\n\na b\n\nc\n");
    }

    #[test]
    fn column_alignment_is_kept_in_full_mode_only() {
        let html = r#"<table><tr><th align="right">a</th><th>b</th></tr><tr><td>1</td><td>2</td></tr></table>"#;
        let markdown = |mode| {
            convert(html, &Options::new().with_mode(mode))
                .unwrap()
                .into_markdown()
        };
        assert_eq!(
            markdown(Mode::Full),
            "| a | b |\n| ---: | --- |\n| 1 | 2 |\n"
        );
        assert_eq!(markdown(Mode::Llm), "| a | b |\n| --- | --- |\n| 1 | 2 |\n");
    }
}
