//! A text while the user types it.

use std::fmt;

use crate::wrap::{cut, cut_start, width_of};

/// The one length a secret is masked at, so the mask tells nothing of how much was typed.
pub const SECRET_MASK: &str = "\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}";
pub const EDITING_CARET: &str = "_";
const CARET_WITHIN: &str = "\u{2502}";
const FIRST_ROOM: usize = 64;

/// Overwrites all the memory `text` has, what was taken out of it before too, so that nothing of a secret stays where
/// it is used no more.
pub fn wipe(text: &mut String) {
    // SAFETY: nothing is left of the text, which is a text too.
    wipe_bytes(unsafe { text.as_mut_vec() });
}

/// Overwrites `bytes` in a way no compiler leaves out.
pub fn overwrite(bytes: &mut [u8]) {
    for byte in bytes {
        // SAFETY: a byte that is borrowed to be written.
        unsafe { std::ptr::write_volatile(byte, 0) };
    }
}

pub fn wipe_bytes(bytes: &mut Vec<u8>) {
    bytes.clear();
    for place in 0..bytes.capacity() {
        // SAFETY: only the memory the bytes have is written.
        unsafe { std::ptr::write_volatile(bytes.as_mut_ptr().add(place), 0) };
    }
}

/// Makes room for `more` bytes by hand, since a text that grows by itself leaves what it held behind.
pub fn make_room(text: &mut String, more: usize) {
    // SAFETY: the bytes stay the same.
    make_room_for_bytes(unsafe { text.as_mut_vec() }, more);
}

pub fn make_room_for_bytes(bytes: &mut Vec<u8>, more: usize) {
    let needed = bytes.len() + more;
    if needed > bytes.capacity() {
        let mut grown = Vec::with_capacity((needed * 2).max(FIRST_ROOM));
        grown.extend_from_slice(bytes);
        wipe_bytes(bytes);
        *bytes = grown;
    }
}

/// A text being typed, with its caret. Its Debug output never shows the text, since it may be a secret, and it is
/// wiped when it goes.
#[derive(Clone, PartialEq, Eq)]
pub struct Editing {
    /// What the text is for.
    pub key: String,
    pub buffer: String,
    /// Why the text was not taken, until it changes.
    pub problem: Option<String>,
    /// How many characters stand behind the caret.
    behind: usize,
}

impl Editing {
    pub fn new(key: String, buffer: String) -> Editing {
        Editing {
            key,
            buffer,
            problem: None,
            behind: 0,
        }
    }

    fn caret(&self) -> usize {
        self.buffer
            .char_indices()
            .rev()
            .take(self.behind)
            .last()
            .map_or(self.buffer.len(), |(place, _)| place)
    }

    /// The text before the caret and the one behind it.
    pub fn around_the_caret(&self) -> (&str, &str) {
        self.buffer.split_at(self.caret())
    }

    pub fn insert(&mut self, text: &str) {
        make_room(&mut self.buffer, text.len());
        self.buffer.insert_str(self.caret(), text);
        self.problem = None;
    }

    pub fn delete_before(&mut self) {
        let caret = self.caret();
        if let Some(before) = self.buffer[..caret].chars().next_back() {
            self.buffer.remove(caret - before.len_utf8());
        }
        self.problem = None;
    }

    pub fn delete_behind(&mut self) {
        if self.behind > 0 {
            self.buffer.remove(self.caret());
            self.behind -= 1;
        }
        self.problem = None;
    }

    pub fn move_left(&mut self) {
        self.behind = (self.behind + 1).min(self.buffer.chars().count());
    }

    pub fn move_right(&mut self) {
        self.behind = self.behind.saturating_sub(1);
    }

    pub fn move_to_start(&mut self) {
        self.behind = self.buffer.chars().count();
    }

    pub fn move_to_end(&mut self) {
        self.behind = 0;
    }

    /// What is typed with the caret in its place, as much of it on both sides as `width` holds.
    pub fn shown(&self, width: usize) -> String {
        let (before, behind) = self.around_the_caret();
        let room = width.saturating_sub(1);
        if behind.is_empty() {
            return cut_start(before, room) + EDITING_CARET;
        }
        let behind = cut(behind, room.saturating_sub(width_of(before)).max(room / 2));
        let before = cut_start(before, room.saturating_sub(width_of(&behind)));
        before + CARET_WITHIN + &behind
    }
}

impl Drop for Editing {
    fn drop(&mut self) {
        wipe(&mut self.buffer);
    }
}

impl fmt::Debug for Editing {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Editing")
            .field("key", &self.key)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::{Editing, wipe};

    #[test]
    fn a_text_is_changed_where_the_caret_stands() {
        let mut editing = Editing::new("address".to_owned(), "htps://\u{e4}.test".to_owned());
        editing.move_to_start();
        editing.delete_before();
        editing.move_right();
        editing.move_right();
        editing.insert("t");
        assert_eq!(editing.around_the_caret(), ("htt", "ps://\u{e4}.test"));
        editing.move_to_end();
        for _ in 0..5 {
            editing.move_left();
        }
        editing.delete_before();
        assert_eq!(editing.buffer, "https://.test");
        editing.delete_behind();
        editing.move_to_end();
        editing.delete_behind();
        assert_eq!(editing.buffer, "https://test");
    }

    /// The first memory of a wiped text, which is empty: only its bytes lend a pointer that reaches further than the text.
    fn first_memory_of(wiped: String) -> [u8; 8] {
        let bytes = wiped.into_bytes();
        assert!(bytes.capacity() >= 8);
        // SAFETY: that much memory is there, and wiping wrote all of it.
        unsafe { bytes.as_ptr().cast::<[u8; 8]>().read() }
    }

    #[test]
    fn a_text_is_wiped_when_it_goes_and_never_shown_to_whoever_looks_into_the_program() {
        let mut editing = Editing::new("key".to_owned(), String::new());
        editing.insert("a secret");
        assert!(!format!("{editing:?}").contains("a secret"));
        let mut text = "a secret".to_owned();
        let place = text.as_ptr();
        wipe(&mut text);
        assert_eq!(text.as_ptr(), place, "the memory it had");
        assert_eq!(first_memory_of(text), [0; 8]);
        let mut shortened = "a secret".to_owned();
        while shortened.pop().is_some() {}
        wipe(&mut shortened);
        assert_eq!(first_memory_of(shortened), [0; 8], "what was taken out too");
    }
}
