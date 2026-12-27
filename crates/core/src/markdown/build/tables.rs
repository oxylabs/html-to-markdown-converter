//! Tables: simple data tables become pipe tables; data tables with merged cells, tables inside
//! or code of several lines in a cell become cleaned HTML; layout tables become their cells'
//! content.

use crate::dom::{Dom, Element, NodeId, NodeKind};
use crate::markdown::{Align, Cell, Inline, Section, container, link, table};
use crate::{Mode, WarningCode};

use super::role::{Role, role};
use super::{Builder, Leave, OuterCell};

/// What a table is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TableKind {
    /// Used to lay out a page: its cells are written as blocks.
    Layout,
    /// A data table, written as a pipe table.
    Pipe,
    /// A data table with merged cells or tables inside, which pipe tables cannot show: written
    /// as cleaned HTML.
    Html,
}

/// How many data tables deep a table is written inside its cell; deeper ones are written as
/// their cells' text, so that output stays proportional to input.
const MAX_TABLE_NESTING: usize = 8;

/// The children of `parent`, in order.
fn children(dom: &Dom, parent: NodeId) -> impl Iterator<Item = NodeId> + '_ {
    let mut child = dom.node(parent).first_child;
    std::iter::from_fn(move || {
        let c = child?;
        child = dom.node(c).next_sibling;
        Some(c)
    })
}

/// The rows of a table, in order, those of its row groups included.
fn direct_rows(dom: &Dom, table: NodeId) -> Vec<NodeId> {
    let mut rows = Vec::new();
    for part in children(dom, table) {
        match role(dom, part) {
            Role::RowGroup => {
                rows.extend(children(dom, part).filter(|&row| role(dom, row) == Role::Row));
            }
            Role::Row => rows.push(part),
            _ => {}
        }
    }
    rows
}

/// What a table is. Layout: `role` is `presentation` or `none`; it holds a table but no header
/// cell, header row group or caption, or a cell holds a code block; it has one cell; it has
/// `border`, `cellpadding` or `cellspacing` set to 0 and no header cell, header row group or
/// caption; it has one
/// column and a cell with blocks or more than 200 characters; it has one row and a cell with
/// blocks; a cell holds a heading or a list of more than 3 items, unless the table is headed
/// and that cell spans all its columns (a row that labels a group of rows, or holds the table's
/// notes); or a cell holds two paragraphs and the table is not headed or holds a code block (a
/// headed table's cells hold them as values, such as a name and its symbol; a code block, whose
/// lines a pipe table cannot keep, is an example laid out). Otherwise data: HTML when it holds a
/// table. Merged cells make a data table HTML when it closes, unless they only space empty
/// cells.
fn classify_table(dom: &Dom, table: NodeId, element: &Element) -> TableKind {
    let role_attribute = element
        .attr("role")
        .map(|role| role.trim().to_ascii_lowercase());
    if matches!(role_attribute.as_deref(), Some("presentation" | "none")) {
        return TableKind::Layout;
    }
    let (mut rows, mut columns, mut width) = (0usize, 0usize, 0u64);
    let (mut any_blocks, mut any_long) = (false, false);
    // The narrowest span of the cells that read as layout: a heading or a long list.
    let mut layout_span: Option<u64> = None;
    // A cell holds two paragraphs: layout when nothing heads the table.
    let mut paragraphs = false;
    // A table inside.
    let mut nested = false;
    // Code blocks show that cells hold examples, as layout does: a code block next to the table
    // it produces.
    let mut any_code = false;
    // Header cells, a header row group or a caption: what data tables have.
    let mut headed = children(dom, table).any(|part| {
        role(dom, part) == Role::Caption
            || dom
                .element(part)
                .and_then(Element::html_name)
                .is_some_and(|name| &**name == "thead")
    });
    for row in direct_rows(dom, table) {
        let (mut cells, mut slots) = (0, 0u64);
        for cell in children(dom, row) {
            let Role::Cell(header) = role(dom, cell) else {
                continue;
            };
            headed |= header;
            cells += 1;
            let span = dom
                .element(cell)
                .and_then(|element| element.attr("colspan"))
                .and_then(container::parse_integer)
                .filter(|&n| n > 0)
                .map_or(1, |n| n.unsigned_abs().min(1_000));
            slots += span;
            let stats = cell_stats(dom, cell);
            nested |= stats.table;
            any_code |= stats.code;
            any_blocks |= stats.blocks;
            any_long |= stats.chars > 200;
            if stats.heading || stats.long_list {
                layout_span = Some(layout_span.map_or(span, |narrowest| narrowest.min(span)));
            }
            paragraphs |= stats.paragraphs >= 2;
        }
        if cells > 0 {
            rows += 1;
            columns = columns.max(cells);
            width = width.max(slots);
        }
    }
    // Cells that read as layout make the table layout, unless every one spans a headed table;
    // paragraphs only when nothing heads it or a code block shows examples laid out.
    let layout_cell = layout_span.is_some_and(|span| !(headed && width > 1 && span >= width))
        || (paragraphs && (!headed || any_code));
    // Spacing switched off with presentational attributes, and nothing that heads the data: the
    // way pages were laid out with tables.
    let presentational = ["border", "cellpadding", "cellspacing"]
        .iter()
        .any(|name| element.attr(name).is_some_and(|value| value.trim() == "0"));
    // Page layouts hold tables in tables, without the header cells or captions data tables
    // have; a code block next to the table it produces is an example, laid out.
    let layout = (nested && (!headed || any_code))
        || layout_cell
        || (presentational && !headed)
        || (rows == 1 && columns == 1)
        || (columns == 1 && (any_blocks || any_long))
        || (rows == 1 && any_blocks);
    match (layout, nested) {
        (true, _) => TableKind::Layout,
        (false, true) => TableKind::Html,
        (false, false) => TableKind::Pipe,
    }
}

