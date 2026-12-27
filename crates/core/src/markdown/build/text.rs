//! Text, styles and whitespace of the current block, code spans, line breaks, and the end of
//! a block.

use crate::Mode;
use crate::markdown::{Block, Inline, Style, Styles, link};

use super::Builder;
use super::links::Wrap;

/// Where a pending space goes. Whitespace collapses into its first character, which stays where
/// it is: outside a code span or inside it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Space {
    Outside,
    InCode,
    /// At the end of the code span last written: it stays there, even when more code follows.
    AfterCode,
}

/// How many bytes at the start of `text` go in as they are: none collapses, is dropped or
/// changes, and every space is a single one between such characters. Each character that can
/// stop the run is ASCII, or one of the few that `llm` changes, so bytes are enough.
fn kept_prefix(text: &[u8], llm: bool) -> usize {
    let stops = |at: usize| match text.get(at) {
        None => true,
        Some(&b) => {
            b <= b' '
                || b == 0x7f
                || (llm
                    && matches!(b, 0xc2 | 0xe2 | 0xef)
                    && llm_changes(text.get(at..).unwrap_or_default()))
        }
    };
    let mut at = 0;
    while let Some(&b) = text.get(at) {
        let kept = match b {
            b' ' => at > 0 && !stops(at + 1),
            _ => !stops(at),
        };
        if !kept {
            break;
        }
        at += 1;
    }
    at
}

/// Whether `text` starts with a character that `llm` changes: it turns no-break spaces into
/// spaces and drops zero-width spaces, word joiners, byte-order marks and soft hyphens.
fn llm_changes(text: &[u8]) -> bool {
    matches!(
        text,
        [0xc2, 0xa0 | 0xad, ..]
            | [0xe2, 0x80, 0x8b, ..]
            | [0xe2, 0x81, 0xa0, ..]
            | [0xef, 0xbb, 0xbf, ..]
    )
}

impl Builder {
    pub(super) fn open(&mut self, style: Style) {
        if let Some(depth) = self.style_depth.get_mut(style as usize) {
            *depth = depth.saturating_add(1);
            self.styles = self.styles.with(style);
        }
    }

    pub(super) fn close(&mut self, style: Style) {
        if let Some(depth) = self.style_depth.get_mut(style as usize) {
            *depth = depth.saturating_sub(1);
            if *depth == 0 {
                self.styles = self.styles.without(style);
            }
        }
    }

    pub(super) fn push_text(&mut self, text: &str) {
        if let Some(pre) = &mut self.pre {
            // Code keeps its text as it is, but for control characters other than tabs and
            // newlines; a carriage return shows as a space.
            pre.text.extend(
                text.chars()
                    .map(|ch| if ch == '\r' { ' ' } else { ch })
                    .filter(|&ch| !ch.is_ascii_control() || matches!(ch, '\t' | '\n')),
            );
            return;
        }
        let llm = self.mode == Mode::Llm;
        let mut rest = text;
        loop {
            if !self.started {
                rest = rest.trim_start_matches('\u{feff}');
            }
            // Text kept as it is goes in at once, up to the next character that is not.
            let (kept, special) = rest
                .split_at_checked(kept_prefix(rest.as_bytes(), llm))
                .unwrap_or((rest, ""));
            if !kept.is_empty() {
                self.push_kept(kept);
            }
            let mut chars = special.chars();
            let Some(ch) = chars.next() else {
                return;
            };
            rest = chars.as_str();
            // HTML whitespace collapses, and `llm` turns no-break spaces into spaces first. The
            // rest is dropped: NUL, DEL and the C0 controls that are not whitespace, and in `llm`
            // zero-width spaces, word joiners, byte-order marks and soft hyphens.
            if matches!(ch, '\t' | '\n' | '\u{c}' | '\r' | ' ' | '\u{a0}') {
                self.space();
            }
        }
    }

