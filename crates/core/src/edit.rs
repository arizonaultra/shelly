//! A single-line text field without the drawing. Positions count characters, not bytes.

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TextBox {
    pub text: String,
    pub caret: usize,
    /// The other end of the selection.
    pub anchor: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Move {
    Left,
    Right,
    WordLeft,
    WordRight,
    Start,
    End,
}

/// Between two words, and between two folders of a path.
fn gap(c: char) -> bool {
    c.is_whitespace() || matches!(c, '\\' | '/')
}

impl TextBox {
    pub fn new(text: &str) -> Self {
        let n = text.chars().count();
        Self { text: text.into(), caret: n, anchor: n }
    }
    pub fn len(&self) -> usize {
        self.text.chars().count()
    }
    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }
    pub fn set(&mut self, text: &str) {
        *self = Self::new(text);
    }
    pub fn selection(&self) -> (usize, usize) {
        (self.caret.min(self.anchor), self.caret.max(self.anchor))
    }
    pub fn selected(&self) -> String {
        let (a, b) = self.selection();
        self.text.chars().skip(a).take(b - a).collect()
    }
    /// The text before a position, for measuring.
    pub fn before(&self, at: usize) -> String {
        self.text.chars().take(at).collect()
    }
    fn replace(&mut self, a: usize, b: usize, with: &str) {
        let tail: String = self.text.chars().skip(b).collect();
        self.text = self.before(a) + with + &tail;
        self.caret = a + with.chars().count();
        self.anchor = self.caret;
    }
    pub fn insert(&mut self, s: &str) {
        // One line only: pasted line breaks become spaces.
        let clean: String = s.trim_end_matches(['\r', '\n']).replace("\r\n", " ").chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
        let (a, b) = self.selection();
        // Nothing that is typed here is longer; a whole log pasted by mistake is.
        const MOST: usize = 2000;
        let clean: String = clean.chars().take(MOST.saturating_sub(self.len() - (b - a))).collect();
        self.replace(a, b, &clean);
    }
    /// The same for a field of many lines, where line breaks stay.
    pub fn insert_lines(&mut self, s: &str) {
        let clean = s.replace("\r\n", "\n").replace('\r', "\n");
        let clean: String = clean.chars().map(|c| if c.is_control() && c != '\n' { ' ' } else { c }).collect();
        let (a, b) = self.selection();
        const MOST: usize = 20000;
        let clean: String = clean.chars().take(MOST.saturating_sub(self.len() - (b - a))).collect();
        self.replace(a, b, &clean);
    }
    fn to(&self, m: Move) -> usize {
        let c: Vec<char> = self.text.chars().collect();
        let mut i = self.caret;
        match m {
            Move::Left => i.saturating_sub(1),
            Move::Right => (i + 1).min(c.len()),
            Move::Start => 0,
            Move::End => c.len(),
            Move::WordLeft => {
                while i > 0 && gap(c[i - 1]) {
                    i -= 1;
                }
                while i > 0 && !gap(c[i - 1]) {
                    i -= 1;
                }
                i
            }
            Move::WordRight => {
                while i < c.len() && !gap(c[i]) {
                    i += 1;
                }
                while i < c.len() && gap(c[i]) {
                    i += 1;
                }
                i
            }
        }
    }
    pub fn go(&mut self, m: Move, select: bool) {
        let (a, b) = self.selection();
        self.caret = match m {
            // Arrow keys drop a selection at its edge.
            Move::Left if !select && a != b => a,
            Move::Right if !select && a != b => b,
            _ => self.to(m),
        };
        if !select {
            self.anchor = self.caret;
        }
    }
    pub fn place(&mut self, at: usize, select: bool) {
        self.caret = at.min(self.len());
        if !select {
            self.anchor = self.caret;
        }
    }
    /// Select the word at the caret; in a path, the one folder or file.
    pub fn pick(&mut self) {
        let c: Vec<char> = self.text.chars().collect();
        let path = c.contains(&'\\');
        let end = |x: char| if path { x == '\\' } else { x.is_whitespace() };
        let (mut a, mut b) = (self.caret.min(c.len()), self.caret.min(c.len()));
        while a > 0 && !end(c[a - 1]) {
            a -= 1;
        }
        while b < c.len() && !end(c[b]) {
            b += 1;
        }
        (self.anchor, self.caret) = (a, b);
    }
    pub fn select_all(&mut self) {
        (self.anchor, self.caret) = (0, self.len());
    }
    /// Delete the selection, or what `m` jumps over.
    pub fn delete(&mut self, m: Move) {
        let (a, b) = self.selection();
        if a != b {
            return self.replace(a, b, "");
        }
        let t = self.to(m);
        self.replace(t.min(self.caret), t.max(self.caret), "");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn typing_and_deleting_polish() {
        let mut t = TextBox::default();
        for s in ["ż", "ó", "ł", "w", "\n"] {
            t.insert(s);
        }
        assert_eq!((t.text.as_str(), t.caret), ("żółw", 4));
        t.delete(Move::Left);
        t.go(Move::Start, false);
        t.delete(Move::Right);
        assert_eq!((t.text.as_str(), t.caret), ("ół", 0));
    }
    #[test]
    fn a_note_keeps_its_lines() {
        let mut t = TextBox::new("one");
        t.insert_lines("\r\ntwo\n\tthree\r");
        assert_eq!((t.text.as_str(), t.caret), ("one\ntwo\n three\n", 15));
        t.select_all();
        t.insert("a\nb");
        assert_eq!(t.text, "a b");
    }
    #[test]
    fn one_part_of_a_path() {
        let mut t = TextBox::new(r"F:\WORK\AB-CD-000 X\PROJECT");
        // Clicked at both of its ends and within.
        for at in [8, 12, 19] {
            t.place(at, false);
            t.pick();
            assert_eq!(t.selected(), "AB-CD-000 X");
        }
        t.go(Move::End, false);
        t.delete(Move::WordLeft);
        assert_eq!(t.text, r"F:\WORK\AB-CD-000 X\");
        let mut t = TextBox::new("one two three");
        t.place(5, false);
        t.pick();
        assert_eq!(t.selected(), "two");
    }
    #[test]
    fn selections() {
        let mut t = TextBox::new("one two three");
        t.go(Move::WordLeft, true);
        assert_eq!(t.selected(), "three");
        t.insert("3");
        assert_eq!(t.text, "one two 3");
        t.select_all();
        t.go(Move::Left, false);
        assert_eq!((t.caret, t.selected().as_str()), (0, ""));
        t.go(Move::WordRight, false);
        assert_eq!(t.caret, 4);
        t.delete(Move::WordRight);
        assert_eq!(t.text, "one 3");
        t.insert("a\r\nb");
        assert_eq!(t.text, "one a b3");
    }
}
