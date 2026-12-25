//! Text fitted into a terminal's columns, measured as the terminal draws it.

use ratatui::text::Span;

/// What stands where a text was cut.
const CUT: char = '\u{2026}';

pub fn width_of(text: &str) -> usize {
    Span::raw(text).width()
}

fn width_of_character(character: char) -> usize {
    width_of(character.encode_utf8(&mut [0; 4]))
}

/// The longest start of `text` that fits `width`, in bytes, at least one character so that a loop over it ends.
fn fitting(text: &str, width: usize) -> usize {
    let mut taken = 0;
    for (at, character) in text.char_indices() {
        taken += width_of_character(character);
        if taken > width && at > 0 {
            return at;
        }
    }
    text.len()
}

/// `text` in `width` columns, a text that does not fit ending in a mark that says so.
pub fn cut(text: &str, width: usize) -> String {
    if width_of(text) <= width {
        return text.to_owned();
    }
    match width {
        0 => String::new(),
        1 => CUT.to_string(),
        _ => format!("{}{CUT}", &text[..fitting(text, width - 1)]),
    }
}

/// The end of `text` in `width` columns, for a text being typed, whose newest characters matter.
pub fn cut_start(text: &str, width: usize) -> String {
    if width_of(text) <= width {
        return text.to_owned();
    }
    let mut kept = String::new();
    let mut taken = 1;
    for character in text.chars().rev() {
        taken += width_of_character(character);
        if taken > width {
            break;
        }
        kept.insert(0, character);
    }
    format!("{CUT}{kept}")
}

/// `text` cut to one column less than `width` and filled up to it, so the next column never touches it.
pub fn column(text: &str, width: usize) -> String {
    let shortened = cut(text, width.saturating_sub(1));
    let gap = width.saturating_sub(width_of(&shortened));
    shortened + &" ".repeat(gap)
}

/// `text` in lines of `width` columns, broken between words, and inside one only when it is longer than a line, as an
/// address is; its own line breaks kept, and one empty line for an empty text.
pub fn wrapped(text: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut lines = Vec::new();
    for line in text.lines() {
        let mut current = String::new();
        for word in line.split_whitespace() {
            if !current.is_empty() && width_of(&current) + 1 + width_of(word) <= width {
                current.push(' ');
                current.push_str(word);
                continue;
            }
            if !current.is_empty() {
                lines.push(std::mem::take(&mut current));
            }
            let mut rest = word;
            while width_of(rest) > width {
                let (start, end) = rest.split_at(fitting(rest, width));
                if end.is_empty() {
                    break;
                }
                lines.push(start.to_owned());
                rest = end;
            }
            current.push_str(rest);
        }
        lines.push(current);
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::{column, cut, cut_start, wrapped};

    #[test]
    fn a_text_that_does_not_fit_says_it_was_cut() {
        assert_eq!(cut("providers", 9), "providers");
        assert_eq!(cut("providers", 5), "prov\u{2026}");
        assert_eq!(cut_start("providers", 5), "\u{2026}ders");
        assert_eq!(cut("providers", 0), "");
        assert_eq!(column("abc", 6), "abc   ");
        assert_eq!(column("abcdef", 5), "abc\u{2026} ");
        assert_eq!(
            cut("\u{65e5}\u{672c}\u{8a9e}", 5),
            "\u{65e5}\u{672c}\u{2026}"
        );
    }

    #[test]
    fn a_text_is_broken_between_words_and_an_address_wherever_the_line_ends() {
        assert_eq!(wrapped("one two three", 7), ["one two", "three"]);
        assert_eq!(wrapped("a\nb", 7), ["a", "b"]);
        assert_eq!(wrapped("", 7), [""]);
        let address = "https://one.example/a?b=c";
        let lines = wrapped(address, 10);
        assert_eq!(lines.concat(), address);
        assert!(lines.iter().all(|line| line.len() <= 10), "{lines:?}");
        assert_eq!(wrapped("\u{65e5}\u{672c}", 1).concat(), "\u{65e5}\u{672c}");
    }
}