/// The widest row of a table, in columns: each cell counts its `colspan`.
fn width(dom: &Dom, table: NodeId) -> u64 {
    direct_rows(dom, table)
        .into_iter()
        .map(|row| {
            children(dom, row)
                .filter(|&cell| matches!(role(dom, cell), Role::Cell(_)))
                .map(|cell| {
                    dom.element(cell)
                        .and_then(|element| element.attr("colspan"))
                        .and_then(container::parse_integer)
                        .filter(|&n| n > 0)
                        .map_or(1, |n| n.unsigned_abs().min(1_000))
                })
                .sum::<u64>()
        })
        .max()
        .unwrap_or(0)
}

/// Whether a node shows nothing of its own: whitespace, a comment, or dropped content.
fn is_blank(dom: &Dom, id: NodeId) -> bool {
    match &dom.node(id).kind {
        NodeKind::Text(text) => text.trim_ascii().is_empty(),
        NodeKind::Element(_) => role(dom, id) == Role::Dropped,
        _ => true,
    }
}

/// Whether `table` is one table laid out in parts, as pages build collapsible groups of rows: a
/// layout table each of whose rows holds one cell, which holds nothing but a data table (or
/// nothing at all), with at least two such part tables, all as wide. Returns the elements that
/// only hold the parts (the row groups, rows and cells of the layout table, and the part
/// tables) and whether a part is written as HTML, or `None` when the table is not one in parts.
fn split_parts(dom: &Dom, table: NodeId) -> Option<(Vec<NodeId>, bool)> {
    let mut holders = Vec::new();
    let (mut parts, mut html, mut widest) = (0usize, false, None);
    for part in children(dom, table) {
        let rows = match role(dom, part) {
            Role::RowGroup => {
                holders.push(part);
                children(dom, part)
                    .filter(|&row| !is_blank(dom, row))
                    .collect::<Vec<_>>()
            }
            Role::Row => vec![part],
            Role::Caption => continue,
            _ if is_blank(dom, part) => continue,
            _ => return None,
        };
        for row in rows {
            if role(dom, row) != Role::Row {
                return None;
            }
            let mut cells = children(dom, row).filter(|&cell| !is_blank(dom, cell));
            let (Some(cell), None) = (cells.next(), cells.next()) else {
                return None;
            };
            if !matches!(role(dom, cell), Role::Cell(_)) {
                return None;
            }
            holders.extend([row, cell]);
            let mut inside = children(dom, cell).filter(|&child| !is_blank(dom, child));
            let inner = match (inside.next(), inside.next()) {
                (None, _) => continue,
                (Some(inner), None) if role(dom, inner) == Role::Table => inner,
                _ => return None,
            };
            let element = dom.element(inner)?;
            let kind = classify_table(dom, inner, element);
            let columns = width(dom, inner);
            if kind == TableKind::Layout || widest.is_some_and(|widest| widest != columns) {
                return None;
            }
            widest = Some(columns);
            html |= kind == TableKind::Html;
            parts += 1;
            holders.push(inner);
        }
    }
    (parts >= 2).then_some((holders, html))
}