    /// An image's alt text, in place of the image. An image stands apart from the text around
    /// it, so alt text that would join a word before or after it is a word of its own; but alt
    /// text of one character is a glyph, such as a drop cap, and stays in its word. In code it
    /// is written as it is.
    pub(super) fn push_alt(&mut self, alt: &str) {
        let word = |ch: Option<char>| ch.is_some_and(char::is_alphanumeric);
        let apart =
            self.pre.is_none() && self.code.is_none() && alt.trim().chars().nth(1).is_some();
        if apart && word(alt.chars().next()) && word(self.last_char()) {
            self.space();
        }
        self.push_text(alt);
        // Text after the alt text stands apart from its last word or the end of its sentence.
        let end = alt.trim_end().chars().next_back();
        self.after_alt_word = apart && (word(end) || end.is_some_and(|ch| ".!?…".contains(ch)));
    }

    /// The last character of the current line's text, if its content ends in text.
    fn last_char(&self) -> Option<char> {
        if !self.run.is_empty() {
            return self.run.chars().next_back();
        }
        match self.items.last() {
            Some(Inline::Text(text, _) | Inline::Code(text, _)) => text.chars().next_back(),
            _ => None,
        }
    }

    /// Text that stays as it is, after the pending space if there is one.
    #[inline]
    pub(super) fn push_kept(&mut self, text: &str) {
        self.started = true;
        if self.after_alt_word {
            self.after_alt_word = false;
            if self.pending_space.is_none()
                && text.chars().next().is_some_and(char::is_alphanumeric)
            {
                self.space();
            }
        }
        // Most text continues the run, in the same styles; a space pending there is outside
        // code.
        if self.code.is_none() && !self.run.is_empty() && self.run_styles == self.styles {
            if self.pending_space.take().is_some() {
                self.run.push(' ');
            }
            self.run.push_str(text);
            return;
        }
        self.push_kept_elsewhere(text);
    }

    /// Text that does not continue the run: in code, in other styles, or first on its line.
    fn push_kept_elsewhere(&mut self, text: &str) {
        let styles = match &self.code {
            Some((_, styles)) => *styles,
            None => self.styles,
        };
        self.push_pending_space(styles);
        match &mut self.code {
            Some((code, _)) => code.push_str(text),
            None => self.push_run(text, styles),
        }
    }

    /// Writes the pending space, before content in these styles.
    pub(super) fn push_pending_space(&mut self, styles: Styles) {
        match self.pending_space.take() {
            // The space gets the styles on both sides of it, so it never stands at the inner
            // edge of a styled span: `a<b> bold </b>b` is `a **bold** b`.
            Some(Space::Outside) => {
                if let Some(before) = self.last_styles() {
                    self.push_run(" ", before.intersection(styles));
                }
            }
            Some(Space::InCode) => match (&mut self.code, self.items.last_mut()) {
                (Some((code, _)), _) | (None, Some(Inline::Code(code, _))) => code.push(' '),
                _ => {}
            },
            Some(Space::AfterCode) => {
                if let Some(Inline::Code(code, _)) = self.items.last_mut() {
                    code.push(' ');
                }
            }
            None => {}
        }
    }

    /// The styles of the content last on the current line, if there is any.
    fn last_styles(&self) -> Option<Styles> {
        if !self.run.is_empty() {
            return Some(self.run_styles);
        }
        match self.items.last() {
            Some(Inline::Text(_, styles) | Inline::Code(_, styles) | Inline::Image(_, styles)) => {
                Some(*styles)
            }
            _ => None,
        }
    }

    fn push_run(&mut self, text: &str, styles: Styles) {
        if self.run.is_empty() || self.run_styles != styles {
            self.end_run();
            self.run_styles = styles;
        }
        self.run.push_str(text);
    }

    /// Moves the run into the block's items.
    pub(super) fn end_run(&mut self) {
        if self.run.is_empty() {
            return;
        }
        let text = std::mem::take(&mut self.run);
        match self.items.last_mut() {
            Some(Inline::Text(last, styles)) if *styles == self.run_styles => last.push_str(&text),
            _ => self.items.push(Inline::Text(text, self.run_styles)),
        }
    }

