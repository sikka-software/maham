//! Markdown editing primitives shared by task descriptions and Docs.
//!
//! Selections are char based because egui's text cursor counts characters,
//! while `String` edits need byte offsets. Middleware between the two lives
//! here so the task editor and the Docs editor cannot drift apart.

/// Wraps the selected characters with `prefix` and `suffix`. An empty
/// selection inserts `placeholder` instead, so the user can type over it.
/// Returns the char range of the wrapped (or inserted) text.
pub(crate) fn wrap_markdown(
    text: &mut String,
    start: usize,
    end: usize,
    prefix: &str,
    suffix: &str,
    placeholder: &str,
) -> (usize, usize) {
    let (start_char, end_char) = clamped_range(text, start, end);
    let start_byte = char_to_byte(text, start_char);
    let end_byte = char_to_byte(text, end_char);
    let selected = text[start_byte..end_byte].to_owned();
    let inner = if selected.is_empty() {
        placeholder.to_owned()
    } else {
        selected
    };
    text.replace_range(start_byte..end_byte, &format!("{prefix}{inner}{suffix}"));
    let inner_start = start_char + prefix.chars().count();
    (inner_start, inner_start + inner.chars().count())
}

/// True when the selection sits between one `marker` on each side and not a
/// doubled pair. Typing the same marker again promotes it to the doubled form.
pub(crate) fn wrapped_by_single(text: &str, start: usize, end: usize, marker: char) -> bool {
    let (start_char, end_char) = clamped_range(text, start, end);
    if start_char == end_char {
        return false;
    }
    let start_byte = char_to_byte(text, start_char);
    let end_byte = char_to_byte(text, end_char);
    let single = marker.to_string();
    let double = format!("{marker}{marker}");
    text[..start_byte].ends_with(&single)
        && !text[..start_byte].ends_with(&double)
        && text[end_byte..].starts_with(&single)
        && !text[end_byte..].starts_with(&double)
}

/// Toggles an inline delimiter around the selected characters.
///
/// A bare selection is wrapped. When it is already wrapped, the delimiter is
/// removed again. Typing `*` twice promotes `*text*` to `**text**`, and a third
/// press returns it to italics instead of stacking another pair. An empty
/// selection returns `None`, so ordinary typing is never intercepted.
pub(crate) fn toggle_inline_delimiters(
    text: &mut String,
    start: usize,
    end: usize,
    delimiter: &str,
) -> Option<(usize, usize)> {
    let (start_char, end_char) = clamped_range(text, start, end);
    if start_char == end_char || delimiter.is_empty() {
        return None;
    }
    let start_byte = char_to_byte(text, start_char);
    let end_byte = char_to_byte(text, end_char);
    let delimiter_chars = delimiter.chars().count();
    let exact_before = text[..start_byte].ends_with(delimiter);
    let exact_after = text[end_byte..].starts_with(delimiter);

    if matches!(delimiter, "*" | "~") {
        let doubled = format!("{delimiter}{delimiter}");
        if text[..start_byte].ends_with(&doubled) && text[end_byte..].starts_with(&doubled) {
            // Shrink a double wrap back to a single one.
            text.replace_range(end_byte..end_byte + 2, delimiter);
            text.replace_range(start_byte - 2..start_byte, delimiter);
            return Some((start_char - 1, end_char - 1));
        }
    }
    if matches!(delimiter, "**" | "~~") {
        let single = &delimiter[..1];
        if text[..start_byte].ends_with(single)
            && text[end_byte..].starts_with(single)
            && !exact_before
            && !exact_after
        {
            // Grow the single wrap from the previous key press.
            text.replace_range(end_byte..end_byte + 1, delimiter);
            text.replace_range(start_byte - 1..start_byte, delimiter);
            return Some((start_char + 1, end_char + 1));
        }
    }
    if exact_before && exact_after {
        text.replace_range(end_byte..end_byte + delimiter.len(), "");
        text.replace_range(start_byte - delimiter.len()..start_byte, "");
        return Some((
            start_char.saturating_sub(delimiter_chars),
            end_char.saturating_sub(delimiter_chars),
        ));
    }

    let range = wrap_markdown(text, start_char, end_char, delimiter, delimiter, "");
    Some(range)
}