/// What a table cell holds, for telling layout from data.
#[derive(Default)]
struct CellStats {
    /// Characters of text, a run of whitespace counted as one.
    chars: usize,
    blocks: bool,
    heading: bool,
    paragraphs: usize,
    /// A list of more than 3 items.
    long_list: bool,
    /// Another table.
    table: bool,
    /// A code block.
    code: bool,
}

fn cell_stats(dom: &Dom, cell: NodeId) -> CellStats {
    let mut stats = CellStats::default();
    let mut next = dom.next_in(cell, cell, true);
    while let Some(id) = next {
        let mut descend = true;
        match &dom.node(id).kind {
            NodeKind::Text(text) => {
                let mut space = false;
                for ch in text.chars() {
                    let is_space = ch.is_whitespace();
                    if !is_space || !space {
                        stats.chars += 1;
                    }
                    space = is_space;
                }
            }
            NodeKind::Element(element) => {
                let kind = role(dom, id);
                match kind {
                    Role::Dropped => descend = false,
                    Role::Table => stats.table = true,
                    Role::Pre => stats.code = true,
                    Role::Heading(_) => stats.heading = true,
                    Role::List(_) => {
                        let items = dom
                            .ids_of_children(id)
                            .filter(|&child| role(dom, child) == Role::Item)
                            .count();
                        stats.long_list |= items > 3;
                    }
                    _ => {}
                }
                if element.html_name().is_some_and(|name| &**name == "p") {
                    stats.paragraphs += 1;
                }
                stats.blocks |= kind.is_block();
            }
            _ => {}
        }
        if stats.table {
            break;
        }
        next = dom.next_in(cell, id, descend);
    }
    stats
}

/// A cell's alignment: its `align` attribute, or the last `text-align` in its inline style.
fn alignment(element: &Element) -> Align {
    let named = |value: &str| match value.trim().to_ascii_lowercase().as_str() {
        "left" | "start" => Align::Left,
        "center" => Align::Center,
        "right" | "end" => Align::Right,
        _ => Align::None,
    };
    let from_style = element
        .attr("style")
        .and_then(|style| crate::markdown::css::last_value(style, "text-align"))
        .map(|value| named(&value));
    match element.attr("align").map(named) {
        Some(align) if align != Align::None => align,
        _ => from_style.unwrap_or_default(),
    }
}

impl Builder {
    pub(super) fn in_data_table(&self) -> bool {
        self.tables.last() == Some(&true)
    }

    /// Enters a table: a data table, or a layout table whose cells are blocks. A data table in a
    /// data table's cell is written there, as HTML; the cell's content so far is set aside
    /// until the inner table ends. A layout table there, or one nested too deep, only breaks
    /// the cell's line. A table laid out in parts is one data table, whose rows are the parts'.
    pub(super) fn enter_table(&mut self, dom: &Dom, id: NodeId, element: &Element) -> Leave {
        let kind = classify_table(dom, id, element);
        if kind == TableKind::Layout
            && self.cell.is_none()
            && self.parts.is_none()
            && let Some((holders, html)) = split_parts(dom, id)
        {
            self.end_block();
            self.holders.extend(holders);
            self.parts = Some(None);
            self.tables.push(true);
            self.containers.open_table(html);
            return Leave::TableInParts;
        }
        if self.cell.is_some() {
            if kind == TableKind::Layout || self.outer_cells.len() >= MAX_TABLE_NESTING {
                self.hard_break();
                return Leave::CellBreak;
            }
            self.end_run();
            if let Some(cell) = self.cell.take() {
                self.outer_cells.push(OuterCell {
                    cell,
                    items: std::mem::take(&mut self.items),
                    pending_space: self.pending_space.take(),
                });
            }
            self.tables.push(true);
            self.containers.open_table(true);
            return Leave::NestedTable;
        }
        self.end_block();
        self.tables.push(kind != TableKind::Layout);
        if kind != TableKind::Layout {
            self.containers.open_table(kind == TableKind::Html);
        }
        Leave::Table
    }

