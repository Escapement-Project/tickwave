//! Text read in order, a token or a line at a time. It holds a chunk of the text, or its longest
//! token or line where that is longer.

use std::io::{self, Read};

/// Bytes read at a time.
const CHUNK: usize = 1 << 18;

pub(crate) struct Text<R> {
    reader: R,
    /// `at..len` is read and not yet taken.
    buf: Vec<u8>,
    at: usize,
    len: usize,
    line: u64,
}

/// What `token` gives.
pub(crate) enum Token<'a> {
    Whole(&'a [u8]),
    /// The text ends straight after it, so it may be cut short.
    Last,
    End,
}

pub(crate) fn blank(b: u8) -> bool {
    matches!(b, b' ' | b'\n' | b'\r' | b'\t')
}

impl<R: Read> Text<R> {
    pub(crate) fn new(reader: R) -> Self {
        Self::with_chunk(reader, CHUNK)
    }

    fn with_chunk(reader: R, chunk: usize) -> Self {
        Self {
            reader,
            buf: vec![0; chunk],
            at: 0,
            len: 0,
            line: 1,
        }
    }

    /// The line, from 1, that the last token taken lies on, or that the next line taken is.
    pub(crate) fn line(&self) -> u64 {
        self.line
    }

    /// Reads more after what is held, which moves to the buffer's start; false at the text's end.
    fn fill(&mut self) -> io::Result<bool> {
        self.buf.copy_within(self.at..self.len, 0);
        self.len -= self.at;
        self.at = 0;
        if self.len == self.buf.len() {
            self.buf.resize(self.len * 2, 0);
        }
        loop {
            match self.reader.read(&mut self.buf[self.len..]) {
                Ok(n) => {
                    self.len += n;
                    return Ok(n > 0);
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
    }

    /// What is read and not yet taken. It may end inside a token.
    pub(crate) fn held(&self) -> &[u8] {
        &self.buf[self.at..self.len]
    }

    /// Takes the first `n` bytes of `held`.
    pub(crate) fn skip(&mut self, n: usize) {
        let taken = &self.buf[self.at..self.at + n];
        self.line += taken.iter().filter(|&&b| b == b'\n').count() as u64;
        self.at += n;
    }

    /// The next run of bytes with no blank in it.
    pub(crate) fn token(&mut self) -> io::Result<Token<'_>> {
        loop {
            while self.at < self.len {
                let b = self.buf[self.at];
                if !blank(b) {
                    break;
                }
                self.line += u64::from(b == b'\n');
                self.at += 1;
            }
            if self.at < self.len {
                break;
            }
            if !self.fill()? {
                return Ok(Token::End);
            }
        }
        let mut looked = 0;
        loop {
            let held = &self.buf[self.at + looked..self.len];
            if let Some(n) = held.iter().position(|&b| blank(b)) {
                let from = self.at;
                self.at += looked + n;
                return Ok(Token::Whole(&self.buf[from..self.at]));
            }
            looked += held.len();
            if !self.fill()? {
                self.at = self.len;
                return Ok(Token::Last);
            }
        }
    }

    /// The next line, without its end, and whether it had one; None at the text's end.
    pub(crate) fn line_of_text(&mut self) -> io::Result<Option<(&[u8], bool)>> {
        let mut looked = 0;
        loop {
            let held = &self.buf[self.at + looked..self.len];
            if let Some(n) = memchr::memchr(b'\n', held) {
                let from = self.at;
                self.at += looked + n + 1;
                self.line += 1;
                let line = &self.buf[from..self.at - 1];
                return Ok(Some((line.strip_suffix(b"\r").unwrap_or(line), true)));
            }
            looked += held.len();
            if !self.fill()? {
                let from = self.at;
                self.at = self.len;
                self.line += 1;
                return Ok((from < self.len).then_some((&self.buf[from..self.len], false)));
            }
        }
    }

    /// Everything up to `end` where a blank or the text's end follows it. Takes both; None where the
    /// text ends first.
    pub(crate) fn until(&mut self, end: &[u8]) -> io::Result<Option<Vec<u8>>> {
        let n = end.len();
        let mut looked = 0;
        loop {
            let held = &self.buf[self.at + looked..self.len];
            let found = (held.windows(n + 1)).position(|w| w.starts_with(end) && blank(w[n]));
            looked += found.unwrap_or(held.len().saturating_sub(n));
            if found.is_none() && self.fill()? {
                continue;
            }
            let held = &self.buf[self.at..self.len];
            if found.is_none() && !held.ends_with(end) {
                return Ok(None);
            }
            let taken = held[..looked].to_vec();
            self.at += looked + n;
            self.line += taken.iter().filter(|&&b| b == b'\n').count() as u64;
            return Ok(Some(taken));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tokens, and text up to an end, come the same whatever chunk they are read by.
    #[test]
    fn tokens_cross_chunks_as_they_lie() {
        let text = b"  one two\n\n three$end\r\nfour a comment\nof two $ending lines $end five\nsix \n\n a$end";
        for chunk in 1..text.len() + 2 {
            let mut t = Text::with_chunk(&text[..], chunk);
            let mut got = Vec::new();
            for _ in 0..4 {
                match t.token().unwrap() {
                    Token::Whole(b) => got.push(String::from_utf8(b.to_vec()).unwrap()),
                    _ => panic!("chunk {chunk}: the text ends"),
                }
                got.push(t.line().to_string());
            }
            assert_eq!(
                got,
                ["one", "1", "two", "1", "three$end", "3", "four", "4"],
                "chunk {chunk}"
            );
            let comment = t.until(b"$end").unwrap().unwrap();
            assert_eq!(
                comment, b" a comment\nof two $ending lines ",
                "chunk {chunk}"
            );
            assert!(matches!(t.token().unwrap(), Token::Whole(b"five")));
            assert_eq!(t.line(), 5, "chunk {chunk}");
            assert!(matches!(t.token().unwrap(), Token::Whole(b"six")));
            assert_eq!(
                t.until(b"$end").unwrap().unwrap(),
                b" \n\n a",
                "chunk {chunk}"
            );
            assert!(matches!(t.token().unwrap(), Token::End));
            assert!(t.until(b"$end").unwrap().is_none());
        }
    }

    #[test]
    fn lines_cross_chunks_as_they_lie() {
        let text = b"one,two\r\n\nthree\nfour";
        for chunk in 1..text.len() + 2 {
            let mut t = Text::with_chunk(&text[..], chunk);
            for line in [&b"one,two"[..], b"", b"three"] {
                assert_eq!(t.line_of_text().unwrap(), Some((line, true)), "{chunk}");
            }
            assert_eq!(t.line(), 4);
            assert_eq!(t.line_of_text().unwrap(), Some((&b"four"[..], false)));
            assert_eq!(t.line_of_text().unwrap(), None);
        }
    }

    #[test]
    fn a_token_the_text_ends_after_is_the_last() {
        let mut t = Text::with_chunk(&b"#12 #3"[..], 2);
        assert!(matches!(t.token().unwrap(), Token::Whole(b"#12")));
        assert!(matches!(t.token().unwrap(), Token::Last));
        assert!(matches!(t.token().unwrap(), Token::End));
    }
}
