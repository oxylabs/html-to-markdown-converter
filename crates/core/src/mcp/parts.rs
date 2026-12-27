//! Long Markdown in parts, so that each result stays small enough for a client to show in
//! full (some MCP clients warn above 10,000 tokens).
//! Parts end between blocks where they can, and the caller asks for the next part by its byte
//! offset (`start`).

/// The most bytes in one part: about 6,000 tokens of English, under the 10,000 tokens above
/// which a client warns (other scripts take more bytes per token, so fewer tokens still).
pub(crate) const PART_BYTES: usize = 24_000;

/// One part of the Markdown.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Part<'a> {
    pub(crate) text: &'a str,
    /// Where the part starts and ends, as byte offsets into the whole Markdown.
    pub(crate) start: usize,
    pub(crate) end: usize,
    /// The whole Markdown's length in bytes.
    pub(crate) total: usize,
    /// The part's number, from 1, and how many parts there are.
    pub(crate) number: usize,
    pub(crate) count: usize,
}

/// The part of `markdown` that starts at `start`, moved back to a character boundary.
pub(crate) fn part(markdown: &str, start: usize) -> Result<Part<'_>, String> {
    let total = markdown.len();
    if start >= total && !(start == 0 && total == 0) {
        return Err(format!(
            "start {start} is past the end: the Markdown has {total} bytes"
        ));
    }
    let start = floor_char_boundary(markdown, start);
    let end = cut(markdown, start);
    // The parts are those that start before `start`, and those from `start` on, which is a
    // part's start too when the caller gave one.
    let mut before = 0;
    let mut at = 0;
    while at < start {
        before += 1;
        at = cut(markdown, at);
    }
    let mut after = 0;
    let mut at = start;
    while at < total {
        after += 1;
        at = cut(markdown, at);
    }
    Ok(Part {
        text: markdown.get(start..end).unwrap_or_default(),
        start,
        end,
        total,
        number: before + 1,
        count: (before + after).max(1),
    })
}

/// Where the part from `start` ends: after the last blank line within the limit, else after
/// the last line break, else at the limit.
fn cut(markdown: &str, start: usize) -> usize {
    let limit = start.saturating_add(PART_BYTES);
    if limit >= markdown.len() {
        return markdown.len();
    }
    let limit = floor_char_boundary(markdown, limit);
    let window = markdown.get(start..limit).unwrap_or_default();
    // A break in the first half would make a short part; a long block is cut instead.
    let half = window.len() / 2;
    let after = |found: Option<usize>, length: usize| {
        found.filter(|&at| at >= half).map(|at| start + at + length)
    };
    after(window.rfind("\n\n"), 2)
        .or_else(|| after(window.rfind('\n'), 1))
        .unwrap_or(limit)
}

fn floor_char_boundary(text: &str, mut index: usize) -> usize {
    index = index.min(text.len());
    while !text.is_char_boundary(index) {
        index -= 1;
    }
    index
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_markdown_is_one_part() {
        let part = part("# Title\n\nText.\n", 0).unwrap();
        assert_eq!((part.number, part.count, part.end), (1, 1, 15));
        assert_eq!(part.text, "# Title\n\nText.\n");
    }

    #[test]
    fn long_markdown_is_cut_between_blocks_and_the_parts_join_up() {
        let block = format!("{}\n\n", "word ".repeat(199));
        let markdown = block.repeat(200);
        let mut joined = String::new();
        let mut start = 0;
        let mut numbers = Vec::new();
        while start < markdown.len() {
            let part = part(&markdown, start).unwrap();
            assert!(part.text.len() <= PART_BYTES);
            assert!(part.text.ends_with("\n\n"), "cut between blocks");
            joined.push_str(part.text);
            numbers.push((part.number, part.count));
            start = part.end;
        }
        assert_eq!(joined, markdown);
        let count = numbers.len();
        assert!(count > 1);
        assert_eq!(numbers.first(), Some(&(1, count)));
        assert_eq!(numbers.last(), Some(&(count, count)));
    }

    #[test]
    fn a_block_longer_than_a_part_is_cut_on_a_character_boundary() {
        let markdown = "é".repeat(PART_BYTES);
        let first = part(&markdown, 0).unwrap();
        assert!(first.text.len() <= PART_BYTES && first.end.is_multiple_of(2));
        let second = part(&markdown, first.end + 1).unwrap();
        assert_eq!(
            second.start, first.end,
            "moved back to a character boundary"
        );
        assert!(part(&markdown, markdown.len()).is_err());
    }

    #[test]
    fn a_part_from_any_start_is_never_numbered_past_the_parts_left() {
        let block = format!("{}\n\n", "word ".repeat(199));
        let markdown = block.repeat(200);
        for start in [1, 53, PART_BYTES - 1, PART_BYTES + 7, markdown.len() - 1] {
            let mut at = start;
            let mut last = None;
            while at < markdown.len() {
                let part = part(&markdown, at).unwrap();
                // The next part's number, which the result names, is one of the parts too.
                let next = if part.end < part.total { 1 } else { 0 };
                assert!(part.number + next <= part.count, "{start}: {part:?}");
                last = Some((part.number, part.count));
                at = part.end;
            }
            assert_eq!(last.map(|(number, count)| number == count), Some(true));
        }
    }
}