    /// Whether the current line has content, so that whitespace after it can become a space.
    pub(super) fn line_has_content(&self) -> bool {
        !self.run.is_empty()
            || self.code.as_ref().is_some_and(|(code, _)| !code.is_empty())
            || matches!(
                self.items.last(),
                Some(Inline::Text(..) | Inline::Code(..) | Inline::Image(..))
            )
    }

    /// Whitespace at the start of a line is dropped, here and after a hard break.
    #[inline]
    pub(super) fn space(&mut self) {
        if self.pending_space.is_none() && self.line_has_content() {
            self.pending_space = Some(if self.code.is_some() {
                Space::InCode
            } else {
                Space::Outside
            });
        }
    }

    pub(super) fn enter_code(&mut self) {
        self.code_depth = self.code_depth.saturating_add(1);
        if self.code.is_none() {
            self.code = Some((String::new(), self.styles));
        }
    }

    pub(super) fn leave_code(&mut self) {
        self.code_depth = self.code_depth.saturating_sub(1);
        if self.code_depth > 0 {
            return;
        }
        let Some((code, styles)) = self.code.take() else {
            return;
        };
        if code.is_empty() {
            // Nothing to show: a space pending inside it goes outside.
            if self.pending_space == Some(Space::InCode) {
                self.pending_space = Some(Space::Outside);
            }
            return;
        }
        if self.pending_space == Some(Space::InCode) {
            self.pending_space = Some(Space::AfterCode);
        }
        self.push_code(code, styles);
    }

    pub(super) fn push_code(&mut self, code: String, styles: Styles) {
        self.end_run();
        // Code spans in a row would run into each other, so they become one.
        match self.items.last_mut() {
            Some(Inline::Code(last, last_styles)) if *last_styles == styles => last.push_str(&code),
            _ => self.items.push(Inline::Code(code, styles)),
        }
    }

    /// A `<br>`, with the whitespace around it dropped. It is ignored at the start of a block,
    /// and a second one with nothing but whitespace since the first ends the paragraph.
    pub(super) fn hard_break(&mut self) {
        if let Some(pre) = &mut self.pre {
            pre.text.push('\n');
            return;
        }
        // In a cell, breaks only separate content.
        if self.cell.is_some() && !self.line_has_content() {
            self.pending_space = None;
            return;
        }
        self.pending_space = None;
        self.end_run();
        if self.line_has_content() {
            self.items.push(Inline::HardBreak);
        } else {
            self.end_block();
        }
    }

    pub(super) fn thematic_break(&mut self) {
        self.end_block();
        self.containers.push(Block::ThematicBreak);
        self.started = true;
    }

    /// Ends the current block. A trailing hard break and pending whitespace are dropped, and an
    /// empty block yields nothing.
    pub(super) fn end_block(&mut self) {
        // In a code block, a block boundary starts a new line.
        if let Some(pre) = &mut self.pre {
            if !pre.text.is_empty() && !pre.text.ends_with('\n') {
                pre.text.push('\n');
            }
            return;
        }
        self.pending_space = None;
        self.end_run();
        if self.items.last() == Some(&Inline::HardBreak) {
            self.items.pop();
        }
        if self.items.is_empty() {
            return;
        }
        // A link waiting for its first block with text has had it. (Images in it keep a link
        // of their own anyway.)
        if let Some(active) = &mut self.active
            && active.wrap == Wrap::FirstText
            && self.items.iter().any(|item| {
                matches!(item, Inline::Text(..) | Inline::Code(..))
                    && item.styles().link() == Some(active.id)
            })
        {
            active.wrap = Wrap::Done;
            self.styles = self.styles.with_link(None);
        }
        let items = link::group(std::mem::take(&mut self.items), &self.targets);
        if self.term {
            self.containers.push_term(items);
            return;
        }
        self.containers.push(match self.heading {
            Some(level) => Block::Heading(level, items),
            None => Block::Paragraph(items),
        });
    }
}
