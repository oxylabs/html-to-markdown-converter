//! DOM → Markdown: a small Markdown tree built by an iterative walk; each top-level block is
//! rendered as soon as it is finished.

mod build;
mod code;
mod container;
mod css;
mod emphasis;
mod escape;
mod header;
mod link;
mod media;
mod openers;
mod render;
mod stylesheet;
mod table;
mod visibility;

use std::num::NonZeroU32;

pub(crate) use build::{Built, Settings, build};
pub(crate) use header::front_matter;
pub(crate) use link::{Image, Link};
pub(crate) use openers::Openers;
pub(crate) use table::{Align, Cell, Row, Section, Table};
pub(crate) use visibility::{Hidden, hidden_by_page, mark_hidden};

/// A block of the Markdown tree.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Block {
    /// A paragraph; its whitespace is already collapsed. It neither starts nor ends with a hard
    /// break, and has no two hard breaks in a row.
    Paragraph(Vec<Inline>),
    /// A heading of level 1 to 6. It is one line: it has no hard breaks.
    Heading(u8, Vec<Inline>),
    /// A thematic break, from `<hr>`.
    ThematicBreak,
    /// A list.
    List(List),
    /// A group of a definition list: terms, then definitions.
    Definitions(Definitions),
    /// A code block: its info string, and its code, which ends with a newline.
    Code(Option<String>, String),
    /// A blockquote. It has at least one block.
    Quote(Vec<Block>),
    /// A data table.
    Table(Table),
}

/// A list. It has at least one item; its items are numbered when it is ordered.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct List {
    /// Its items, and the blocks in them, are separated by blank lines.
    pub(crate) loose: bool,
    pub(crate) items: Vec<ListItem>,
}

impl List {
    pub(crate) fn ordered(&self) -> bool {
        self.items.first().is_some_and(|item| item.number.is_some())
    }
}

/// A list item. It has at least one block.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct ListItem {
    /// Its number, in an ordered list.
    pub(crate) number: Option<u64>,
    /// Whether it is a task item, and the task is done.
    pub(crate) task: Option<bool>,
    pub(crate) blocks: Vec<Block>,
}

/// A group of a definition list.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Definitions {
    /// Each term is one line.
    pub(crate) terms: Vec<Vec<Inline>>,
    /// Each definition has at least one block.
    pub(crate) definitions: Vec<Vec<Block>>,
}

/// Inline content of a block.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Inline {
    /// Text as it reads, with its styles; the renderer escapes it.
    Text(String, Styles),
    /// The content of a code span, with the styles around it.
    Code(String, Styles),
    /// A link, with the styles around it; its content has the styles inside it.
    Link(Box<Link>, Styles),
    /// An image, with its styles.
    Image(Box<Image>, Styles),
    /// A hard line break, from `<br>`.
    HardBreak,
    /// A table written inside a cell of an HTML table, as cleaned HTML.
    Html(String),
}

impl Inline {
    /// The item's styles; a hard break and a table have none.
    pub(crate) fn styles(&self) -> Styles {
        match self {
            Inline::Text(_, styles)
            | Inline::Code(_, styles)
            | Inline::Link(_, styles)
            | Inline::Image(_, styles) => *styles,
            Inline::HardBreak | Inline::Html(_) => Styles::default(),
        }
    }

    fn styles_mut(&mut self) -> Option<&mut Styles> {
        match self {
            Inline::Text(_, styles)
            | Inline::Code(_, styles)
            | Inline::Link(_, styles)
            | Inline::Image(_, styles) => Some(styles),
            Inline::HardBreak | Inline::Html(_) => None,
        }
    }
}

/// An inline style.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Style {
    Strong,
    Emphasis,
    Strikethrough,
    Subscript,
    Superscript,
}

impl Style {
    /// Every style, in the order that breaks ties: of two spans that start and end together,
    /// the one listed first opens outside the other.
    pub(crate) const ALL: [Style; 5] = [
        Style::Strong,
        Style::Emphasis,
        Style::Strikethrough,
        Style::Subscript,
        Style::Superscript,
    ];

    fn bit(self) -> u8 {
        1 << self as u8
    }
}

/// Names a link while its block is built: content with the same id goes into one link.
pub(crate) type LinkId = NonZeroU32;

/// A set of styles and, while a block is built, the link that content is part of. Content in
/// different links never merges, and whitespace between them goes in neither.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Styles {
    bits: u8,
    link: Option<LinkId>,
}

impl Styles {
    pub(crate) fn contains(self, style: Style) -> bool {
        self.bits & style.bit() != 0
    }

    #[must_use]
    pub(crate) fn with(self, style: Style) -> Styles {
        Styles {
            bits: self.bits | style.bit(),
            ..self
        }
    }

    #[must_use]
    pub(crate) fn without(self, style: Style) -> Styles {
        Styles {
            bits: self.bits & !style.bit(),
            ..self
        }
    }

    /// The styles in both, and the link if both have the same one.
    #[must_use]
    pub(crate) fn intersection(self, other: Styles) -> Styles {
        Styles {
            bits: self.bits & other.bits,
            link: self.link.filter(|_| self.link == other.link),
        }
    }

    pub(crate) fn link(self) -> Option<LinkId> {
        self.link
    }

    #[must_use]
    pub(crate) fn with_link(self, link: Option<LinkId>) -> Styles {
        Styles { link, ..self }
    }

    /// The styles not in `other`, with no link.
    #[must_use]
    fn difference(self, other: Styles) -> Styles {
        Styles {
            bits: self.bits & !other.bits,
            link: None,
        }
    }
}