    pub(super) fn leave_table(&mut self) {
        self.end_block();
        if self.tables.pop() == Some(true) && self.containers.close_table() {
            self.warn(WarningCode::TableSimplified);
        }
    }

    /// Leaves a table laid out in parts.
    pub(super) fn leave_table_in_parts(&mut self) {
        self.leave_table();
        self.parts = None;
    }

    /// Leaves a table written in a cell: the cell's content resumes, the table's HTML after it.
    pub(super) fn leave_nested_table(&mut self) {
        self.end_block();
        self.tables.pop();
        let (caption, table) = self.containers.take_table();
        let Some(outer) = self.outer_cells.pop() else {
            return;
        };
        self.cell = Some(outer.cell);
        self.items = outer.items;
        self.pending_space = outer.pending_space;
        // The table, or the caption of a table with no content, stands on lines of its own in
        // the cell.
        let content = match table {
            Some(table) => {
                self.containers.require_html();
                vec![Inline::Html(table::html(&table))]
            }
            None => caption,
        };
        if content.is_empty() {
            return;
        }
        if !matches!(self.items.last(), None | Some(Inline::HardBreak)) {
            self.items.push(Inline::HardBreak);
        }
        self.items.extend(content);
        self.items.push(Inline::HardBreak);
    }

    /// Enters a row of a data table; its section comes from the row group around it.
    pub(super) fn enter_row(&mut self, dom: &Dom, id: NodeId) -> Leave {
        self.end_block();
        let parent = dom.node(id).parent;
        let group = parent
            .and_then(|parent| dom.element(parent))
            .and_then(Element::html_name);
        let mut section = match group.map(|name| &**name) {
            Some("thead") => Section::Head,
            Some("tfoot") => Section::Foot,
            _ => Section::Body,
        };
        // In a table laid out in parts, only the first part's header rows head it.
        if let Some(first) = &mut self.parts {
            // The part: the table around the row, through its row group if it has one.
            let part = match group.map(|name| &**name) {
                Some("thead" | "tbody" | "tfoot") => {
                    parent.and_then(|group| dom.node(group).parent)
                }
                _ => parent,
            };
            let first = *first.get_or_insert(part.unwrap_or(id));
            if section == Section::Head && part != Some(first) {
                section = Section::Body;
            }
        }
        // The row group is the row's parent: a `<thead>`, `<tbody>` or `<tfoot>`, or the table.
        self.containers
            .open_row(section, parent.map_or(usize::MAX, NodeId::index));
        Leave::Block
    }

    /// Enters a cell of a data table: one line of inline content.
    pub(super) fn enter_cell(&mut self, element: &Element, header: bool) -> Leave {
        self.end_block();
        let span = |name: &str, max: i64, zero: i64| {
            let value = element
                .attr(name)
                .and_then(container::parse_integer)
                .filter(|&n| n >= 0)
                .unwrap_or(1);
            let value = if value == 0 { zero } else { value.min(max) };
            u32::try_from(value).unwrap_or(1)
        };
        let align = match self.mode {
            Mode::Full => alignment(element),
            Mode::Llm => Align::None,
        };
        self.cell = Some(Cell {
            header,
            colspan: span("colspan", 1_000, 1),
            rowspan: span("rowspan", 65_534, 0),
            align,
            content: Vec::new(),
        });
        Leave::Cell
    }

    pub(super) fn leave_cell(&mut self) {
        self.pending_space = None;
        self.end_run();
        if self.items.last() == Some(&Inline::HardBreak) {
            self.items.pop();
        }
        let items = link::group(std::mem::take(&mut self.items), &self.targets);
        if let Some(mut cell) = self.cell.take() {
            cell.content = items;
            self.containers.push_cell(cell);
        }
    }
}
