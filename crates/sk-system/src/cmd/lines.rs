//! Lines of the output of a running process.

use super::decode::{decode, OutputEncoding};
use super::OnLine;

/// Longer lines are given in pieces: nothing else limits a program that never ends its line.
const MAX_LINE: usize = 64 * 1024;

/// Splits raw output into decoded lines. Empty lines are left out; the last one may have no end.
pub(super) struct Splitter<'a> {
    encoding: OutputEncoding,
    on_line: OnLine<'a>,
    pending: Vec<u8>,
}

impl<'a> Splitter<'a> {
    pub fn new(encoding: OutputEncoding, on_line: OnLine<'a>) -> Self {
        Self {
            encoding,
            on_line,
            pending: Vec::new(),
        }
    }

    pub fn push(&mut self, chunk: &[u8]) {
        for piece in chunk.split_inclusive(|b| matches!(b, b'\r' | b'\n')) {
            let is_end = matches!(piece.last(), Some(b'\r' | b'\n'));
            self.pending
                .extend_from_slice(&piece[..piece.len() - usize::from(is_end)]);
            if is_end || self.pending.len() > MAX_LINE {
                self.flush();
            }
        }
    }

    fn flush(&mut self) {
        if !self.pending.is_empty() {
            (self.on_line)(&decode(&self.pending, self.encoding));
            self.pending.clear();
        }
    }
}

impl Drop for Splitter<'_> {
    fn drop(&mut self) {
        self.flush();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    #[test]
    fn lines_do_not_depend_on_the_pieces() {
        let text = "Найдено Git\r\n\r\n 10%\r 20%\nlast".as_bytes();
        for size in [1, 3, 7, text.len()] {
            let lines = Mutex::new(Vec::new());
            let on_line = |line: &str| lines.lock().unwrap().push(line.to_owned());
            let mut splitter = Splitter::new(OutputEncoding::Utf8, &on_line);
            text.chunks(size).for_each(|chunk| splitter.push(chunk));
            drop(splitter);
            assert_eq!(
                *lines.lock().unwrap(),
                ["Найдено Git", " 10%", " 20%", "last"]
            );
        }
    }

    #[test]
    fn a_line_without_an_end_is_cut() {
        let count = Mutex::new(0);
        let on_line = |_: &str| *count.lock().unwrap() += 1;
        let mut splitter = Splitter::new(OutputEncoding::Utf8, &on_line);
        for _ in 0..5 {
            splitter.push(&[b'a'; MAX_LINE]);
            assert!(splitter.pending.len() <= MAX_LINE);
        }
        drop(splitter);
        assert_eq!(*count.lock().unwrap(), 3);
    }
}