/// Prefixes every selected non-blank line that does not already start with
/// `prefix`. When every selected line is already prefixed, the prefix is
/// removed again, matching the Docs toolbar's toggle. Headings replace an
/// existing level instead of stacking (`##` becomes `#`), and an empty line
/// receives just the prefix so list and quote buttons work on a blank
/// document. Returns the char range of the edited block.
pub(crate) fn prefix_markdown_lines(
    text: &mut String,
    start: usize,
    end: usize,
    prefix: &str,
) -> (usize, usize) {
    let (line_start, line_end) = selected_line_bytes(text, start, end);
    let block = text[line_start..line_end].to_owned();
    let prefixed = if block.is_empty() {
        prefix.to_owned()
    } else {
        let lines: Vec<&str> = block.split('\n').collect();
        let has_all = lines
            .iter()
            .filter(|line| !line.trim().is_empty())
            .all(|line| line.starts_with(prefix));
        lines
            .into_iter()
            .map(|line| {
                if line.trim().is_empty() {
                    line.to_owned()
                } else if has_all {
                    line.strip_prefix(prefix).unwrap_or(line).to_owned()
                } else if line.starts_with(prefix) {
                    line.to_owned()
                } else {
                    let line = if prefix.starts_with('#') {
                        strip_heading(line)
                    } else {
                        line
                    };
                    format!("{prefix}{line}")
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    text.replace_range(line_start..line_end, &prefixed);
    let block_start = text[..line_start].chars().count();
    (block_start, block_start + prefixed.chars().count())
}

/// Numbers the selected non-blank lines from one. When every selected line
/// already has a number the numbers are removed again, matching the Docs
/// toolbar's toggle. Returns the char range of the edited block.
pub(crate) fn number_markdown_lines(text: &mut String, start: usize, end: usize) -> (usize, usize) {
    let (line_start, line_end) = selected_line_bytes(text, start, end);
    let block = text[line_start..line_end].to_owned();
    let numbered = if block.is_empty() {
        "1. ".to_owned()
    } else {
        let lines: Vec<&str> = block.split('\n').collect();
        let unnumbered = lines.iter().filter(|line| !line.trim().is_empty());
        let has_all = unnumbered
            .clone()
            .all(|line| numbered_prefix(line).is_some());
        let mut next = Vec::with_capacity(lines.len());
        let mut number = 1;
        for line in lines {
            if line.trim().is_empty() {
                next.push(line.to_owned());
                continue;
            }
            let content = numbered_prefix(line).map(|(_, rest)| rest).unwrap_or(line);
            if has_all {
                next.push(content.to_owned());
            } else {
                next.push(format!("{number}. {content}"));
                number += 1;
            }
        }
        next.join("\n")
    };
    text.replace_range(line_start..line_end, &numbered);
    let block_start = text[..line_start].chars().count();
    (block_start, block_start + numbered.chars().count())
}

/// Parses a `1. item` prefix. Returns the digit count and the content after
/// the space, ignoring leading indentation.
pub(crate) fn numbered_prefix(line: &str) -> Option<(usize, &str)> {
    let text = line.trim_start();
    let digits = text.chars().take_while(|ch| ch.is_ascii_digit()).count();
    if digits == 0 || text.chars().nth(digits) != Some('.') {
        return None;
    }
    let rest = text[digits + 1..].strip_prefix(' ').unwrap_or("");
    Some((digits, rest))
}

fn clamped_range(text: &str, start: usize, end: usize) -> (usize, usize) {
    let char_len = text.chars().count();
    (start.min(end).min(char_len), start.max(end).min(char_len))
}

fn selected_line_bytes(text: &str, start: usize, end: usize) -> (usize, usize) {
    let (start_char, end_char) = clamped_range(text, start, end);
    let start_byte = char_to_byte(text, start_char);
    let end_byte = char_to_byte(text, end_char);
    let line_start = text[..start_byte]
        .rfind('\n')
        .map(|index| index + 1)
        .unwrap_or(0);
    let line_end = text[end_byte..]
        .find('\n')
        .map(|index| end_byte + index)
        .unwrap_or(text.len());
    (line_start, line_end)
}

fn strip_heading(line: &str) -> &str {
    let hashes = line.chars().take_while(|ch| *ch == '#').count();
    if hashes > 0 && line.chars().nth(hashes) == Some(' ') {
        &line[hashes + 1..]
    } else {
        line
    }
}

fn char_to_byte(text: &str, char_index: usize) -> usize {
    text.char_indices()
        .nth(char_index)
        .map(|(byte, _)| byte)
        .unwrap_or(text.len())
}

/// Char ranges of the non-blank blocks in `text`, separated by blank lines.
/// Each range covers only the block's own lines (no surrounding newlines).
pub(crate) fn text_blocks(text: &str) -> Vec<(usize, usize)> {
    let mut blocks = Vec::new();
    let mut start: Option<usize> = None;
    let mut prev_end = 0usize;
    let mut byte_pos = 0usize;
    let mut lines: Vec<(usize, usize, bool)> = Vec::new(); // byte start, byte end (excl newline), blank
    for line in text.split('\n') {
        lines.push((byte_pos, byte_pos + line.len(), line.trim().is_empty()));
        byte_pos += line.len() + 1;
    }
    for (line_start, line_end, blank) in lines {
        if blank {
            if let Some(block_start) = start.take() {
                blocks.push((char_count(text, block_start), char_count(text, prev_end)));
            }
            continue;
        }
        if start.is_none() {
            start = Some(line_start);
        }
        prev_end = line_end;
    }
    if let Some(block_start) = start.take() {
        blocks.push((char_count(text, block_start), char_count(text, prev_end)));
    }
    blocks
}

/// The block containing char `cursor`, or the next block after it (or the
/// last block) when the caret sits on a blank line.
pub(crate) fn block_range_at(text: &str, cursor: usize) -> Option<(usize, usize)> {
    let blocks = text_blocks(text);
    blocks
        .iter()
        .find(|(start, end)| cursor >= *start && cursor <= *end)
        .copied()
        .or_else(|| blocks.iter().find(|(start, _)| cursor < *start).copied())
        .or_else(|| blocks.last().copied())
}

/// Extends a char selection by whole blocks. From a collapsed caret it
/// selects the block at the caret; repeating it grows the selection one
/// block at a time in the given direction (snapping a partial end to its
/// block boundary first). Returns `None` when there is no block to add.
pub(crate) fn extend_block_selection(
    text: &str,
    selection: (usize, usize),
    downwards: bool,
) -> Option<(usize, usize)> {
    let blocks = text_blocks(text);
    if blocks.is_empty() {
        return None;
    }
    let (lo, hi) = if selection.0 <= selection.1 {
        selection
    } else {
        (selection.1, selection.0)
    };
    if lo == hi {
        return block_range_at(text, lo);
    }
    if downwards {
        let next = blocks.iter().find(|(_, end)| *end > hi)?;
        Some((lo, next.1))
    } else {
        let previous = blocks.iter().rev().find(|(start, _)| *start < lo)?;
        Some((previous.0, hi))
    }
}

fn char_count(text: &str, byte_index: usize) -> usize {
    text[..byte_index.min(text.len())].chars().count()
}

fn block_strings(text: &str) -> Vec<String> {
    text_blocks(text)
        .into_iter()
        .map(|(start, end)| text[char_to_byte(text, start)..char_to_byte(text, end)].to_owned())
        .collect()
}

fn rebuild_blocks(text: &str, blocks: &[String]) -> String {
    let mut parts: Vec<&str> = Vec::new();
    let ranges = text_blocks(text);
    if let Some((first, _)) = ranges.first() {
        let leading = &text[..char_to_byte(text, *first)];
        let leading = leading.trim_end_matches('\n');
        if !leading.is_empty() {
            parts.push(leading);
        }
    }
    let joined = blocks.join("\n\n");
    let mut result = String::new();
    if !parts.is_empty() {
        result.push_str(parts[0]);
        result.push_str("\n\n");
    }
    result.push_str(&joined);
    if let Some((_, last)) = ranges.last() {
        let trailing = &text[char_to_byte(text, *last)..];
        let trailing = trailing.trim_start_matches('\n');
        if !trailing.is_empty() {
            result.push_str("\n\n");
            result.push_str(trailing);
        } else if text.ends_with('\n') {
            result.push('\n');
        }
    }
    result
}

/// Moves the block at `from` to index `to` (in the final block order).
pub(crate) fn move_text_block(text: &str, from: usize, to: usize) -> String {
    let mut blocks = block_strings(text);
    if from >= blocks.len() || to >= blocks.len() || from == to {
        return text.to_owned();
    }
    let moved = blocks.remove(from);
    blocks.insert(to.min(blocks.len()), moved);
    rebuild_blocks(text, &blocks)
}

/// The kind a block can be turned into from its handle menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BlockTurn {
    Paragraph,
    Heading(u8),
    Bullet,
    Numbered,
    Checklist,
    Quote,
}

/// Rewrites the first line of the block at `range` with the new kind's
/// prefix, stripping any existing heading/list/quote prefix first.
pub(crate) fn turn_text_block(text: &str, range: (usize, usize), turn: BlockTurn) -> String {
    let start_byte = char_to_byte(text, range.0);
    let end_byte = char_to_byte(text, range.1);
    let block = &text[start_byte..end_byte];
    let mut lines: Vec<&str> = block.split('\n').collect();
    if lines.is_empty() {
        return text.to_owned();
    }
    let first = lines[0];
    let content = strip_block_prefix(first);
    let prefix = match turn {
        BlockTurn::Paragraph => "",
        BlockTurn::Heading(level) => match level {
            1 => "# ",
            2 => "## ",
            _ => "### ",
        },
        BlockTurn::Bullet => "- ",
        BlockTurn::Numbered => "1. ",
        BlockTurn::Checklist => "- [ ] ",
        BlockTurn::Quote => "> ",
    };
    let new_first = format!("{prefix}{content}");
    lines[0] = &new_first;
    let new_block = lines.join("\n");
    let mut result = String::with_capacity(text.len() + new_block.len());
    result.push_str(&text[..start_byte]);
    result.push_str(&new_block);
    result.push_str(&text[end_byte..]);
    result
}

fn strip_block_prefix(line: &str) -> &str {
    let stripped = strip_heading(line);
    if let Some(rest) = stripped.strip_prefix("> ") {
        return rest;
    }
    if let Some(rest) = stripped.strip_prefix("- [ ] ") {
        return rest;
    }
    if let Some(rest) = stripped.strip_prefix("- ") {
        return rest;
    }
    if let Some((_, rest)) = numbered_prefix(stripped) {
        return rest;
    }
    stripped
}

/// Inserts a copy of the block at `range` right after it.
pub(crate) fn duplicate_text_block(text: &str, range: (usize, usize)) -> String {
    let start_byte = char_to_byte(text, range.0);
    let end_byte = char_to_byte(text, range.1);
    let mut result = String::with_capacity(text.len() + (end_byte - start_byte) + 2);
    result.push_str(&text[..end_byte]);
    result.push_str("\n\n");
    result.push_str(&text[start_byte..end_byte]);
    result.push_str(&text[end_byte..]);
    result
}

/// Removes the block at `range`, joining the remaining blocks.
pub(crate) fn delete_text_block(text: &str, range: (usize, usize)) -> String {
    let ranges = text_blocks(text);
    let mut blocks = block_strings(text);
    if let Some(position) = ranges.iter().position(|candidate| *candidate == range) {
        blocks.remove(position);
    }
    rebuild_blocks(text, &blocks)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_blocks_split_on_blank_lines() {
        let text =
            "Intro paragraph\nstill intro\n\n- [ ] Task one\n- [ ] Task two\n\n\n> Quote line\n";
        let blocks = text_blocks(text);
        assert_eq!(blocks.len(), 3);
        let first = &text[char_to_byte(text, blocks[0].0)..char_to_byte(text, blocks[0].1)];
        assert_eq!(first, "Intro paragraph\nstill intro");
        let last = &text[char_to_byte(text, blocks[2].0)..char_to_byte(text, blocks[2].1)];
        assert_eq!(last, "> Quote line");
    }

    #[test]
    fn moving_a_block_reorders_paragraphs() {
        let text = "First\n\nSecond\n\nThird";
        assert_eq!(move_text_block(text, 0, 2), "Second\n\nThird\n\nFirst");
        assert_eq!(move_text_block(text, 2, 0), "Third\n\nFirst\n\nSecond");
        assert_eq!(move_text_block(text, 1, 1), text);
    }

    #[test]
    fn turning_duplicating_and_deleting_blocks() {
        let text = "Plain paragraph\n\n- [ ] A task";
        let blocks = text_blocks(text);
        let headed = turn_text_block(text, blocks[0], BlockTurn::Heading(1));
        assert!(headed.starts_with("# Plain paragraph"), "{headed}");
        let quoted = turn_text_block(text, blocks[1], BlockTurn::Quote);
        assert!(quoted.contains("> A task"), "{quoted}");
        let plain = turn_text_block(text, blocks[1], BlockTurn::Paragraph);
        assert!(plain.contains("\n\nA task"), "{plain}");
        let duplicated = duplicate_text_block(text, blocks[0]);
        assert_eq!(
            duplicated,
            "Plain paragraph\n\nPlain paragraph\n\n- [ ] A task"
        );
        let deleted = delete_text_block(text, blocks[0]);
        assert_eq!(deleted, "- [ ] A task");
    }

    #[test]
    fn block_selection_grows_one_block_at_a_time() {
        let text = "First para\n\nSecond para\n\nThird para";
        // Collapsed caret selects its block, in either direction.
        assert_eq!(extend_block_selection(text, (3, 3), true), Some((0, 10)));
        assert_eq!(
            extend_block_selection(text, (15, 15), false),
            Some((12, 23))
        );
        // Repeating grows by whole blocks; ends are exclusive of blanks.
        assert_eq!(extend_block_selection(text, (0, 10), true), Some((0, 23)));
        assert_eq!(extend_block_selection(text, (0, 23), true), Some((0, 35)));
        assert_eq!(extend_block_selection(text, (0, 35), true), None);
        // Upwards mirrors it, and a partial end snaps to its block first.
        assert_eq!(extend_block_selection(text, (12, 35), false), Some((0, 35)));
        assert_eq!(extend_block_selection(text, (0, 35), false), None);
        assert_eq!(extend_block_selection(text, (0, 15), true), Some((0, 23)));
        // Reversed ranges are normalized before growing.
        assert_eq!(extend_block_selection(text, (23, 12), false), Some((0, 23)));
    }

    #[test]
    fn wrap_selected_text_and_report_the_inner_range() {
        let mut text = "hello world".to_owned();
        let range = wrap_markdown(&mut text, 6, 11, "**", "**", "bold text");
        assert_eq!(text, "hello **world**");
        assert_eq!(range, (8, 13));
    }

    #[test]
    fn wrap_inserts_a_placeholder_for_an_empty_selection() {
        let mut text = "hello ".to_owned();
        let range = wrap_markdown(&mut text, 6, 6, "`", "`", "code");
        assert_eq!(text, "hello `code`");
        assert_eq!(range, (7, 11));
    }

    #[test]
    fn wrap_counts_multibyte_text_by_characters() {
        let mut text = "héllo wörld".to_owned();
        let range = wrap_markdown(&mut text, 6, 11, "_", "_", "italic text");
        assert_eq!(text, "héllo _wörld_");
        assert_eq!(range, (7, 12));
    }

    #[test]
    fn wrap_clamps_an_out_of_bounds_selection() {
        let mut text = "🙂".to_owned();
        let range = wrap_markdown(&mut text, 99, 100, "**", "**", "bold text");
        assert_eq!(text, "🙂**bold text**");
        assert_eq!(range, (3, 12));
    }

    #[test]
    fn prefix_selected_lines_and_skip_blank_ones() {
        let mut text = "one\n\nthree".to_owned();
        let range = prefix_markdown_lines(&mut text, 0, 5, "- ");
        assert_eq!(text, "- one\n\n- three");
        assert_eq!(range, (0, 14));
    }

    #[test]
    fn prefix_toggles_marked_lines_back_off() {
        let mut text = "- one\n- two".to_owned();
        let range = prefix_markdown_lines(&mut text, 0, 11, "- ");
        assert_eq!(text, "one\ntwo");
        assert_eq!(range, (0, 7));
    }

    #[test]
    fn prefix_does_not_double_a_mixed_selection() {
        let mut text = "- one\ntwo".to_owned();
        prefix_markdown_lines(&mut text, 0, 9, "- ");
        assert_eq!(text, "- one\n- two");
    }

    #[test]
    fn prefix_replaces_a_heading_level() {
        let mut text = "## Heading".to_owned();
        prefix_markdown_lines(&mut text, 0, 0, "# ");
        assert_eq!(text, "# Heading");
    }

    #[test]
    fn prefix_inserts_on_an_empty_line() {
        let mut text = String::new();
        let range = prefix_markdown_lines(&mut text, 0, 0, "> ");
        assert_eq!(text, "> ");
        assert_eq!(range, (0, 2));
    }

    #[test]
    fn prefix_keeps_multibyte_offsets_intact() {
        let mut text = "café\nnaïve".to_owned();
        let range = prefix_markdown_lines(&mut text, 5, 5, "- ");
        assert_eq!(text, "café\n- naïve");
        assert_eq!(range, (5, 12));
    }

    #[test]
    fn numbered_lines_are_consecutive_and_blank_lines_stay_blank() {
        let mut text = "alpha\n\nbeta".to_owned();
        let range = number_markdown_lines(&mut text, 0, 11);
        assert_eq!(text, "1. alpha\n\n2. beta");
        assert_eq!(range, (0, 17));
    }

    #[test]
    fn numbered_lines_toggle_back_to_plain_text() {
        let mut text = "1. alpha\n2. beta".to_owned();
        number_markdown_lines(&mut text, 0, 0);
        assert_eq!(text, "alpha\n2. beta");
    }

    #[test]
    fn numbered_lines_all_toggle_when_every_line_is_numbered() {
        let mut text = "1. alpha\n2. beta".to_owned();
        number_markdown_lines(&mut text, 0, 9);
        assert_eq!(text, "alpha\nbeta");
    }

    #[test]
    fn inline_delimiter_wraps_and_toggles_the_selection() {
        let mut text = "hello world".to_owned();
        let selection =
            toggle_inline_delimiters(&mut text, 6, 11, "*").expect("wrap starts an italic run");
        assert_eq!(text, "hello *world*");
        assert_eq!(selection, (7, 12));

        let selection =
            toggle_inline_delimiters(&mut text, 7, 12, "*").expect("second press removes italics");
        assert_eq!(text, "hello world");
        assert_eq!(selection, (6, 11));
    }

    #[test]
    fn a_second_asterisk_promotes_italics_to_bold() {
        let mut text = "hello *world*".to_owned();
        let selection = toggle_inline_delimiters(&mut text, 7, 12, "**").expect("upgrade to bold");
        assert_eq!(text, "hello **world**");
        assert_eq!(selection, (8, 13));

        let selection =
            toggle_inline_delimiters(&mut text, 8, 13, "*").expect("downgrade to italics");
        assert_eq!(text, "hello *world*");
        assert_eq!(selection, (7, 12));

        let selection = toggle_inline_delimiters(&mut text, 7, 12, "**").expect("bold again");
        assert_eq!(text, "hello **world**");
        assert_eq!(selection, (8, 13));
    }

    #[test]
    fn inline_delimiter_toggles_code_and_strike() {
        let mut text = "run now".to_owned();
        let selection = toggle_inline_delimiters(&mut text, 4, 7, "`").expect("wrap code");
        assert_eq!(text, "run `now`");
        assert_eq!(selection, (5, 8));
        toggle_inline_delimiters(&mut text, 5, 8, "`").expect("unwrap code");
        assert_eq!(text, "run now");

        let selection = toggle_inline_delimiters(&mut text, 0, 3, "~~").expect("wrap strike");
        assert_eq!(text, "~~run~~ now");
        assert_eq!(selection, (2, 5));
    }

    #[test]
    fn inline_delimiter_keeps_multibyte_offsets_intact() {
        let mut text = "café".to_owned();
        let selection = toggle_inline_delimiters(&mut text, 3, 4, "*").expect("wrap");
        assert_eq!(text, "caf*é*");
        assert_eq!(selection, (4, 5));
        let selection = toggle_inline_delimiters(&mut text, 4, 5, "*").expect("unwrap");
        assert_eq!(text, "café");
        assert_eq!(selection, (3, 4));
    }

    #[test]
    fn inline_delimiter_leaves_an_empty_selection_alone() {
        let mut text = "plain".to_owned();
        assert_eq!(toggle_inline_delimiters(&mut text, 2, 2, "*"), None);
        assert_eq!(text, "plain");
    }

    #[test]
    fn single_wrap_detection_ignores_doubled_markers() {
        assert!(wrapped_by_single("a *b* c", 3, 4, '*'));
        assert!(!wrapped_by_single("a **b** c", 4, 5, '*'));
        assert!(!wrapped_by_single("ab", 0, 2, '*'));
        assert!(wrapped_by_single("héllo *wörld*", 7, 12, '*'));
    }
}
