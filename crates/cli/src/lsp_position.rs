//! Convert LSP UTF-16 positions to UTF-8 byte offsets without rounding.
#[derive(Debug, PartialEq, Eq)]
pub struct Position {
    pub line: usize,
    pub character: usize,
}

pub struct Lines<'a> {
    source: &'a str,
    starts: Vec<usize>,
}

impl<'a> Lines<'a> {
    pub fn new(source: &'a str) -> Self {
        let mut starts = vec![0];
        let bytes = source.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'\r' {
                i += 1;
                if bytes.get(i) == Some(&b'\n') { i += 1; }
                starts.push(i);
            } else {
                if bytes[i] == b'\n' { starts.push(i + 1); }
                i += 1;
            }
        }
        Self { source, starts }
    }

    fn bounds(&self, line: usize) -> Option<(usize, usize)> {
        let start = *self.starts.get(line)?;
        let mut end = self.starts.get(line + 1).copied().unwrap_or(self.source.len());
        let bytes = self.source.as_bytes();
        if end > start && bytes[end - 1] == b'\n' { end -= 1; }
        if end > start && bytes[end - 1] == b'\r' { end -= 1; }
        Some((start, end))
    }

    #[cfg(test)]
    pub fn offset(&self, position: &Position) -> Option<usize> {
        let (start, end) = self.bounds(position.line)?;
        let mut units = 0;
        for (offset, ch) in self.source[start..end].char_indices() {
            if units == position.character { return Some(start + offset); }
            units += ch.len_utf16();
            if units > position.character { return None; }
        }
        (units == position.character).then_some(end)
    }

    pub fn position(&self, offset: usize) -> Option<Position> {
        if offset > self.source.len() || !self.source.is_char_boundary(offset) { return None; }
        let line = self.starts.partition_point(|start| *start <= offset) - 1;
        let (start, end) = self.bounds(line)?;
        if offset > end { return None; }
        Some(Position { line, character: self.source[start..offset].encode_utf16().count() })
    }
}

#[test]
fn unicode_and_line_endings_roundtrip() {
    let source = "a😀é\r\nب\rZ\n";
    let lines = Lines::new(source);
    for (offset, line, character) in [(0,0,0),(1,0,1),(5,0,3),(7,0,4),
        (9,1,0),(11,1,1),(12,2,0),(13,2,1),(14,3,0)] {
        let p = Position { line, character };
        assert_eq!(lines.offset(&p), Some(offset));
        assert_eq!(lines.position(offset), Some(p));
    }
    assert_eq!(lines.offset(&Position { line: 0, character: 2 }), None);
    assert_eq!(lines.offset(&Position { line: 0, character: 5 }), None);
    assert_eq!(lines.position(8), None);
    assert_eq!(lines.position(2), None);
    assert_eq!(lines.position(15), None);
    assert_eq!(lines.offset(&Position { line: 4, character: 0 }), None);
}

#[test]
fn empty_and_trailing_lines() {
    for source in ["", "\n", "\r", "\r\n", "x\n\n"] {
        let lines = Lines::new(source);
        let p = lines.position(source.len()).unwrap();
        assert_eq!(p.character, 0);
        assert_eq!(lines.offset(&p), Some(source.len()));
    }
}
